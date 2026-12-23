use crate::convert;

// Clip in image coordinates before iterating so offscreen boundaries cost nothing.
pub(super) struct GridAxis {
    pub(super) span: std::ops::Range<usize>,
    origin: f64,
    step: f64,
    extent: u32,
}

impl GridAxis {
    pub(super) fn new(offset: f64, zoom: f64, scale: f64, extent: u32, limit: u32) -> Self {
        let origin = offset * scale;
        let step = zoom * scale;
        let clip =
            |value: f64| convert::saturating_usize(value.round().clamp(0., f64::from(limit)));
        Self {
            span: clip(origin)..clip(origin + step * f64::from(extent)),
            origin,
            step,
            extent,
        }
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = usize> {
        let first = convert::saturating_u32((-self.origin / self.step).floor()).max(1);
        let end = convert::saturating_u32(
            ((convert::index_f64(self.span.end) - self.origin) / self.step).ceil(),
        )
        .min(self.extent);
        (first..end)
            .map(|i| (self.origin + f64::from(i) * self.step).round())
            .filter(|&position| position >= 0.)
            .map(convert::saturating_usize)
            .filter(|position| self.span.contains(position))
    }
}

// Walk the dominant axis so diagonals stay one pixel wide. Keep offsets from
// the original start so clipping does not start a new dash at the viewport edge.
pub(super) fn draw_selection_segment(
    pixels: &mut [[u8; 4]],
    size: [u32; 2],
    start: [i64; 2],
    end: [i64; 2],
    dash_offset: i64,
) -> i64 {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let [width, height] = size.map(i64::from);
    let steep = dy.abs() > dx.abs();
    let (major, minor, delta, rise, limit, cross_limit) = if steep {
        (start[1], start[0], dy, dx, height, width)
    } else {
        (start[0], start[1], dx, dy, width, height)
    };
    let length = delta.abs();
    // A segment that projects to one point can still make a tiny selection visible.
    let last_step = (length - 1).max(0);
    if minor.min(minor + rise) >= cross_limit || minor.max(minor + rise) < 0 {
        return length;
    }
    let (first, last) = if delta < 0 {
        ((major - limit + 1).max(0), major.min(last_step))
    } else {
        ((-major).max(0), (limit - 1 - major).min(last_step))
    };
    let slope = convert::signed_f64(rise) / convert::signed_f64(length.max(1));
    for step in first..=last {
        let along = major + delta.signum() * step;
        let across = minor + convert::saturating_i64((slope * convert::signed_f64(step)).round());
        if !(0..cross_limit).contains(&across) {
            continue;
        }
        let (x, y) = if steep {
            (across, along)
        } else {
            (along, across)
        };
        if let Ok(index) = usize::try_from(y * width + x)
            && let Some(pixel) = pixels.get_mut(index)
        {
            let value = if (dash_offset + step) % 8 < 4 { 0 } else { 255 };
            *pixel = [value, value, value, 255];
        }
    }
    length
}
