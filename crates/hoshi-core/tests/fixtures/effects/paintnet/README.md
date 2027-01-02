# Paint.NET 5.2 effect references

The reference PNGs are exported by the Paint.NET references workflow (`set: effects`).
Run `python3 scripts/effect_fixtures.py` from the repository root to regenerate the inputs.

- `edge.png` (128×128) has an opaque dark gray square with a one-pixel half-alpha
  gray ring. Hidden magenta reveals whether Sharpen samples transparent pixels.
  The bottom 16 rows sweep alpha from 0 to 255 over light gray.
- `ramp.png` (256×64) has four opaque 16-row ramps from black to white, red,
  green and blue respectively.

| File | Input | Menu path | Setting |
| --- | --- | --- | --- |
| `fx-sharpen-default.png` | edge | Effects → Photo → Sharpen | Defaults |
| `fx-sharpen-max.png` | edge | Effects → Photo → Sharpen | Amount max |
| `fx-highlights-shadows-default.png` | ramp | Adjustments → Highlights / Shadows | Defaults |
| `fx-highlights-max.png` | ramp | Adjustments → Highlights / Shadows | Highlights max |
| `fx-shadows-max.png` | ramp | Adjustments → Highlights / Shadows | Shadows max |
| `fx-exposure-min.png` | ramp | Adjustments → Exposure | Exposure min |
| `fx-exposure-max.png` | ramp | Adjustments → Exposure | Exposure max |
| `fx-temperature-min.png` | ramp | Adjustments → Temperature / Tint | Temperature min |
| `fx-temperature-max.png` | ramp | Adjustments → Temperature / Tint | Temperature max |
| `fx-tint-min.png` | ramp | Adjustments → Temperature / Tint | Tint min |
| `fx-tint-max.png` | ramp | Adjustments → Temperature / Tint | Tint max |

The driver reads limits from each dialog and records the initial values and
ranges in `fx/effects.md`. Unlisted controls keep their defaults.
