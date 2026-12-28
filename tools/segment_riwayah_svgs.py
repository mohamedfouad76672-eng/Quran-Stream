#!/usr/bin/env python3
"""
Segment full-page non-Hafs Mushaf SVGs (from quran-ws/quran-svg) into per-ayah
dynamic-reflow slide SVGs compatible with src/quran_svg.rs.

Output layout:
    <output>/<edition>/<surah:03d>/<ayah:03d>.svg

Each emitted SVG follows the exact contract expected by `extract_reflow_tokens`
in `src/quran_svg.rs`:
    <svg xmlns="http://www.w3.org/2000/svg" xmlns:ayah="https://quranpedia.net" viewBox="0 0 W H">
      <g transform="matrix(1 0 0 1 0 0)">
        <g class="ayah-line">
          <g class="word"><path d="..."/></g>
          ...
          <g class="ayah-mark">...</g>
        </g>
      </g>
    </svg>

Zero external dependencies (Python 3 standard library only).

Usage (Windows PowerShell):
    python tools\\segment_riwayah_svgs.py
    python tools\\segment_riwayah_svgs.py --editions douri warsh --gap-ratio 0.14
    python tools\\segment_riwayah_svgs.py --page 248 --editions douri
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import sys
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable, List, Optional, Sequence, Tuple

SVG_NS = "http://www.w3.org/2000/svg"
AYAH_NS = "https://quranpedia.net"

ET.register_namespace("", SVG_NS)
ET.register_namespace("ayah", AYAH_NS)

Matrix = Tuple[float, float, float, float, float, float]  # (a, b, c, d, e, f)
IDENTITY: Matrix = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)

TOKEN_RE = re.compile(r"[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")
TRANSFORM_RE = re.compile(r"([a-zA-Z]+)\s*\(([^)]*)\)")
NUM_RE = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def mat_mul(m1: Matrix, m2: Matrix) -> Matrix:
    """Multiply two 2D affine matrices (apply m2 first, then m1)."""
    a1, b1, c1, d1, e1, f1 = m1
    a2, b2, c2, d2, e2, f2 = m2
    return (
        a1 * a2 + c1 * b2,
        b1 * a2 + d1 * b2,
        a1 * c2 + c1 * d2,
        b1 * c2 + d1 * d2,
        a1 * e2 + c1 * f2 + e1,
        b1 * e2 + d1 * f2 + f1,
    )


def mat_apply(m: Matrix, x: float, y: float) -> Tuple[float, float]:
    a, b, c, d, e, f = m
    return (a * x + c * y + e, b * x + d * y + f)


def parse_transform(attr: Optional[str]) -> Matrix:
    if not attr:
        return IDENTITY
    result = IDENTITY
    for name, args_str in TRANSFORM_RE.findall(attr):
        vals = [float(v) for v in NUM_RE.findall(args_str)]
        fn = name.lower()
        if fn == "matrix" and len(vals) >= 6:
            m = (vals[0], vals[1], vals[2], vals[3], vals[4], vals[5])
        elif fn == "translate":
            tx = vals[0] if len(vals) >= 1 else 0.0
            ty = vals[1] if len(vals) >= 2 else 0.0
            m = (1.0, 0.0, 0.0, 1.0, tx, ty)
        elif fn == "scale":
            sx = vals[0] if len(vals) >= 1 else 1.0
            sy = vals[1] if len(vals) >= 2 else sx
            m = (sx, 0.0, 0.0, sy, 0.0, 0.0)
        elif fn == "rotate" and len(vals) >= 1:
            rad = math.radians(vals[0])
            cos_a = math.cos(rad)
            sin_a = math.sin(rad)
            rot = (cos_a, sin_a, -sin_a, cos_a, 0.0, 0.0)
            if len(vals) >= 3:
                cx, cy = vals[1], vals[2]
                m = mat_mul(mat_mul((1.0, 0.0, 0.0, 1.0, cx, cy), rot), (1.0, 0.0, 0.0, 1.0, -cx, -cy))
            else:
                m = rot
        else:
            m = IDENTITY
        result = mat_mul(result, m)
    return result


def fmt_num(v: float) -> str:
    s = f"{v:.3f}".rstrip("0").rstrip(".")
    return "0" if s in ("-0", "") else s


def local_tag(tag: str) -> str:
    return tag.rsplit("}", 1)[-1] if "}" in tag else tag


def has_class(elem: ET.Element, target: str) -> bool:
    cls = elem.attrib.get("class", "")
    return target in cls.split()


@dataclass
class Subpath:
    d_abs: str
    x0: float
    y0: float
    x1: float
    y1: float

    @property
    def cx(self) -> float:
        return (self.x0 + self.x1) * 0.5

    @property
    def cy(self) -> float:
        return (self.y0 + self.y1) * 0.5

    @property
    def w(self) -> float:
        return self.x1 - self.x0

    @property
    def h(self) -> float:
        return self.y1 - self.y0

    @property
    def area(self) -> float:
        return max(0.0, self.w) * max(0.0, self.h)


@dataclass
class LineBox:
    surah: int
    ayah: int
    line_idx: int
    x0: float
    y0: float
    x1: float
    y1: float

    def contains(self, x: float, y: float, pad_x: float = 0.0, pad_y: float = 0.0) -> bool:
        return (self.x0 - pad_x) <= x <= (self.x1 + pad_x) and (self.y0 - pad_y) <= y <= (self.y1 + pad_y)

    def dist_sq(self, x: float, y: float) -> float:
        dx = 0.0 if self.x0 <= x <= self.x1 else min(abs(x - self.x0), abs(x - self.x1))
        dy = 0.0 if self.y0 <= y <= self.y1 else min(abs(y - self.y0), abs(y - self.y1))
        return dx * dx + dy * dy

    @property
    def h(self) -> float:
        return max(1.0, self.y1 - self.y0)


@dataclass
class AyahMark:
    xml_str: str
    cx: float
    cy: float


@dataclass
class UnionFind:
    parent: List[int]

    def __init__(self, n: int) -> None:
        self.parent = list(range(n))

    def find(self, x: int) -> int:
        while self.parent[x] != x:
            self.parent[x] = self.parent[self.parent[x]]
            x = self.parent[x]
        return x

    def union(self, a: int, b: int) -> None:
        ra, rb = self.find(a), self.find(b)
        if ra != rb:
            self.parent[rb] = ra


def split_and_transform_path(d: str, m: Matrix) -> List[Subpath]:
    """
    Convert an SVG path `d` attribute into a list of transformed, absolute-coordinate
    Subpath objects (one per `M ... Z` contour).
    """
    tokens = TOKEN_RE.findall(d)
    if not tokens:
        return []

    subpaths: List[Subpath] = []
    cur_cmds: List[str] = []
    pts: List[Tuple[float, float]] = []

    cx, cy = 0.0, 0.0
    sx, sy = 0.0, 0.0
    last_ctrl: Optional[Tuple[float, float]] = None
    last_cmd = ""

    def flush() -> None:
        nonlocal cur_cmds, pts
        if cur_cmds and pts:
            xs = [p[0] for p in pts]
            ys = [p[1] for p in pts]
            subpaths.append(
                Subpath(
                    d_abs=" ".join(cur_cmds),
                    x0=min(xs),
                    y0=min(ys),
                    x1=max(xs),
                    y1=max(ys),
                )
            )
        cur_cmds = []
        pts = []

    def add_pt(x: float, y: float) -> Tuple[float, float]:
        tx, ty = mat_apply(m, x, y)
        pts.append((tx, ty))
        return tx, ty

    i = 0
    n = len(tokens)
    cmd = ""

    def is_cmd(tok: str) -> bool:
        return len(tok) == 1 and tok.isalpha()

    while i < n:
        if is_cmd(tokens[i]):
            cmd = tokens[i]
            i += 1
        elif not cmd:
            i += 1
            continue

        if cmd in ("M", "m"):
            first = True
            while i + 1 < n and not is_cmd(tokens[i]):
                x = float(tokens[i])
                y = float(tokens[i + 1])
                i += 2
                if cmd == "m":
                    x += cx
                    y += cy
                if first:
                    flush()
                    tx, ty = add_pt(x, y)
                    cur_cmds.append(f"M{fmt_num(tx)} {fmt_num(ty)}")
                    sx, sy = x, y
                    first = False
                else:
                    tx, ty = add_pt(x, y)
                    cur_cmds.append(f"L{fmt_num(tx)} {fmt_num(ty)}")
                cx, cy = x, y
                last_ctrl = None
                last_cmd = cmd
            cmd = "l" if cmd == "m" else "L"
        elif cmd in ("L", "l"):
            while i + 1 < n and not is_cmd(tokens[i]):
                x = float(tokens[i])
                y = float(tokens[i + 1])
                i += 2
                if cmd == "l":
                    x += cx
                    y += cy
                tx, ty = add_pt(x, y)
                cur_cmds.append(f"L{fmt_num(tx)} {fmt_num(ty)}")
                cx, cy = x, y
                last_ctrl = None
                last_cmd = cmd
        elif cmd in ("H", "h"):
            while i < n and not is_cmd(tokens[i]):
                x = float(tokens[i])
                i += 1
                if cmd == "h":
                    x += cx
                tx, ty = add_pt(x, cy)
                cur_cmds.append(f"L{fmt_num(tx)} {fmt_num(ty)}")
                cx = x
                last_ctrl = None
                last_cmd = cmd
        elif cmd in ("V", "v"):
            while i < n and not is_cmd(tokens[i]):
                y = float(tokens[i])
                i += 1
                if cmd == "v":
                    y += cy
                tx, ty = add_pt(cx, y)
                cur_cmds.append(f"L{fmt_num(tx)} {fmt_num(ty)}")
                cy = y
                last_ctrl = None
                last_cmd = cmd
        elif cmd in ("C", "c"):
            while i + 5 < n and not is_cmd(tokens[i]):
                x1, y1, x2, y2, x, y = (float(tokens[i + k]) for k in range(6))
                i += 6
                if cmd == "c":
                    x1 += cx
                    y1 += cy
                    x2 += cx
                    y2 += cy
                    x += cx
                    y += cy
                tx1, ty1 = add_pt(x1, y1)
                tx2, ty2 = add_pt(x2, y2)
                tx, ty = add_pt(x, y)
                cur_cmds.append(
                    f"C{fmt_num(tx1)} {fmt_num(ty1)} {fmt_num(tx2)} {fmt_num(ty2)} {fmt_num(tx)} {fmt_num(ty)}"
                )
                last_ctrl = (x2, y2)
                cx, cy = x, y
                last_cmd = cmd
        elif cmd in ("S", "s"):
            while i + 3 < n and not is_cmd(tokens[i]):
                x2, y2, x, y = (float(tokens[i + k]) for k in range(4))
                i += 4
                if cmd == "s":
                    x2 += cx
                    y2 += cy
                    x += cx
                    y += cy
                if last_cmd in ("C", "c", "S", "s") and last_ctrl is not None:
                    x1 = 2 * cx - last_ctrl[0]
                    y1 = 2 * cy - last_ctrl[1]
                else:
                    x1, y1 = cx, cy
                tx1, ty1 = add_pt(x1, y1)
                tx2, ty2 = add_pt(x2, y2)
                tx, ty = add_pt(x, y)
                cur_cmds.append(
                    f"C{fmt_num(tx1)} {fmt_num(ty1)} {fmt_num(tx2)} {fmt_num(ty2)} {fmt_num(tx)} {fmt_num(ty)}"
                )
                last_ctrl = (x2, y2)
                cx, cy = x, y
                last_cmd = cmd
        elif cmd in ("Q", "q"):
            while i + 3 < n and not is_cmd(tokens[i]):
                x1, y1, x, y = (float(tokens[i + k]) for k in range(4))
                i += 4
                if cmd == "q":
                    x1 += cx
                    y1 += cy
                    x += cx
                    y += cy
                tx1, ty1 = add_pt(x1, y1)
                tx, ty = add_pt(x, y)
                cur_cmds.append(f"Q{fmt_num(tx1)} {fmt_num(ty1)} {fmt_num(tx)} {fmt_num(ty)}")
                last_ctrl = (x1, y1)
                cx, cy = x, y
                last_cmd = cmd
        elif cmd in ("T", "t"):
            while i + 1 < n and not is_cmd(tokens[i]):
                x, y = float(tokens[i]), float(tokens[i + 1])
                i += 2
                if cmd == "t":
                    x += cx
                    y += cy
                if last_cmd in ("Q", "q", "T", "t") and last_ctrl is not None:
                    x1 = 2 * cx - last_ctrl[0]
                    y1 = 2 * cy - last_ctrl[1]
                else:
                    x1, y1 = cx, cy
                tx1, ty1 = add_pt(x1, y1)
                tx, ty = add_pt(x, y)
                cur_cmds.append(f"Q{fmt_num(tx1)} {fmt_num(ty1)} {fmt_num(tx)} {fmt_num(ty)}")
                last_ctrl = (x1, y1)
                cx, cy = x, y
                last_cmd = cmd
        elif cmd in ("A", "a"):
            while i + 6 < n and not is_cmd(tokens[i]):
                # Approximate elliptical arc with straight line endpoint for bbox safety,
                # preserving transformed endpoint.
                i += 5
                x, y = float(tokens[i]), float(tokens[i + 1])
                i += 2
                if cmd == "a":
                    x += cx
                    y += cy
                tx, ty = add_pt(x, y)
                cur_cmds.append(f"L{fmt_num(tx)} {fmt_num(ty)}")
                cx, cy = x, y
                last_ctrl = None
                last_cmd = cmd
        elif cmd in ("Z", "z"):
            cur_cmds.append("Z")
            cx, cy = sx, sy
            last_ctrl = None
            last_cmd = cmd
            flush()
        else:
            i += 1

    flush()
    return subpaths


def parse_ayah_polygons(root: ET.Element) -> List[LineBox]:
    boxes: List[LineBox] = []
    for elem in root.iter():
        if local_tag(elem.tag) != "path" or not has_class(elem, "ayahPolygon"):
            continue
        surah_s = elem.attrib.get("surah")
        ayah_s = elem.attrib.get("ayah")
        d = elem.attrib.get("d", "")
        if not surah_s or not ayah_s or not d:
            continue
        try:
            surah = int(surah_s)
            ayah = int(ayah_s)
        except ValueError:
            continue
        subs = split_and_transform_path(d, IDENTITY)
        # Keep non-degenerate line rectangles sorted top-to-bottom.
        valid = [sp for sp in subs if sp.w > 2.0 and sp.h > 2.0]
        valid.sort(key=lambda sp: sp.y0)
        for idx, sp in enumerate(valid):
            boxes.append(LineBox(surah=surah, ayah=ayah, line_idx=idx, x0=sp.x0, y0=sp.y0, x1=sp.x1, y1=sp.y1))
    return boxes


def extract_mark_center(elem: ET.Element) -> Optional[Tuple[float, float]]:
    # Check ornament translate(x y) first (usually exact page viewBox coords).
    for desc in elem.iter():
        if has_class(desc, "ayah-mark-ornament"):
            tf = desc.attrib.get("transform", "")
            m = re.search(r"translate\s*\(\s*([-+]?\d*\.?\d+)[,\s]+([-+]?\d*\.?\d+)\s*\)", tf)
            if m:
                return (float(m.group(1)), float(m.group(2)))
    # Fallback: ayah:x / ayah:y attribute.
    for desc in elem.iter():
        ax = desc.attrib.get(f"{{{AYAH_NS}}}x")
        ay = desc.attrib.get(f"{{{AYAH_NS}}}y")
        if ax is not None and ay is not None:
            try:
                return (float(ax), float(ay))
            except ValueError:
                pass
    return None


def collect_text_subpaths_and_marks(
    root: ET.Element,
) -> Tuple[List[Subpath], List[AyahMark]]:
    subpaths: List[Subpath] = []
    marks: List[AyahMark] = []

    def walk(node: ET.Element, cur_mat: Matrix) -> None:
        tag = local_tag(node.tag)
        if tag == "path" and has_class(node, "ayahPolygon"):
            return
        if tag == "g" and has_class(node, "ayah-mark"):
            center = extract_mark_center(node)
            if center is not None:
                # Serialize mark cleanly with default SVG namespace stripped from child tags.
                xml_str = serialize_clean_element(node)
                marks.append(AyahMark(xml_str=xml_str, cx=center[0], cy=center[1]))
            return

        next_mat = mat_mul(cur_mat, parse_transform(node.attrib.get("transform")))
        if tag == "path":
            d = node.attrib.get("d", "")
            if d:
                subpaths.extend(split_and_transform_path(d, next_mat))
            return

        for child in node:
            walk(child, next_mat)

    walk(root, IDENTITY)
    return subpaths, marks


def serialize_clean_element(elem: ET.Element) -> str:
    """Serialize an ElementTree element cleanly without redundant ns0: prefixes."""
    raw = ET.tostring(elem, encoding="unicode")
    raw = raw.replace(f' xmlns="{SVG_NS}"', "")
    raw = raw.replace(f' xmlns:ayah="{AYAH_NS}"', "")
    return raw


def assign_to_line(cx: float, cy: float, boxes: Sequence[LineBox], max_pad: float = 4.0) -> Optional[LineBox]:
    # Pass 1: STRICT containment (zero horizontal/vertical bleed across adjacent ayahs).
    # If two polygons overlap slightly, pick the one containing (cx, cy) deepest inside.
    strict_hits = [b for b in boxes if b.contains(cx, cy, pad_x=0.0, pad_y=0.0)]
    if len(strict_hits) == 1:
        return strict_hits[0]
    if strict_hits:
        return max(
            strict_hits,
            key=lambda b: min(cx - b.x0, b.x1 - cx, cy - b.y0, b.y1 - cy),
        )

    # Pass 2: Allow small vertical padding ONLY (pad_x = 0.0!) so diacritics above/below
    # a line stay attached WITHOUT stealing the first letter (إ / ا) of the next ayah on the same line.
    v_hits = [b for b in boxes if b.contains(cx, cy, pad_x=0.0, pad_y=5.0)]
    if v_hits:
        return min(v_hits, key=lambda b: b.dist_sq(cx, cy))

    # Pass 3: Nearest line box within max_pad.
    best: Optional[LineBox] = None
    best_d2 = max_pad * max_pad
    for b in boxes:
        d2 = b.dist_sq(cx, cy)
        if d2 <= best_d2:
            best_d2 = d2
            best = b
    return best


def cluster_line_words(subpaths: List[Subpath], line_h: float, gap_ratio: float) -> List[List[Subpath]]:
    """
    Group all subpaths belonging to a single line into Arabic word clusters
    ordered right-to-left (descending x).

    Key fix for Uthmani Mushaf SVGs:
    1. Separate main body contours from small dots/tashkeel marks FIRST.
    2. Merge overlapping/contained BODY contours ONLY (preserves inner holes of م، ه، ص، ط، ق، ف، و، ع).
    3. Cluster adjacent BODY groups RTL by horizontal gap threshold (`gap_ratio * line_h`).
    4. Attach EVERY small dot/diacritic to its SINGLE nearest word cluster AFTER word
       clustering — so a dot/fatḥah sitting between two words can NEVER bridge them together!
    """
    n = len(subpaths)
    if n == 0:
        return []
    if n == 1:
        return [subpaths]

    # Classify contours into body vs mark (dots, harakat, shaddah, sukun, etc.)
    min_body_h = max(line_h * 0.12, 4.5)
    min_body_w = max(line_h * 0.35, 14.0)
    body_indices: List[int] = []
    mark_indices: List[int] = []
    for idx, sp in enumerate(subpaths):
        if sp.h >= min_body_h or sp.w >= min_body_w:
            body_indices.append(idx)
        else:
            mark_indices.append(idx)

    # Fallback if a line somehow contains only tiny contours
    if not body_indices:
        body_indices = list(range(n))
        mark_indices = []

    # Step 1: Merge overlapping / contained BODY contours only.
    uf = UnionFind(len(body_indices))
    for bi in range(len(body_indices)):
        a = subpaths[body_indices[bi]]
        for bj in range(bi + 1, len(body_indices)):
            b = subpaths[body_indices[bj]]
            if a.x0 <= b.x1 and b.x0 <= a.x1 and a.y0 <= b.y1 and b.y0 <= a.y1:
                uf.union(bi, bj)

    body_buckets: dict[int, List[int]] = {}
    for bi, orig_idx in enumerate(body_indices):
        r = uf.find(bi)
        body_buckets.setdefault(r, []).append(orig_idx)

    body_groups: List[Tuple[float, float, float, float, List[int]]] = []
    for idxs in body_buckets.values():
        x0 = min(subpaths[k].x0 for k in idxs)
        y0 = min(subpaths[k].y0 for k in idxs)
        x1 = max(subpaths[k].x1 for k in idxs)
        y1 = max(subpaths[k].y1 for k in idxs)
        body_groups.append((x0, y0, x1, y1, idxs))

    # Step 2: Cluster adjacent BODY groups RTL using horizontal gap threshold.
    body_groups.sort(key=lambda g: g[2], reverse=True)
    word_gap = max(line_h * gap_ratio, 0.8)

    # Track each word as (x0, y0, x1, y1, [orig_indices])
    words: List[List[int]] = [list(body_groups[0][4])]
    word_boxes: List[List[float]] = [[body_groups[0][0], body_groups[0][1], body_groups[0][2], body_groups[0][3]]]

    for gx0, gy0, gx1, gy1, idxs in body_groups[1:]:
        cur_box = word_boxes[-1]
        gap = cur_box[0] - gx1
        if gap <= word_gap:
            words[-1].extend(idxs)
            cur_box[0] = min(cur_box[0], gx0)
            cur_box[1] = min(cur_box[1], gy0)
            cur_box[2] = max(cur_box[2], gx1)
            cur_box[3] = max(cur_box[3], gy1)
        else:
            words.append(list(idxs))
            word_boxes.append([gx0, gy0, gx1, gy1])

    # Step 3: Attach each mark/dot/diacritic to its SINGLE nearest word cluster
    # (does NOT expand word_boxes during attachment, so marks can never chain words!).
    orig_boxes = [list(b) for b in word_boxes]
    for m_idx in mark_indices:
        sp = subpaths[m_idx]
        mcx, mcy = sp.cx, sp.cy
        best_wi = 0
        best_score = float("inf")
        for wi, (wx0, wy0, wx1, wy1) in enumerate(orig_boxes):
            # Distance from mark center to word's horizontal span (0 if directly above/below)
            dx = 0.0 if wx0 <= mcx <= wx1 else min(abs(mcx - wx0), abs(mcx - wx1))
            dy = 0.0 if wy0 <= mcy <= wy1 else min(abs(mcy - wy0), abs(mcy - wy1))
            # Strongly prefer horizontal alignment (dots/harakat sit above/below their letter)
            score = dx * 3.0 + dy * 0.6
            if score < best_score:
                best_score = score
                best_wi = wi
        words[best_wi].append(m_idx)

    return [[subpaths[k] for k in idxs] for idxs in words]


def load_quran_words(path: Optional[Path]) -> dict[Tuple[int, int], List[str]]:
    """
    Load Quran ayah texts from either:
    - Raw AlQuran Cloud JSON (`https://api.alquran.cloud/v1/quran/quran-simple-clean`)
    - Flat dict JSON (`{"1:1": "بسم الله الرحمن الرحيم", ...}`)
    """
    if path is None or not path.is_file():
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except Exception as exc:
        print(f"[WARN] Could not load --quran-text {path}: {exc}", file=sys.stderr)
        return {}

    out: dict[Tuple[int, int], List[str]] = {}
    if isinstance(data, dict) and isinstance(data.get("data"), dict) and isinstance(data["data"].get("surahs"), list):
        for surah_obj in data["data"]["surahs"]:
            s_num = int(surah_obj["number"])
            for ay_obj in surah_obj.get("ayahs", []):
                a_num = int(ay_obj["numberInSurah"])
                words = [w for w in str(ay_obj.get("text", "")).split() if w]
                if words:
                    out[(s_num, a_num)] = words
    elif isinstance(data, dict):
        for k, v in data.items():
            if ":" in str(k):
                parts = str(k).split(":", 1)
                try:
                    s_num, a_num = int(parts[0]), int(parts[1])
                except ValueError:
                    continue
                words = v if isinstance(v, list) else str(v).split()
                words = [str(w) for w in words if str(w).strip()]
                if words:
                    out[(s_num, a_num)] = words
    return out


def allocate_words_to_lines(line_widths: Sequence[float], total_words: int) -> List[int]:
    """Distribute `total_words` across lines proportionally to each line's visual width."""
    n = len(line_widths)
    if n == 0 or total_words <= 0:
        return [0] * n
    if n == 1:
        return [total_words]
    w_sum = sum(max(1.0, w) for w in line_widths)
    raw = [max(1.0, w) / w_sum * total_words for w in line_widths]
    counts = [int(math.floor(x)) for x in raw]
    # Ensure non-empty lines get at least 1 word when total_words >= n
    if total_words >= n:
        for i in range(n):
            if counts[i] == 0:
                counts[i] = 1
    diff = total_words - sum(counts)
    fracs = [(raw[i] - math.floor(raw[i]), i) for i in range(n)]
    if diff > 0:
        fracs.sort(key=lambda t: t[0], reverse=True)
        for k in range(diff):
            counts[fracs[k % n][1]] += 1
    elif diff < 0:
        fracs.sort(key=lambda t: t[0])
        for _, idx in fracs:
            if diff == 0:
                break
            if counts[idx] > 1:
                counts[idx] -= 1
                diff += 1
    return counts


def cluster_line_exact_k(subpaths: List[Subpath], line_h: float, k: int) -> List[List[Subpath]]:
    """
    Partition a line's subpaths into at most `k` RTL word groups using the `k - 1`
    widest horizontal gaps between body contours, attaching every small mark/dot
    to its SINGLE nearest word group.
    """
    if k <= 1 or len(subpaths) <= 1:
        return [subpaths] if subpaths else []

    min_body_h = max(line_h * 0.12, 4.5)
    min_body_w = max(line_h * 0.35, 14.0)
    body_indices: List[int] = []
    mark_indices: List[int] = []
    for idx, sp in enumerate(subpaths):
        if sp.h >= min_body_h or sp.w >= min_body_w:
            body_indices.append(idx)
        else:
            mark_indices.append(idx)
    if not body_indices:
        return [subpaths]

    # Merge overlapping / contained body contours (preserves inner holes).
    uf = UnionFind(len(body_indices))
    for bi in range(len(body_indices)):
        a = subpaths[body_indices[bi]]
        for bj in range(bi + 1, len(body_indices)):
            b = subpaths[body_indices[bj]]
            if a.x0 <= b.x1 and b.x0 <= a.x1 and a.y0 <= b.y1 and b.y0 <= a.y1:
                uf.union(bi, bj)

    buckets: dict[int, List[int]] = {}
    for bi, orig_idx in enumerate(body_indices):
        buckets.setdefault(uf.find(bi), []).append(orig_idx)

    groups: List[Tuple[float, float, float, float, List[int]]] = []
    for idxs in buckets.values():
        groups.append((
            min(subpaths[i].x0 for i in idxs),
            min(subpaths[i].y0 for i in idxs),
            max(subpaths[i].x1 for i in idxs),
            max(subpaths[i].y1 for i in idxs),
            idxs,
        ))
    groups.sort(key=lambda g: g[2], reverse=True)

    # Pick the (k - 1) widest gaps between adjacent body groups as word boundaries.
    if len(groups) <= k:
        cuts = set(range(len(groups) - 1))
    else:
        gaps = []
        for gi in range(len(groups) - 1):
            gap = groups[gi][0] - groups[gi + 1][2]
            gaps.append((gap, gi))
        gaps.sort(key=lambda t: t[0], reverse=True)
        cuts = {gi for _, gi in gaps[: k - 1]}

    words: List[List[int]] = [list(groups[0][4])]
    word_boxes: List[List[float]] = [[groups[0][0], groups[0][1], groups[0][2], groups[0][3]]]
    for gi in range(len(groups) - 1):
        gx0, gy0, gx1, gy1, idxs = groups[gi + 1]
        if gi in cuts:
            words.append(list(idxs))
            word_boxes.append([gx0, gy0, gx1, gy1])
        else:
            words[-1].extend(idxs)
            cur = word_boxes[-1]
            cur[0] = min(cur[0], gx0)
            cur[1] = min(cur[1], gy0)
            cur[2] = max(cur[2], gx1)
            cur[3] = max(cur[3], gy1)

    orig_boxes = [list(b) for b in word_boxes]
    for m_idx in mark_indices:
        sp = subpaths[m_idx]
        mcx, mcy = sp.cx, sp.cy
        best_wi = 0
        best_score = float("inf")
        for wi, (wx0, wy0, wx1, wy1) in enumerate(orig_boxes):
            dx = 0.0 if wx0 <= mcx <= wx1 else min(abs(mcx - wx0), abs(mcx - wx1))
            dy = 0.0 if wy0 <= mcy <= wy1 else min(abs(mcy - wy0), abs(mcy - wy1))
            score = dx * 3.0 + dy * 0.6
            if score < best_score:
                best_score = score
                best_wi = wi
        words[best_wi].append(m_idx)

    return [[subpaths[i] for i in idxs] for idxs in words]


def escape_xml_attr(val: str) -> str:
    return (
        val.replace("&", "&amp;")
        .replace('"', "&quot;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
    )


def render_ayah_slide_svg(
    view_w: float,
    view_h: float,
    lines_words: List[Tuple[List[List[Subpath]], List[AyahMark]]],
    inline_marks_in_last_word: bool = False,
    preserve_layout: bool = True,
    line_word_labels: Optional[List[List[str]]] = None,
) -> str:
    pl_attr = ' data-preserve-layout="1"' if preserve_layout else ""
    parts = [
        f'<svg xmlns="{SVG_NS}" xmlns:ayah="{AYAH_NS}" viewBox="0 0 {fmt_num(view_w)} {fmt_num(view_h)}"{pl_attr}>',
        '<g transform="matrix(1 0 0 1 0 0)">',
    ]
    for l_idx, (words, marks) in enumerate(lines_words):
        if not words and not marks:
            continue
        labels = line_word_labels[l_idx] if (line_word_labels and l_idx < len(line_word_labels)) else []
        parts.append('<g class="ayah-line">')
        if inline_marks_in_last_word and words and marks:
            for w_idx, word_subpaths in enumerate(words):
                d_combined = " ".join(sp.d_abs for sp in word_subpaths)
                lbl = f' data-rasm-uthmani="{escape_xml_attr(labels[w_idx])}"' if w_idx < len(labels) and labels[w_idx] else ""
                if w_idx == len(words) - 1:
                    mk_xml = "".join(mk.xml_str for mk in marks)
                    parts.append(f'<g class="word"{lbl}><path fill-rule="evenodd" d="{d_combined}"/>{mk_xml}</g>')
                else:
                    parts.append(f'<g class="word"{lbl}><path fill-rule="evenodd" d="{d_combined}"/></g>')
        else:
            for w_idx, word_subpaths in enumerate(words):
                d_combined = " ".join(sp.d_abs for sp in word_subpaths)
                lbl = f' data-rasm-uthmani="{escape_xml_attr(labels[w_idx])}"' if w_idx < len(labels) and labels[w_idx] else ""
                parts.append(f'<g class="word"{lbl}><path d="{d_combined}"/></g>')
            for mk in marks:
                parts.append(mk.xml_str)
        parts.append("</g>")
    parts.append("</g></svg>")
    return "\n".join(parts) + "\n"


def process_page_svg(
    svg_path: Path,
    out_edition_dir: Path,
    gap_ratio: float,
    mode: str = "lines",
    include_marks: bool = False,
    quran_words: Optional[dict[Tuple[int, int], List[str]]] = None,
) -> Tuple[int, int]:
    """Process one full-page SVG. Returns (ayahs_written, words_total)."""
    try:
        tree = ET.parse(svg_path)
    except ET.ParseError as exc:
        print(f"  [SKIP] XML parse error in {svg_path.name}: {exc}", file=sys.stderr)
        return (0, 0)

    root = tree.getroot()
    vb = root.attrib.get("viewBox", "0 0 345 550").split()
    view_w = float(vb[2]) if len(vb) >= 4 else 345.0
    view_h = float(vb[3]) if len(vb) >= 4 else 550.0

    line_boxes = parse_ayah_polygons(root)
    if not line_boxes:
        return (0, 0)

    subpaths, marks = collect_text_subpaths_and_marks(root)
    if not subpaths:
        return (0, 0)

    # Bucket subpaths and marks by (surah, ayah, line_idx)
    line_subpaths: dict[Tuple[int, int, int], List[Subpath]] = {}
    line_marks: dict[Tuple[int, int, int], List[AyahMark]] = {}
    ayah_lines_map: dict[Tuple[int, int], List[LineBox]] = {}

    for b in line_boxes:
        ayah_lines_map.setdefault((b.surah, b.ayah), []).append(b)

    for sp in subpaths:
        owner = assign_to_line(sp.cx, sp.cy, line_boxes)
        if owner is None:
            continue
        key = (owner.surah, owner.ayah, owner.line_idx)
        line_subpaths.setdefault(key, []).append(sp)

    for mk in marks:
        owner = assign_to_line(mk.cx, mk.cy, line_boxes, max_pad=6.0)
        if owner is None:
            continue
        key = (owner.surah, owner.ayah, owner.line_idx)
        line_marks.setdefault(key, []).append(mk)

    ayahs_written = 0
    words_total = 0

    for (surah, ayah), boxes in sorted(ayah_lines_map.items()):
        boxes.sort(key=lambda b: b.line_idx)
        lines_words: List[Tuple[List[List[Subpath]], List[AyahMark]]] = []
        all_marks: List[AyahMark] = []
        line_word_labels: List[List[str]] = []
        ayah_text_words = quran_words.get((surah, ayah), []) if quran_words else []
        if mode == "lines" and ayah_text_words:
            # Compute ink width per non-empty line and allocate exact word counts proportionally.
            non_empty = []
            for b in boxes:
                key = (surah, ayah, b.line_idx)
                sps = line_subpaths.get(key, [])
                mks = line_marks.get(key, [])
                all_marks.extend(mks)
                if sps:
                    ink_w = max(s.x1 for s in sps) - min(s.x0 for s in sps)
                    non_empty.append((b, sps, max(1.0, ink_w)))
            counts = allocate_words_to_lines([ne[2] for ne in non_empty], len(ayah_text_words))
            cursor = 0
            for (b, sps, _iw), k in zip(non_empty, counts):
                seg_words = ayah_text_words[cursor : cursor + k]
                cursor += k
                clusters = cluster_line_exact_k(sps, b.h, len(seg_words))
                # Only stamp labels when cluster count matches cleanly; fallback keeps exact text.
                if len(clusters) == len(seg_words):
                    line_word_labels.append(seg_words)
                else:
                    line_word_labels.append([""] * len(clusters))
                lines_words.append((clusters, []))
                words_total += len(clusters)
        else:
            for b in boxes:
                key = (surah, ayah, b.line_idx)
                sps = line_subpaths.get(key, [])
                mks = line_marks.get(key, [])
                if mode == "lines":
                    all_marks.extend(mks)
                    if sps:
                        lines_words.append(([sps], []))
                        line_word_labels.append([])
                        words_total += 1
                else:
                    words = cluster_line_words(sps, b.h, gap_ratio=gap_ratio) if sps else []
                    words_total += len(words)
                    kept_mks = mks if include_marks else []
                    if words or kept_mks:
                        lines_words.append((words, kept_mks))
                        line_word_labels.append([])

        # In lines mode, skip misaligned quran-svg ayah-mark ornaments by default
        # (the app header already shows the exact Surah & Ayah number cleanly).
        if include_marks and mode == "lines" and all_marks:
            last_box = boxes[-1]
            chosen_mark = min(all_marks, key=lambda m: last_box.dist_sq(m.cx, m.cy))
            if lines_words:
                last_words, last_mks = lines_words[-1]
                lines_words[-1] = (last_words, last_mks + [chosen_mark])
            else:
                lines_words.append(([], [chosen_mark]))

        if not lines_words:
            continue

        out_dir = out_edition_dir / f"{surah:03d}"
        out_dir.mkdir(parents=True, exist_ok=True)
        out_file = out_dir / f"{ayah:03d}.svg"
        svg_out = render_ayah_slide_svg(
            view_w,
            view_h,
            lines_words,
            inline_marks_in_last_word=(mode == "lines"),
            preserve_layout=True,
            line_word_labels=line_word_labels if line_word_labels else None,
        )
        out_file.write_text(svg_out, encoding="utf-8")
        ayahs_written += 1

    return (ayahs_written, words_total)


def default_cache_root() -> Path:
    appdata = os.environ.get("APPDATA")
    if appdata:
        return Path(appdata) / "QuranStream" / "cache" / "svg"
    return Path.home() / ".local" / "share" / "QuranStream" / "cache" / "svg"


def main() -> int:
    cache_svg = default_cache_root()
    parser = argparse.ArgumentParser(
        description="Segment full-page non-Hafs Mushaf SVGs into per-ayah reflow slide SVGs."
    )
    parser.add_argument(
        "--input",
        type=Path,
        default=cache_svg / "riwayat",
        help="Input riwayat SVG root folder (default: %%APPDATA%%\\QuranStream\\cache\\svg\\riwayat)",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=cache_svg / "riwayat_slides",
        help="Output slide SVG root folder (default: %%APPDATA%%\\QuranStream\\cache\\svg\\riwayat_slides)",
    )
    parser.add_argument(
        "--editions",
        nargs="+",
        default=["warsh", "qalon", "shubah", "douri"],
        help="Editions to process (default: warsh qalon shubah douri)",
    )
    parser.add_argument(
        "--page",
        type=int,
        default=None,
        help="Optional single page number to process (e.g., 248)",
    )
    parser.add_argument(
        "--mode",
        choices=["lines", "words"],
        default="lines",
        help="Segmentation mode: 'lines' keeps exact Mushaf word spacing intact (recommended); 'words' attempts gap-based word splitting.",
    )
    parser.add_argument(
        "--quran-text",
        type=Path,
        default=cache_svg / "quran_words.json",
        help="Optional JSON file with Quran ayah text (AlQuran Cloud format or {'S:A': 'text'}) to enable Gharib word highlighting.",
    )
    parser.add_argument(
        "--include-marks",
        action="store_true",
        help="Include raw quran-svg ayah-mark ornaments (disabled by default because their transforms often mismatch the text line).",
    )
    parser.add_argument(
        "--gap-ratio",
        type=float,
        default=0.04,
        help="Word-gap threshold as a fraction of line height for --mode words (default: 0.04)",
    )
    args = parser.parse_args()

    if not args.input.is_dir():
        print(f"Input directory not found: {args.input}", file=sys.stderr)
        return 1

    quran_words = load_quran_words(args.quran_text)
    if quran_words:
        print(f"Loaded Quran text for {len(quran_words)} ayah(s) from {args.quran_text} -> Gharib word highlighting ENABLED.")
    else:
        print("No quran_words.json found -> generating clean preserve-layout slides without word highlight tags.")

    total_pages = 0
    total_ayahs = 0
    total_words = 0

    for ed in args.editions:
        ed_in = args.input / ed
        if not ed_in.is_dir():
            print(f"[SKIP] Edition folder not found: {ed_in}")
            continue
        ed_out = args.output / ed
        if args.page is not None:
            svg_files = [ed_in / f"{args.page:03d}.svg"]
            svg_files = [p for p in svg_files if p.is_file()]
        else:
            svg_files = sorted(ed_in.glob("*.svg"))

        print(f"\n=== {ed} ({len(svg_files)} page SVG(s)) ===")
        ed_ayahs = 0
        ed_words = 0
        for p in svg_files:
            ay, wd = process_page_svg(p, ed_out, gap_ratio=args.gap_ratio, mode=args.mode, include_marks=args.include_marks, quran_words=quran_words)
            ed_ayahs += ay
            ed_words += wd
            total_pages += 1
            print(f"  {p.name}: {ay} ayahs, {wd} word clusters")
        total_ayahs += ed_ayahs
        total_words += ed_words
        print(f"  Subtotal {ed}: {ed_ayahs} ayahs, {ed_words} words -> {ed_out}")

    print(
        f"\nDone! Processed {total_pages} page(s), emitted {total_ayahs} ayah slide(s) "
        f"({total_words} word clusters) into {args.output}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
