use super::{EffectError, SourceView, TileBuf};
use crate::Color;

type Bins = [[u32; 256]; 4];

/// Renders clipped disks of radius up to 200 using straight RGBA counts.
pub(super) fn render(
    src: &SourceView<'_>,
    out: &mut TileBuf,
    radius: u32,
    color: impl Fn(u32, &Bins) -> Color,
) -> Result<(), EffectError> {
    render_at(src, out, radius, |_, _, area, bins| color(area, bins))
}

/// Supplies disk center coordinates for effects that also need the source pixel.
pub(super) fn render_at(
    src: &SourceView<'_>,
    out: &mut TileBuf,
    radius: u32,
    color: impl Fn(i64, i64, u32, &Bins) -> Color,
) -> Result<(), EffectError> {
    render_weighted(src, out, radius, |_| 1, color)
}

/// Supplies alpha-weighted bins and the sum of alpha in each clipped disk.
pub(super) fn render_alpha_weighted_at(
    src: &SourceView<'_>,
    out: &mut TileBuf,
    radius: u32,
    color: impl Fn(i64, i64, u32, &Bins) -> Color,
) -> Result<(), EffectError> {
    render_weighted(src, out, radius, |c| u32::from(c.a), color)
}

fn render_weighted(
    src: &SourceView<'_>,
    out: &mut TileBuf,
    radius: u32,
    weight: impl Fn(Color) -> u32,
    color: impl Fn(i64, i64, u32, &Bins) -> Color,
) -> Result<(), EffectError> {
    if radius > 200 {
        return Err(EffectError::InvalidParameter { param: "radius" });
    }
    let cutoff = ((2 * radius + 1).pow(2) + 2) / 4;
    let r = i64::from(radius);
    let mut widths = [0_i64; 401];
    for (dy, half) in (-r..=r).zip(&mut widths) {
        *half = (i64::from(cutoff) - dy * dy).isqrt();
    }

    let (width, height) = src.canvas_size();
    let (left, _, _, _) = src.tile_rect();
    let mut bins = [[0; 256]; 4];
    let mut total = 0;
    for (x, y, pixel) in out.pixels_mut() {
        let first = x == left;
        if first {
            bins = [[0; 256]; 4];
            total = 0;
        }
        let x = i64::from(x);
        for (sy, &half) in (i64::from(y) - r..=i64::from(y) + r).zip(&widths) {
            if !(0..i64::from(height)).contains(&sy) {
                continue;
            }
            let right = x + half;
            if first {
                for sx in (x - half).max(0)..=right.min(i64::from(width) - 1) {
                    let c = src.get(sx, sy);
                    let w = weight(c);
                    update(&mut bins, c, |count| *count += w);
                    total += w;
                }
            } else {
                // Only the previous left endpoint leaves and the new right enters.
                let leaving = x - half - 1;
                if leaving >= 0 {
                    let c = src.get(leaving, sy);
                    let w = weight(c);
                    update(&mut bins, c, |count| *count -= w);
                    total -= w;
                }
                if right < i64::from(width) {
                    let c = src.get(right, sy);
                    let w = weight(c);
                    update(&mut bins, c, |count| *count += w);
                    total += w;
                }
            }
        }
        *pixel = color(x, y.into(), total, &bins);
    }
    Ok(())
}

fn update(bins: &mut Bins, c: Color, change: impl Fn(&mut u32)) {
    for (channel, value) in bins.iter_mut().zip([c.r, c.g, c.b, c.a]) {
        change(&mut channel[usize::from(value)]);
    }
}

/// Returns the first bin reaching the requested rank, treating zero as one.
pub(super) fn percentile(channel: &[u32; 256], rank: u32) -> u8 {
    let rank = rank.max(1);
    let mut sum = 0;
    for (value, count) in (0..=u8::MAX).zip(channel) {
        sum += count;
        if sum >= rank {
            return value;
        }
    }
    u8::MAX
}

/// Counts samples strictly below the center channel value.
pub(super) fn count_below(channel: &[u32; 256], value: u8) -> u32 {
    channel[..usize::from(value)].iter().sum()
}

/// Counts samples equal to the center channel value.
pub(super) fn count_equal(channel: &[u32; 256], value: u8) -> u32 {
    channel[usize::from(value)]
}

/// Returns the lowest occupied bin of a nonempty disk.
pub(super) fn lowest(channel: &[u32; 256]) -> u8 {
    percentile(channel, 1)
}

/// Returns the highest occupied bin of a nonempty disk.
pub(super) fn highest(channel: &[u32; 256]) -> u8 {
    (0..=u8::MAX)
        .zip(channel)
        .rev()
        .find_map(|(value, &count)| (count != 0).then_some(value))
        .unwrap_or_default()
}
