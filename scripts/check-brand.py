"""Check approved geometry and exports without loading a desktop font."""
import hashlib
from pathlib import Path
from struct import unpack_from
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1] / "site" / "brand"
NS = "{http://www.w3.org/2000/svg}"


def png_size(name):
    raw = (ROOT / name).read_bytes()
    assert raw.startswith(b"\x89PNG\r\n\x1a\n")
    return unpack_from(">II", raw, 16)


def check():
    for color, ink, paper in [("black", "#000000", "#FFFFFF"), ("white", "#FFFFFF", "#000000")]:
        for layout, transparent in [("symbol", True), ("horizontal", True), ("horizontal", False)]:
            horizontal = layout == "horizontal"
            suffix = "-transparent" if transparent and horizontal else ""
            name = f"waybrace-{layout}-{color}{suffix}"
            svg = ElementTree.parse(ROOT / f"{name}.svg").getroot()
            assert svg.attrib["viewBox"] == ("0 0 560 180" if horizontal else "0 0 256 256")
            assert svg.find(f".//{NS}text") is None
            rect = svg.find(NS + "rect")
            assert (rect is None) == transparent
            if rect is not None:
                assert rect.attrib["fill"] == paper
            paths = svg.findall(f".//{NS}path")
            assert len(paths) == (2 if horizontal else 1)
            assert (svg.find(NS + "g") if horizontal else paths[0]).attrib["fill"] == ink
            assert paths[0].attrib["transform"] == (
                "translate(84.3, 56.0) scale(0.565)" if horizontal else "translate(51.577, 68.074)")
            assert [hashlib.sha256(p.attrib["d"].encode()).hexdigest() for p in paths] == APPROVED[:len(paths)]
            assert png_size(name + ".png") == ((2240, 720) if horizontal else (1024, 1024))

    ico = (ROOT / "favicon.ico").read_bytes()
    assert unpack_from("<HHH", ico) == (0, 1, 3)
    for index, size in enumerate([16, 32, 48]):
        assert png_size(f"favicon-{size}.png") == (size, size)
        assert unpack_from("BB", ico, 6 + index * 16) == (size, size)
    for name, size in [("apple-touch-icon", 180), ("icon-192", 192), ("icon-512", 512)]:
        assert png_size(name + ".png") == (size, size)


APPROVED = ['98e57d389ff6dbccf8267d405cd26f904b2922ac855e0d63222a0ce65bf1c18a', '509b7b5de22b5d2b05c03046a078502b47ab0f2746573ad2210ed4eafd57288e']
if __name__ == "__main__":
    check()
