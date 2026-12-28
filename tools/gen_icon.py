"""Generate the app icon (assets/icon.ico + assets/icon_256.rgba).

The mark matches the in-app brand tile: an accent (#346BF1) rounded square
with the Lucide "audio-lines" waveform in white.
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
SIZE = 256
SUPERSAMPLE = 4
SCALE = SIZE * SUPERSAMPLE
ACCENT = (0x34, 0x6B, 0xF1, 255)
WHITE = (255, 255, 255, 255)

# Lucide audio-lines (24x24 viewBox, stroke-width 2, round caps).
BARS = [
    (2, 10, 13),
    (6, 6, 17),
    (10, 3, 21),
    (14, 8, 15),
    (18, 5, 18),
    (22, 10, 13),
]


def main() -> None:
    big = Image.new("RGBA", (SCALE, SCALE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(big)
    draw.rounded_rectangle(
        (0, 0, SCALE - 1, SCALE - 1), radius=int(SCALE * 0.225), fill=ACCENT
    )

    # Map the 24-unit icon box into the inner 72% of the tile.
    inner = SCALE * 0.72
    offset = (SCALE - inner) / 2.0
    unit = inner / 24.0
    stroke = 2.0 * unit
    radius = stroke / 2.0

    for x, y1, y2 in BARS:
        cx = offset + x * unit
        top = offset + y1 * unit
        bottom = offset + y2 * unit
        draw.rounded_rectangle(
            (cx - radius, top, cx + radius, bottom), radius=radius, fill=WHITE
        )

    icon = big.resize((SIZE, SIZE), Image.Resampling.LANCZOS)
    ASSETS.mkdir(parents=True, exist_ok=True)
    (ASSETS / "icon_256.rgba").write_bytes(icon.tobytes())
    icon.save(
        ASSETS / "icon.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )
    icon.save(ASSETS / "icon.png")
    print(f"wrote {ASSETS / 'icon.ico'} and icon_256.rgba ({SIZE * SIZE * 4} bytes)")


if __name__ == "__main__":
    main()
