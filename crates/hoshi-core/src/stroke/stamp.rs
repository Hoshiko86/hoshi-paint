use super::segment::{Segment, Taper};
use super::{BrushTip, CoverageMask, Error, FillPattern, Point, Pressure, RecordPixel};
use crate::{MemoryReservation, convert::size_u64};

impl CoverageMask {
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
        let revision = crate::pixels::next_tile_id()?;
        pending.commit()?;
        let mut last_changed = None;
        for (x, y, value) in pixels {
            let changed = value > self.tiles.get(x, y);
            self.tiles.set_max(x, y, value)?;
            if changed {
                let key = (x / crate::TILE_SIZE, y / crate::TILE_SIZE);
                if last_changed != Some(key) {
                    self.revisions.insert(key, revision);
                    last_changed = Some(key);
                }
            }
        }
        Ok(())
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
