# Waybrace artwork

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../site/brand/waybrace-horizontal-white-transparent.svg">
  <img src="../site/brand/waybrace-horizontal-black-transparent.svg" width="280" alt="Waybrace">
</picture>

The [masters and exports](../site/brand/) use the ink color in the filename.
Black and white horizontal masters include the original contrasting background.
Use the transparent files on a surface with adequate contrast.

| Artwork | Black ink | White ink |
| --- | --- | --- |
| Horizontal | [SVG](../site/brand/waybrace-horizontal-black.svg) · [PNG](../site/brand/waybrace-horizontal-black.png) | [SVG](../site/brand/waybrace-horizontal-white.svg) · [PNG](../site/brand/waybrace-horizontal-white.png) |
| Transparent | [SVG](../site/brand/waybrace-horizontal-black-transparent.svg) · [PNG](../site/brand/waybrace-horizontal-black-transparent.png) | [SVG](../site/brand/waybrace-horizontal-white-transparent.svg) · [PNG](../site/brand/waybrace-horizontal-white-transparent.png) |
| Symbol | [SVG](../site/brand/waybrace-symbol-black.svg) · [PNG](../site/brand/waybrace-symbol-black.png) | [SVG](../site/brand/waybrace-symbol-white.svg) · [PNG](../site/brand/waybrace-symbol-white.png) |

The lowercase wordmark was shaped with HarfBuzz and outlined with FontTools
using Inter Medium 4.001 (weight 500, Fontsource Inter 5.3.2, Latin normal).
The original 560 × 180 coordinate system places the text at (195.7, 110)
with a 68-unit em and −0.025em tracking. All SVGs render without a font.
The symbol paths, transforms and margins are fixed.

Run `uv run scripts/export-brand.py` to rebuild the 2240 × 720 and
1024 × 1024 PNGs, adaptive favicon, ICO and mobile icons from the masters.
Use the standalone symbol for browser icons. Keep operator navigation text-only.
