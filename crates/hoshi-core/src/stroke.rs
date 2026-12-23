//! Validated brush styles and sparse, maximum-combined stroke coverage.

mod segment;
mod tip;

use segment::{Segment, Taper};
pub use tip::{BrushTip, Hardness, Pressure, Spacing, TipShape};

use crate::convert::{saturating_u8, size_u64};
use crate::{
    Color, Error, FillPattern, MemoryReservation, TILE_SIZE, geometry::Point, mask::MaskStore,
};

/// Paint uses straight-alpha source-over; erase preserves RGB until alpha is zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeBlend {
    /// Paint this straight-alpha color with the supplied coverage.
    Paint(Color),
    /// Reduce destination alpha by the supplied coverage.
    Erase,
}

impl StrokeBlend {
    /// Zero coverage preserves the destination, including invisible RGB.
    pub(crate) fn apply(self, destination: Color, coverage: u8) -> Color {
        if coverage == 0 {
            return destination;
        }
        let scale_alpha = |alpha: u8, factor: u8| {
            let scaled = (u32::from(alpha) * u32::from(factor) + 127) / 255;
            saturating_u8(f64::from(scaled))
        };
        match self {
            Self::Paint(mut source) => {
                source.a = scale_alpha(source.a, coverage);
                if source.a == 0 {
                    return destination;
                }
                source.over(destination, 255)
            }
            Self::Erase => {
                let alpha = scale_alpha(destination.a, 255 - coverage);
                if alpha == 0 {
                    Color::TRANSPARENT
                } else {
                    Color {
                        a: alpha,
                        ..destination
                    }
                }
            }
        }
    }
}

/// Validated circular tip and blend operation for one stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrokeStyle {
    /// Diameter and sampling mode shared by every segment in the stroke.
    pub tip: BrushTip,
    /// Paint or erase operation applied to accumulated coverage.
    pub blend: StrokeBlend,
}

/// Sparse coverage clipped to `width` by `height` document pixels. Tile buffers
/// own budget reservations; revisiting a pixel combines coverage with maximum.
pub(crate) struct CoverageMask {
    width: u32,
    height: u32,
    tiles: MaskStore,
}

type RecordPixel<'a> = dyn FnMut(u32, u32, u8) -> Result<(), Error> + 'a;

impl CoverageMask {
    /// Nonzero stroke coverage bounds with exclusive right and bottom edges.
    pub(crate) fn covered_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        self.tiles.covered_bounds()
    }

    /// Starts empty without allocating any pixel buffers, including for zero sizes.
    pub(crate) fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            tiles: MaskStore::new(width, height, 0),
        }
    }

    /// Stamps a finite capsule, clipping off-canvas endpoints. All new buffers
    /// are reserved before existing coverage is changed; failure is atomic.
    pub(crate) fn stamp_segment(
        &mut self,
        from: Point,
        to: Point,
        tip: BrushTip,
    ) -> Result<(), Error> {
        let segment = Segment::new(from, to, tip)?;
        self.stamp(tip.fill, |width, height, record| {
            segment.visit(width, height, record)
        })
    }

    /// Returns the remaining distance to the next dab at the ending pressure.
    pub(crate) fn extend_with_pressure(
        &mut self,
        from: Point,
        to: Point,
        tip: BrushTip,
        carry: f64,
        start: Pressure,
        end: Pressure,
    ) -> Result<f64, Error> {
        let initial = tip.scaled(start);
        let final_tip = tip.scaled(end);
        if initial.width == final_tip.width {
            return self.extend(from, to, initial, carry);
        }
        let dx = to.x - from.x;
        let dy = to.y - from.y;
        let length = dx.hypot(dy);
        if !length.is_finite() {
            return Err(Error::InvalidStroke);
        }
        if length == 0. {
            self.stamp_segment(to, to, final_tip)?;
            return Ok(carry * (final_tip.width / initial.width));
        }
        let mut taper = Taper {
            first: tip.width * f64::from(start.0),
            last: tip.width * f64::from(end.0),
            length,
        };
        if tip.spacing.get() <= 50 {
            // As for a fixed capsule, dense dabs form a continuous stroke.
            let widest = if initial.width > final_tip.width {
                initial
            } else {
                final_tip
            };
            let mut segment = Segment::new(from, to, widest)?;
            if segment.from != from {
                std::mem::swap(&mut taper.first, &mut taper.last);
            }
            segment.taper = Some(taper);
            self.stamp(tip.fill, |w, h, record| {
                segment.visit(w, h, &mut *record)?;
                // The trailing half of a growing dab can overlap the narrower ramp.
                if final_tip.width > initial.width {
                    Segment::new(to, to, final_tip)?.visit(w, h, record)?;
                }
                Ok(())
            })?;
            return Ok(0.);
        }
        let unit = Point::new(dx / length, dy / length);
        self.stamp_spaced(from, unit, tip, carry, taper)
    }

    fn stamp_spaced(
        &mut self,
        from: Point,
        unit: Point,
        tip: BrushTip,
        carry: f64,
        taper: Taper,
    ) -> Result<f64, Error> {
        let Taper {
            first,
            last,
            length,
        } = taper;
        let spacing = f64::from(tip.spacing.get()) / 100.;
        // Count dabs by integrating 1 / spacing along the linear width ramp.
        // This preserves fractional spacing across samples and lets us skip
        // off-canvas dabs without iterating over an unbounded segment.
        let base = dab_phase(first);
        let span = dab_phase(last) - base;
        let count = length * (span / (last - first) / spacing);
        if !count.is_finite() {
            return Err(Error::InvalidStroke);
        }
        let next = if carry == 0. {
            1.
        } else {
            carry / (spacing * first.max(BrushTip::MIN_WIDTH))
        };
        if count < next {
            return Ok((next - count) * spacing * last.max(BrushTip::MIN_WIDTH));
        }
        self.stamp(tip.fill, |w, h, record| {
            let Some((a, b)) = dab_interval(from, unit, length, w, h, tip.width / 2. + 0.5) else {
                return Ok(());
            };
            let phase =
                |d| (dab_phase(first + (last - first) * (d / length)) - base) / span * count;
            let begin = (phase(a) - next).ceil().max(0.);
            let finish = (phase(b) - next).floor();
            let mut index = begin;
            while index <= finish {
                let t = (next + index) / count;
                let value = base + span * t;
                let width = if value <= 0. {
                    BrushTip::MIN_WIDTH * (1. + value)
                } else {
                    BrushTip::MIN_WIDTH * value.exp()
                };
                let distance = (width - first) / (last - first) * length;
                let center = Point::new(
                    unit.x.mul_add(distance, from.x),
                    unit.y.mul_add(distance, from.y),
                );
                let dab = BrushTip {
                    width: width.max(BrushTip::MIN_WIDTH),
                    ..tip
                };
                Segment::new(center, center, dab)?.visit(w, h, &mut *record)?;
                if index + 1. == index {
                    break;
                }
                index += 1.;
            }
            Ok(())
        })?;
        Ok((1. - (count - next).rem_euclid(1.)) * spacing * last.max(BrushTip::MIN_WIDTH))
    }

    /// Stamps one pointer segment, returning the distance to the next dab.
    pub(crate) fn extend(
        &mut self,
        from: Point,
        to: Point,
        tip: BrushTip,
        carry: f64,
    ) -> Result<f64, Error> {
        let step = (f64::from(tip.spacing.get()) * tip.width / 100.).max(0.5);
        if step <= tip.width / 2. {
            self.stamp_segment(from, to, tip)?;
            return Ok(0.);
        }

        let dx = to.x - from.x;
        let dy = to.y - from.y;
        let length = dx.hypot(dy);
        if !length.is_finite() {
            return Err(Error::InvalidStroke);
        }
        let carry = if carry == 0. { step } else { carry };
        if length < carry {
            return Ok(carry - length);
        }

        let unit = Point::new(dx / length, dy / length);
        self.stamp(tip.fill, |width, height, record| {
            let reach = tip.width / 2. + 0.5;
            let Some((start, end)) = dab_interval(from, unit, length, width, height, reach) else {
                return Ok(());
            };
            let start = start.max(carry);
            let phase = (start - carry).rem_euclid(step);
            let mut offset = if phase == 0. { 0. } else { step - phase };
            let origin = Point::new(unit.x.mul_add(start, from.x), unit.y.mul_add(start, from.y));
            while offset <= end - start {
                let center = Point::new(
                    unit.x.mul_add(offset, origin.x),
                    unit.y.mul_add(offset, origin.y),
                );
                Segment::new(center, center, tip)?.visit(width, height, &mut *record)?;
                offset += step;
            }
            Ok(())
        })?;
        Ok(step - (length - carry).rem_euclid(step))
    }

    fn stamp(
        &mut self,
        fill: FillPattern,
        visit: impl FnOnce(u32, u32, &mut RecordPixel<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut pixels = Vec::new();
        let mut scratch = Vec::new();
        let mut pending = self.tiles.reserve_tiles();
        visit(self.width, self.height, &mut |x, y, value| {
            if fill != FillPattern::Solid && !fill.foreground(f64::from(x), f64::from(y)) {
                return Ok(());
            }
            pending.reserve_pixel(x, y)?;
            if pixels.len() == pixels.capacity() {
                let additional = pixels.capacity().max(16);
                let bytes = additional
                    .checked_mul(std::mem::size_of::<(u32, u32, u8)>())
                    .ok_or(Error::MemoryLimit)?;
                let reservation = MemoryReservation::new(size_u64(bytes)?)?;
                pixels
                    .try_reserve_exact(additional)
                    .map_err(|_| Error::MemoryLimit)?;
                scratch.try_reserve(1).map_err(|_| Error::MemoryLimit)?;
                scratch.push(reservation);
            }
            pixels.push((x, y, value));
            Ok(())
        })?;
        pending.commit()?;
        for (x, y, value) in pixels {
            self.tiles.set_max(x, y, value)?;
        }
        Ok(())
    }

    /// Returns zero outside the document and in untouched tiles.
    pub(crate) fn coverage(&self, x: u32, y: u32) -> u8 {
        self.tiles.get(x, y)
    }

    /// Yields occupied tile rectangles as `(left, top, right, bottom)`, with
    /// exclusive right/bottom bounds clipped to the document; order is unspecified.
    pub(crate) fn covered_rects(&self) -> impl Iterator<Item = (u32, u32, u32, u32)> + '_ {
        self.tiles.stored_tiles().map(|((tx, ty), _)| {
            let x = tx * TILE_SIZE;
            let y = ty * TILE_SIZE;
            (
                x,
                y,
                x.saturating_add(TILE_SIZE).min(self.width),
                y.saturating_add(TILE_SIZE).min(self.height),
            )
        })
    }

    /// Whether every document pixel still has zero coverage.
    pub(crate) fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
}

// Antiderivative of 1 / max(width, MIN_WIDTH), continuous at the clamp.
fn dab_phase(width: f64) -> f64 {
    let ratio = width / BrushTip::MIN_WIDTH;
    if ratio <= 1. { ratio - 1. } else { ratio.ln() }
}

// Restrict the dab walk to centers whose coverage can reach the canvas.
fn dab_interval(
    from: Point,
    unit: Point,
    length: f64,
    width: u32,
    height: u32,
    reach: f64,
) -> Option<(f64, f64)> {
    let mut start: f64 = 0.;
    let mut end = length;
    for (origin, direction, size) in [(from.x, unit.x, width), (from.y, unit.y, height)] {
        let low = -reach;
        let high = f64::from(size) + reach;
        if direction == 0. {
            if origin < low || origin > high {
                return None;
            }
        } else {
            let a = (low - origin) / direction;
            let b = (high - origin) / direction;
            start = start.max(a.min(b));
            end = end.min(a.max(b));
        }
    }
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod tests;
