#!/usr/bin/env python3
"""
Split a word-decomposed Mushaf SVG set (quranpedia / KFQC) into per-ayah SVG slides:
- Every ayah gets its own slide(s) — ayahs are NEVER mixed on the same slide.
- NEVER splits an ayah across multiple slides: every ayah is ONE single SVG file.
- If an ayah is long, the slide width expands automatically so the whole ayah fits
  evenly onto at most `--max-lines` (default 3) lines.
- NO fixed slide width: each slide shrinks tightly to fit its own widest line
  with clean padding (`--pad-x`), and all lines inside that slide are centered.
- Prevents single-word dangling lines AND keeps ayah-end markers glued to the
  preceding word.
- Automatically measures vertical ascent/descent across all scanned pages to
  guarantee zero diacritic overlap with tight, balanced line spacing.

Usage on Windows PowerShell (from inside the `pages` folder):
    python mushaf_ayah_slides.py --input . --output ..\ayah_slides
    py mushaf_ayah_slides.py --input . --output ..\ayah_slides --max-line-width 165 --max-lines 3 --slot-height 25
"""

import argparse
import copy
import math
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

SVG_NS = "http://www.w3.org/2000/svg"
AYAH_NS = "https://quranpedia.net"
ET.register_namespace("", SVG_NS)
ET.register_namespace("ayah", AYAH_NS)


# ---------------------------------------------------------------------------
# 2D Affine Transform & SVG Path Bounding Box helpers
# ---------------------------------------------------------------------------

def mat_mul(m1, m2):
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


def parse_matrix(transform_str):
    m = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
    if not transform_str:
        return m
    for fn, args_str in re.findall(r"([a-zA-Z]+)\s*\(([^)]*)\)", transform_str):
        vals = [
            float(v)
            for v in re.findall(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?", args_str)
        ]
        fn = fn.lower()
        if fn == "matrix" and len(vals) == 6:
            t = tuple(vals)
        elif fn == "translate":
            tx = vals[0]
            ty = vals[1] if len(vals) > 1 else 0.0
            t = (1.0, 0.0, 0.0, 1.0, tx, ty)
        elif fn == "scale":
            sx = vals[0]
            sy = vals[1] if len(vals) > 1 else sx
            t = (sx, 0.0, 0.0, sy, 0.0, 0.0)
        elif fn == "rotate":
            ang = math.radians(vals[0])
            ca, sa = math.cos(ang), math.sin(ang)
            if len(vals) == 3:
                cx, cy = vals[1], vals[2]
                t = mat_mul(
                    (1, 0, 0, 1, cx, cy),
                    mat_mul((ca, sa, -sa, ca, 0, 0), (1, 0, 0, 1, -cx, -cy)),
                )
            else:
                t = (ca, sa, -sa, ca, 0.0, 0.0)
        else:
            t = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
        m = mat_mul(m, t)
    return m


def apply_mat(m, x, y):
    a, b, c, d, e, f = m
    return (a * x + c * y + e, b * x + d * y + f)


def tokenize_path(d):
    return re.findall(
        r"[MmZzLlHhVvCcSsQqTtAa]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?", d
    )


def path_bbox(d, mat):
    tokens = tokenize_path(d)
    if not tokens:
        return None
    i = 0
    cmd = None
    cx = cy = sx = sy = 0.0
    prev_cp = None
    pts = []

    def next_num():
        nonlocal i
        v = float(tokens[i])
        i += 1
        return v

    def is_cmd(tok):
        return len(tok) == 1 and tok.isalpha()

    def sample_cubic(p0, p1, p2, p3, steps=8):
        for k in range(1, steps + 1):
            t = k / steps
            mt = 1 - t
            x = mt**3 * p0[0] + 3 * mt**2 * t * p1[0] + 3 * mt * t**2 * p2[0] + t**3 * p3[0]
            y = mt**3 * p0[1] + 3 * mt**2 * t * p1[1] + 3 * mt * t**2 * p2[1] + t**3 * p3[1]
            pts.append(apply_mat(mat, x, y))

    def sample_quad(p0, p1, p2, steps=8):
        for k in range(1, steps + 1):
            t = k / steps
            mt = 1 - t
            x = mt**2 * p0[0] + 2 * mt * t * p1[0] + t**2 * p2[0]
            y = mt**2 * p0[1] + 2 * mt * t * p1[1] + t**2 * p2[1]
            pts.append(apply_mat(mat, x, y))

    while i < len(tokens):
        if is_cmd(tokens[i]):
            cmd = tokens[i]
            i += 1
        if cmd in ("M", "m"):
            first = True
            while i < len(tokens) and not is_cmd(tokens[i]):
                x, y = next_num(), next_num()
                if cmd == "m":
                    x += cx
                    y += cy
                cx, cy = x, y
                if first:
                    sx, sy = cx, cy
                    first = False
                pts.append(apply_mat(mat, cx, cy))
            prev_cp = None
        elif cmd in ("L", "l"):
            while i < len(tokens) and not is_cmd(tokens[i]):
                x, y = next_num(), next_num()
                if cmd == "l":
                    x += cx
                    y += cy
                cx, cy = x, y
                pts.append(apply_mat(mat, cx, cy))
            prev_cp = None
        elif cmd in ("H", "h"):
            while i < len(tokens) and not is_cmd(tokens[i]):
                x = next_num()
                if cmd == "h":
                    x += cx
                cx = x
                pts.append(apply_mat(mat, cx, cy))
            prev_cp = None
        elif cmd in ("V", "v"):
            while i < len(tokens) and not is_cmd(tokens[i]):
                y = next_num()
                if cmd == "v":
                    y += cy
                cy = y
                pts.append(apply_mat(mat, cx, cy))
            prev_cp = None
        elif cmd in ("C", "c"):
            while i < len(tokens) and not is_cmd(tokens[i]):
                x1, y1, x2, y2, x, y = [next_num() for _ in range(6)]
                if cmd == "c":
                    x1 += cx; y1 += cy; x2 += cx; y2 += cy; x += cx; y += cy
                sample_cubic((cx, cy), (x1, y1), (x2, y2), (x, y))
                prev_cp = (x2, y2)
                cx, cy = x, y
        elif cmd in ("S", "s"):
            while i < len(tokens) and not is_cmd(tokens[i]):
                x2, y2, x, y = [next_num() for _ in range(4)]
                if cmd == "s":
                    x2 += cx; y2 += cy; x += cx; y += cy
                x1, y1 = (2 * cx - prev_cp[0], 2 * cy - prev_cp[1]) if prev_cp else (cx, cy)
                sample_cubic((cx, cy), (x1, y1), (x2, y2), (x, y))
                prev_cp = (x2, y2)
                cx, cy = x, y
        elif cmd in ("Q", "q"):
            while i < len(tokens) and not is_cmd(tokens[i]):
                x1, y1, x, y = [next_num() for _ in range(4)]
                if cmd == "q":
                    x1 += cx; y1 += cy; x += cx; y += cy
                sample_quad((cx, cy), (x1, y1), (x, y))
                prev_cp = (x1, y1)
                cx, cy = x, y
        elif cmd in ("T", "t"):
            while i < len(tokens) and not is_cmd(tokens[i]):
                x, y = next_num(), next_num()
                if cmd == "t":
                    x += cx; y += cy
                qx, qy = (2 * cx - prev_cp[0], 2 * cy - prev_cp[1]) if prev_cp else (cx, cy)
                sample_quad((cx, cy), (qx, qy), (x, y))
                prev_cp = (qx, qy)
                cx, cy = x, y
        elif cmd in ("Z", "z"):
            cx, cy = sx, sy
            prev_cp = None
        else:
            break

    if not pts:
        return None
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    return (min(xs), min(ys), max(xs), max(ys))


def element_bbox(el, parent_mat=(1, 0, 0, 1, 0, 0), body_only=False):
    cur_mat = mat_mul(parent_mat, parse_matrix(el.attrib.get("transform", "")))
    tag = el.tag.split("}")[-1]
    boxes = []
    if tag == "path":
        if body_only and el.attrib.get("data-kind") == "mark":
            return None
        b = path_bbox(el.attrib.get("d", ""), cur_mat)
        if b:
            boxes.append(b)
    for ch in el:
        cb = element_bbox(ch, cur_mat, body_only=body_only)
        if cb:
            boxes.append(cb)
    if not boxes:
        return None
    return (
        min(b[0] for b in boxes),
        min(b[1] for b in boxes),
        max(b[2] for b in boxes),
        max(b[3] for b in boxes),
    )


# ---------------------------------------------------------------------------
# Parsing & Collecting Ayahs Across All Pages
# ---------------------------------------------------------------------------

def page_sort_key(path):
    nums = re.findall(r"\d+", path.stem)
    return (int(nums[-1]) if nums else 0, path.name)


def word_order_key(w):
    wk = w.get("word_key", "")
    parts = wk.split(":")
    if len(parts) == 3 and all(p.isdigit() for p in parts):
        return (0, int(parts[0]), int(parts[1]), int(parts[2]))
    return (1, w["page"], w["frag"], -w["bbox_body"][2])


def collect_all_ayahs(svg_files):
    ayah_words = {}
    ayah_markers = {}
    meta = {
        "mushaf": "",
        "edition": "",
        "riwayah": "",
        "scale_x": 1.3333,
        "scale_y": 1.3333,
    }
    first_meta_set = False

    for idx, svg_path in enumerate(svg_files, 1):
        try:
            root = ET.parse(svg_path).getroot()
        except Exception as exc:
            print(f"[WARN] Skipping {svg_path.name}: {exc}", file=sys.stderr)
            continue

        children = list(root)
        if not children:
            continue
        main_g = children[0]
        main_mat = parse_matrix(main_g.attrib.get("transform", ""))
        sx = abs(main_mat[0]) or 1.3333
        sy = abs(main_mat[3]) or 1.3333

        if not first_meta_set:
            meta["mushaf"] = root.attrib.get("data-mushaf", "")
            meta["edition"] = root.attrib.get("data-edition", "")
            meta["riwayah"] = root.attrib.get("data-riwayah", "")
            meta["scale_x"] = sx
            meta["scale_y"] = sy
            first_meta_set = True

        page_num_str = root.attrib.get("data-page", "")
        page_num = int(page_num_str) if page_num_str.isdigit() else idx

        markers_g = None
        content_g = None
        for ch in main_g:
            cid = ch.attrib.get("id", "")
            ccls = ch.attrib.get("class", "")
            if cid == "ayah_markers" or "ayah_markers" in ccls:
                markers_g = ch
            elif cid == "content":
                content_g = ch

        if markers_g is not None:
            for mk in markers_g:
                key = mk.attrib.get("data-ayah-key")
                if not key:
                    continue
                b = element_bbox(mk)
                if b:
                    ayah_markers[key] = {"elem": mk, "bbox": b, "page": page_num}

        if content_g is None:
            continue

        for line in content_g:
            lnum_str = line.attrib.get("data-line", "0")
            lnum = int(lnum_str) if lnum_str.isdigit() else 0
            if not list(line):
                continue
            wrapper = list(line)[0]
            w_transform = wrapper.attrib.get("transform", "")
            w_mat = parse_matrix(w_transform)
            frags = [c for c in wrapper if c.attrib.get("class") == "ayah-fragment"]
            if not frags:
                continue

            line_words = []
            body_ys = []
            for frag in frags:
                key = frag.attrib.get("data-ayah-key")
                fnum = int(frag.attrib.get("data-fragment", "1"))
                if not key:
                    continue
                for w in frag:
                    if w.attrib.get("class") != "word":
                        continue
                    b_full = element_bbox(w, w_mat, body_only=False)
                    if not b_full:
                        continue
                    b_body = element_bbox(w, w_mat, body_only=True) or b_full
                    body_ys.append(0.5 * (b_body[1] + b_body[3]))
                    line_words.append((key, fnum, w, b_full, b_body))

            y_ref = (sum(body_ys) / len(body_ys)) if body_ys else 0.0
            for key, fnum, w, b_full, b_body in line_words:
                ayah_words.setdefault(key, []).append({
                    "key": key,
                    "page": page_num,
                    "frag": fnum,
                    "line": lnum,
                    "word_key": w.attrib.get("data-word-key", ""),
                    "elem": w,
                    "wrapper_transform": w_transform,
                    "bbox_full": b_full,
                    "bbox_body": b_body,
                    "y_ref": y_ref,
                })

        if idx % 25 == 0 or idx == len(svg_files):
            print(f"Scanned {idx}/{len(svg_files)} page(s) — {len(ayah_words)} ayah(s) collected.")

    return ayah_words, ayah_markers, meta


# ---------------------------------------------------------------------------
# Wrapping & Balanced Splitting into <= 3-line Slides
# ---------------------------------------------------------------------------

def group_atomic_units(items):
    """Keep each (word, ayah_marker) glued together so markers never orphan."""
    units = []
    i = 0
    while i < len(items):
        if i + 1 < len(items) and items[i]["type"] == "word" and items[i + 1]["type"] == "marker":
            units.append([items[i], items[i + 1]])
            i += 2
        else:
            units.append([items[i]])
            i += 1
    return units


def layout_line_rtl(items_only):
    """Place items RTL starting at x=0 going negative (we shift/center later)."""
    out = []
    cursor_right = 0.0
    for idx, it in enumerate(items_only):
        bf = it["bbox_full"]
        w_span = bf[2] - bf[0]
        gap = 0.0 if idx == 0 else it["gap_before"]
        target_right = cursor_right - gap
        dx = target_right - bf[2]
        out.append((it, dx))
        cursor_right = target_right - w_span
    return out


def wrap_rtl_lines(items, max_width):
    units = group_atomic_units(items)
    lines = []
    cur_items = []
    cur_w = 0.0

    for unit in units:
        first_gap = 0.0 if not cur_items else unit[0]["gap_before"]
        unit_span = sum(u["bbox_full"][2] - u["bbox_full"][0] for u in unit)
        unit_span += sum(u["gap_before"] for u in unit[1:])

        if cur_items and (cur_w + first_gap + unit_span) > max_width:
            lines.append(layout_line_rtl(cur_items))
            cur_items = list(unit)
            cur_w = unit_span
        else:
            cur_items.extend(unit)
            cur_w += first_gap + unit_span

    if cur_items:
        lines.append(layout_line_rtl(cur_items))

    # Avoid a single-word dangling final line by pulling 1 atomic unit from previous line
    def word_count(line):
        return sum(1 for it, _ in line if it["type"] == "word")

    if len(lines) >= 2 and word_count(lines[-1]) <= 1:
        prev_items = [it for it, _ in lines[-2]]
        last_items = [it for it, _ in lines[-1]]
        prev_units = group_atomic_units(prev_items)
        if len(prev_units) >= 3:
            pulled = prev_units.pop()
            new_prev = [x for u in prev_units for x in u]
            new_last = pulled + last_items
            lines[-2] = layout_line_rtl(new_prev)
            lines[-1] = layout_line_rtl(new_last)

    return lines


def fit_ayah_in_max_lines(items, base_max_width=165.0, max_lines=3):
    """Wrap an entire ayah into ONE slide of at most `max_lines` lines.

    - If it already fits within `max_lines` at `base_max_width`, keep that wrap.
    - If it is longer, automatically expand the wrap width so the ENTIRE ayah
      fits onto `max_lines` balanced lines in a single SVG (never split into
      multiple slides).
    """
    lines = wrap_rtl_lines(items, base_max_width)
    if len(lines) <= max_lines:
        return lines

    # Compute total linear width of all items + gaps
    total_w = sum(it["bbox_full"][2] - it["bbox_full"][0] for it in items)
    total_w += sum(it["gap_before"] for it in items[1:])

    # Binary search smallest line width that fits all items into <= max_lines
    lo = max(base_max_width, total_w / max_lines)
    hi = total_w * 1.15
    best = wrap_rtl_lines(items, hi)
    for _ in range(18):
        mid = 0.5 * (lo + hi)
        cand = wrap_rtl_lines(items, mid)
        if len(cand) <= max_lines:
            best = cand
            hi = mid
        else:
            lo = mid
    return best


# ---------------------------------------------------------------------------
# Auto-Width SVG Writer
# ---------------------------------------------------------------------------

def write_auto_width_slide(
    ayah_key,
    part_idx,
    total_parts,
    slide_lines,
    meta,
    out_file,
    slot_height,
    max_ascent,
    max_descent,
    pad_x,
    pad_y,
    align="center",
    bg_color="",
):
    scale_x = meta["scale_x"]
    scale_y = meta["scale_y"]
    num_lines = len(slide_lines)

    # Measure tight width of EACH line independently
    line_bounds = []
    for line_items in slide_lines:
        mn_x = min(it["bbox_full"][0] + dx for it, dx in line_items)
        mx_x = max(it["bbox_full"][2] + dx for it, dx in line_items)
        line_bounds.append((mn_x, mx_x, mx_x - mn_x))

    # Slide content width shrinks/expands tightly to fit the widest line on THIS slide
    content_w = max(w for _, _, w in line_bounds)
    total_inner_h = num_lines * slot_height
    vb_w = (content_w + 2.0 * pad_x) * scale_x
    vb_h = (total_inner_h + 2.0 * pad_y) * scale_y

    out_root = ET.Element(f"{{{SVG_NS}}}svg", {
        "version": "1.1",
        "viewBox": f"0.00 0.00 {vb_w:.2f} {vb_h:.2f}",
        "width": f"{vb_w:.2f}",
        "height": f"{vb_h:.2f}",
        "data-ayah-key": ayah_key,
        "data-part": str(part_idx),
        "data-total-parts": str(total_parts),
        "data-lines": str(num_lines),
        "data-align": align,
        "data-mushaf": meta["mushaf"],
        "data-edition": meta["edition"],
        "data-riwayah": meta["riwayah"],
        "xml:space": "preserve",
    })

    if bg_color:
        ET.SubElement(out_root, f"{{{SVG_NS}}}rect", {
            "x": "0",
            "y": "0",
            "width": f"{vb_w:.2f}",
            "height": f"{vb_h:.2f}",
            "fill": bg_color,
        })

    tx = pad_x * scale_x
    ty = (total_inner_h + pad_y) * scale_y
    outer_g = ET.SubElement(out_root, f"{{{SVG_NS}}}g", {
        "transform": f"matrix({scale_x:.4f} 0 0 {-scale_y:.4f} {tx:.4f} {ty:.4f})"
    })

    extra_v = slot_height - (max_ascent + max_descent)
    baseline_offset = max_descent + 0.5 * extra_v

    for l_idx, (line_items, (mn_x, mx_x, lw)) in enumerate(zip(slide_lines, line_bounds)):
        slot_bottom_y = total_inner_h - (l_idx + 1) * slot_height
        target_baseline_y = slot_bottom_y + baseline_offset

        # Group into atomic units so markers stay glued to their preceding word
        # and extra justify spacing is ONLY added between separate word units.
        extra_per_gap = 0.0
        unit_indices = []
        if align == "justify" and num_lines > 1 and lw < content_w:
            # Find start indices of each atomic gap (skip gap right before an ayah marker)
            gap_count = 0
            u_idx = 0
            for pos_i, (it, _) in enumerate(line_items):
                if pos_i > 0 and it["type"] != "marker":
                    u_idx += 1
                    gap_count += 1
                unit_indices.append(u_idx)
            extra = content_w - lw
            if gap_count > 0 and (extra / gap_count) <= 12.0:
                extra_per_gap = extra / gap_count
            else:
                unit_indices = [0] * len(line_items)
        else:
            unit_indices = [0] * len(line_items)

        if align == "justify":
            if extra_per_gap > 0:
                # Flush right edge to content_w; extra spacing stretches left edge to 0
                shift_x = content_w - mx_x
            else:
                # Single-line or overly sparse line -> gracefully center
                shift_x = (0.5 * content_w) - (0.5 * (mn_x + mx_x))
        elif align == "center":
            shift_x = (0.5 * content_w) - (0.5 * (mn_x + mx_x))
        else:
            shift_x = content_w - mx_x

        lg = ET.SubElement(outer_g, f"{{{SVG_NS}}}g", {
            "class": "ayah-line",
            "data-line": str(l_idx + 1),
        })

        for (it, dx), u_idx in zip(line_items, unit_indices):
            dy = target_baseline_y - it["y_ref"]
            j_shift = -u_idx * extra_per_gap
            pos_g = ET.SubElement(lg, f"{{{SVG_NS}}}g", {
                "transform": f"translate({dx + shift_x + j_shift:.4f} {dy:.4f})"
            })
            if it["type"] == "word":
                w = it["w"]
                wrap_g = ET.SubElement(pos_g, f"{{{SVG_NS}}}g", {
                    "transform": w["wrapper_transform"]
                })
                wrap_g.append(copy.deepcopy(w["elem"]))
            else:
                pos_g.append(copy.deepcopy(it["mk"]["elem"]))

    out_file.parent.mkdir(parents=True, exist_ok=True)
    ET.ElementTree(out_root).write(out_file, encoding="utf-8", xml_declaration=True)


def main():
    parser = argparse.ArgumentParser(
        description="Split every ayah into auto-width SVG slide(s) of at most 3 lines each."
    )
    parser.add_argument("--input", "-i", required=True, help="Folder containing Mushaf SVG pages")
    parser.add_argument("--output", "-o", required=True, help="Output folder for surah subfolders")
    parser.add_argument("--max-line-width", type=float, default=165.0, help="Soft wrap width per line before breaking (default: 165)")
    parser.add_argument("--max-lines", type=int, default=3, help="Maximum lines per slide (default: 3)")
    parser.add_argument("--slot-height", type=float, default=25.0, help="Minimum height per line slot (default: 25)")
    parser.add_argument("--safety-gap", type=float, default=1.2, help="Extra clearance between tallest & deepest marks (default: 1.2)")
    parser.add_argument("--join-gap", type=float, default=1.8, help="Gap between words joined across line/page breaks")
    parser.add_argument("--marker-gap", type=float, default=2.4, help="Gap before ayah-end ornament marker")
    parser.add_argument("--pad-x", type=float, default=10.0, help="Horizontal padding around each slide")
    parser.add_argument("--pad-y", type=float, default=8.0, help="Vertical padding around each slide")
    parser.add_argument("--align", choices=["center", "right", "justify"], default="justify", help="Horizontal alignment inside each slide (default: justify)")
    parser.add_argument("--bg", default="", help="Optional background color, e.g. #ffffff (default: transparent)")
    args = parser.parse_args()

    in_dir = Path(args.input)
    out_dir = Path(args.output)
    svg_files = sorted(in_dir.glob("*.svg"), key=page_sort_key)
    if not svg_files:
        print(f"No .svg files found in: {in_dir}", file=sys.stderr)
        sys.exit(1)

    print(f"Found {len(svg_files)} SVG page(s) in {in_dir}")
    ayah_words, ayah_markers, meta = collect_all_ayahs(svg_files)

    # Measure global max ascent / descent across all scanned pages
    global_max_asc = 0.0
    global_max_desc = 0.0
    for words in ayah_words.values():
        for w in words:
            global_max_asc = max(global_max_asc, w["bbox_full"][3] - w["y_ref"])
            global_max_desc = max(global_max_desc, w["y_ref"] - w["bbox_full"][1])
    for mk in ayah_markers.values():
        yc = 0.5 * (mk["bbox"][1] + mk["bbox"][3])
        global_max_asc = max(global_max_asc, mk["bbox"][3] - yc)
        global_max_desc = max(global_max_desc, yc - mk["bbox"][1])

    safe_slot_h = global_max_asc + global_max_desc + args.safety_gap
    effective_slot_h = max(args.slot_height, safe_slot_h)
    print(
        f"Vertical metrics — max ascent: {global_max_asc:.2f}, max descent: {global_max_desc:.2f}, "
        f"safe slot height: {safe_slot_h:.2f} -> using slot height: {effective_slot_h:.2f}"
    )

    def ayah_sort_key(k):
        s, a = k.split(":")
        return (int(s), int(a))

    total_files = 0
    surahs_seen = set()

    for key in sorted(ayah_words.keys(), key=ayah_sort_key):
        surah, ayah = map(int, key.split(":"))
        surahs_seen.add(surah)

        words = sorted(ayah_words[key], key=word_order_key)
        items = []
        for idx, w in enumerate(words):
            if idx == 0:
                gap = 0.0
            else:
                prev = words[idx - 1]
                if prev["page"] == w["page"] and prev["line"] == w["line"]:
                    orig_gap = prev["bbox_full"][0] - w["bbox_full"][2]
                    gap = max(0.8, min(orig_gap, 4.0)) if orig_gap > 0 else args.join_gap
                else:
                    gap = args.join_gap
            items.append({
                "type": "word",
                "w": w,
                "bbox_full": w["bbox_full"],
                "y_ref": w["y_ref"],
                "gap_before": gap,
            })

        mk_info = ayah_markers.get(key)
        if mk_info is not None:
            mb = mk_info["bbox"]
            items.append({
                "type": "marker",
                "mk": mk_info,
                "bbox_full": mb,
                "y_ref": 0.5 * (mb[1] + mb[3]),
                "gap_before": args.marker_gap if items else 0.0,
            })

        lines = fit_ayah_in_max_lines(items, base_max_width=args.max_line_width, max_lines=args.max_lines)
        surah_dir = out_dir / f"{surah:03d}"
        out_file = surah_dir / f"{ayah:03d}.svg"
        write_auto_width_slide(
            ayah_key=key,
            part_idx=1,
            total_parts=1,
            slide_lines=lines,
            meta=meta,
            out_file=out_file,
            slot_height=effective_slot_h,
            max_ascent=global_max_asc,
            max_descent=global_max_desc,
            pad_x=args.pad_x,
            pad_y=args.pad_y,
            align=args.align,
            bg_color=args.bg,
        )
        total_files += 1

    print(
        f"\nDone! Generated {total_files} slide SVG(s) "
        f"across {len(surahs_seen)} surah folder(s) inside: {out_dir}"
    )


if __name__ == "__main__":
    main()