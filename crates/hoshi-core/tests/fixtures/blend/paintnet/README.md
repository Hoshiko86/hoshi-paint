# Paint.NET 5.2 blend references

Exports from Paint.NET 5.2 of `../bottom.png` with `../top.png` imported as
the top layer, one PNG per blend mode. The steps are in
[docs/BLEND_REFERENCE.md](../../../../../../docs/BLEND_REFERENCE.md).

Expected files (18):

- `pdn-normal.png`, `pdn-multiply.png`, `pdn-additive.png`,
  `pdn-color-burn.png`, `pdn-color-dodge.png`, `pdn-reflect.png`,
  `pdn-glow.png`, `pdn-overlay.png`, `pdn-difference.png`,
  `pdn-negation.png`, `pdn-lighten.png`, `pdn-darken.png`,
  `pdn-screen.png`, `pdn-xor.png`
- At top-layer opacity 128: `pdn-normal-o128.png`, `pdn-multiply-o128.png`,
  `pdn-screen-o128.png`, `pdn-overlay-o128.png`

Names are lowercase with hyphens. Until these exist, blend tests compare
within a tolerance.
