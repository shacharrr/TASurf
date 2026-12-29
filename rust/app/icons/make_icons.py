"""Write every size of the app icon Tauri wants from the logo (needs Pillow and CairoSVG):

    python rust/app/icons/make_icons.py

A player surfing a ramp along a TAS line. logo.svg is the whole drawing; logo-small.svg, for 24 pixels and less, has
fewer and thicker shapes. The page draws the same two (#logo and #logosmall in tasurf/editor_static/index.html).
"""

import io
from pathlib import Path

import cairosvg
from PIL import Image

HERE = Path(__file__).resolve().parent


def drawn(size: int) -> Image.Image:
    svg = HERE / ("logo-small.svg" if size <= 24 else "logo.svg")
    return Image.open(io.BytesIO(cairosvg.svg2png(url=str(svg), output_width=size, output_height=size))).convert("RGBA")


def main():
    drawn(32).save(HERE / "32x32.png")
    drawn(128).save(HERE / "128x128.png")
    drawn(256).save(HERE / "128x128@2x.png")
    drawn(512).save(HERE / "icon.png")
    sizes = [16, 24, 32, 48, 64, 128, 256]
    drawn(256).save(HERE / "icon.ico", sizes=[(n, n) for n in sizes], append_images=[drawn(n) for n in sizes[:-1]])
    drawn(1024).save(HERE / "icon.icns")
    print("wrote", ", ".join(sorted(p.name for p in HERE.iterdir() if p.suffix not in (".py", ".svg"))))


if __name__ == "__main__":
    main()
