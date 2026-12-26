# /// script
# requires-python = ">=3.12"
# dependencies = ["resvg-py==0.6.0", "pillow==13.0.0"]
# ///
"""Rasterize the approved, outlined masters. Run with uv run scripts/export-brand.py."""
from io import BytesIO
from pathlib import Path

from PIL import Image
from resvg_py import svg_to_bytes

ROOT = Path(__file__).resolve().parents[1] / "site" / "brand"


def raster(name, width):
    return svg_to_bytes(svg_path=str(ROOT / name), width=width, skip_system_fonts=True)


for ink in ("black", "white"):
    for name, width in (
        (f"waybrace-horizontal-{ink}", 2240),
        (f"waybrace-horizontal-{ink}-transparent", 2240),
        (f"waybrace-symbol-{ink}", 1024),
    ):
        (ROOT / f"{name}.png").write_bytes(raster(f"{name}.svg", width))

symbol = "waybrace-symbol-black.svg"
light = (ROOT / symbol).read_text()
adaptive = light.replace('  <path', '''  <style>@media (prefers-color-scheme: dark) { path { fill: #fff } }</style>
  <path''')
(ROOT / "favicon.svg").write_text(adaptive)
sizes = (16, 32, 48)
icons = []
for size in sizes:
    data = raster(symbol, size)
    (ROOT / f"favicon-{size}.png").write_bytes(data)
    icons.append(Image.open(BytesIO(data)))
icons[-1].save(ROOT / "favicon.ico", sizes=[i.size for i in icons], append_images=icons[:-1])
for size, name in [(180, "apple-touch-icon"), (192, "icon-192"), (512, "icon-512")]:
    icon = Image.new("RGB", (size, size), "white")
    mark = Image.open(BytesIO(raster(symbol, size)))
    icon.paste(mark, mask=mark.getchannel("A"))
    icon.save(ROOT / f"{name}.png")
