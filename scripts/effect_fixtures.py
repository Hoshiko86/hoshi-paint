"""Generate straight RGBA8 inputs for the Paint.NET effect references."""

from pathlib import Path

from blend_fixtures import png


OUT = Path(__file__).resolve().parents[1] / "crates/hoshi-core/tests/fixtures/effects"


def ramp(x, y):
    return ((x, x, x, 255), (x, 0, 0, 255), (0, x, 0, 255), (0, 0, x, 255))[y // 16]


def edge(x, y):
    if y >= 112:
        return 200, 200, 200, (255 * x + 63) // 127
    if 32 <= x < 96 and 32 <= y < 96:
        return 64, 64, 64, 255
    if 31 <= x <= 96 and 31 <= y <= 96:
        return 64, 64, 64, 128
    # Hidden magenta exposes filters that sample RGB under transparent pixels.
    return 255, 0, 255, 0


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for name, width, height, pixel in (("ramp", 256, 64, ramp), ("edge", 128, 128, edge)):
        rows = (b"".join(bytes(pixel(x, y)) for x in range(width)) for y in range(height))
        (OUT / f"{name}.png").write_bytes(png(width, height, rows))


if __name__ == "__main__":
    main()
