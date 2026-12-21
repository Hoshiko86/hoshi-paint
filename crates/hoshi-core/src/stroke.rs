//! Validated brush styles and sparse, maximum-combined stroke coverage.

use crate::convert::{saturating_u8, saturating_u32, size_u64};
use crate::{
    Color, Error, FillPattern, MemoryReservation, TILE_SIZE, geometry::Point, mask::MaskStore,
};

/// Finite pen pressure in the inclusive range 0–1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressure(f32);

impl Pressure {
    /// Uses the full configured brush width.
    pub const FULL: Self = Self(1.0);

    /// The pressure as a value in 0–1.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }

    /// Rejects nonfinite or out-of-range samples.
    pub fn new(value: f32) -> Result<Self, Error> {
        if !(0.0..=1.0).contains(&value) {
            return Err(Error::InvalidStroke);
        }
        Ok(Self(value))
    }
}

/// A validated brush hardness percentage in the inclusive range 0–100.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hardness(u8);

impl Hardness {
    /// Full hardness preserves the linear antialiasing edge.
    pub const HARD: Self = Self(100);
    /// The default percentage for soft brush settings.
    pub const DEFAULT: Self = Self(75);

    /// Returns the hardness percentage or rejects values above 100.
    pub const fn new(percent: u8) -> Result<Self, Error> {
        if percent > 100 {
            return Err(Error::InvalidStroke);
        }
        Ok(Self(percent))
    }

    /// Returns the validated percentage.
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A validated brush spacing percentage in the inclusive range 1–1000.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spacing(u16);

impl Spacing {
    /// The default spacing as a percentage of the tip diameter.
    pub const DEFAULT: Self = Self(15);

    /// Rejects percentages outside the supported range.
    pub const fn new(percent: u16) -> Result<Self, Error> {
        if percent == 0 || percent > 1000 {
            return Err(Error::InvalidStroke);
        }
        Ok(Self(percent))
    }

    /// Returns the validated percentage.
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// The footprint shape of a brush tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipShape {
    /// A circular footprint.
    Round,
}

/// A finite brush width in document pixels and its shape, edge, and fill settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushTip {
    width: f64,
    antialias: bool,
    shape: TipShape,
    hardness: Hardness,
    spacing: Spacing,
    fill: FillPattern,
}

impl BrushTip {
    /// Smallest supported diameter in document pixels.
    pub const MIN_WIDTH: f64 = 1.0;
    /// Largest supported diameter in document pixels.
    pub const MAX_WIDTH: f64 = 2000.0;
    /// A two-pixel hard circular tip with antialiasing enabled.
    pub const DEFAULT: Self = Self {
        width: 2.0,
        antialias: true,
        shape: TipShape::Round,
        hardness: Hardness::HARD,
        spacing: Spacing::DEFAULT,
        fill: FillPattern::Solid,
    };

    /// Creates a hard circular tip, rejecting nonfinite or out-of-range widths.
    pub fn new(width: f64, antialias: bool) -> Result<Self, Error> {
        if !width.is_finite() || !(Self::MIN_WIDTH..=Self::MAX_WIDTH).contains(&width) {
            return Err(Error::InvalidStroke);
        }
        Ok(Self {
            width,
            antialias,
            ..Self::DEFAULT
        })
    }

    /// Scales only the diameter, preserving at least a one-pixel tip.
    pub(crate) fn scaled(self, pressure: Pressure) -> Self {
        Self {
            width: (self.width * f64::from(pressure.0)).max(Self::MIN_WIDTH),
            ..self
        }
    }

    /// Returns the validated diameter in document pixels.
    pub const fn width(self) -> f64 {
        self.width
    }

    /// Whether capsule edges use fractional pixel-center coverage.
    pub const fn antialias(self) -> bool {
        self.antialias
    }

    /// Returns this tip with the supplied hardness.
    pub const fn with_hardness(self, hardness: Hardness) -> Self {
        Self { hardness, ..self }
    }

    /// Returns this tip with the supplied spacing.
    pub const fn with_spacing(self, spacing: Spacing) -> Self {
        Self { spacing, ..self }
    }

    /// Returns this tip with a fill pattern anchored at the document origin.
    pub const fn with_fill(self, fill: FillPattern) -> Self {
        Self { fill, ..self }
    }

    /// Returns the tip's hardness, which applies when antialiasing is enabled.
    pub const fn hardness(self) -> Hardness {
        self.hardness
    }

    /// Returns the tip's footprint shape.
    pub const fn shape(self) -> TipShape {
        self.shape
    }
}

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

fn edge_coverage(distance: f64, radius: f64, antialias: bool, hardness: Hardness) -> u8 {
    if !antialias {
        return u8::from(distance <= radius) * 255;
    }
    let outer = radius + 0.5;
    if hardness == Hardness::HARD {
        return saturating_u8(((outer - distance).clamp(0.0, 1.0) * 255.0).round());
    }

    let inner = (radius * f64::from(hardness.get()) / 100.0)
        .min(radius - 0.5)
        .max(0.0);
    let t = ((outer - distance) / (outer - inner)).clamp(0.0, 1.0);
    saturating_u8((t * t * (3.0 - 2.0 * t) * 255.0).round())
}

struct Taper {
    first: f64,
    last: f64,
    length: f64,
}

struct Segment {
    from: Point,
    to: Point,
    unit: Point,
    offset: f64,
    taper: Option<Taper>,
    tip: BrushTip,
}

impl Segment {
    fn new(from: Point, to: Point, tip: BrushTip) -> Result<Self, Error> {
        if ![from.x, from.y, to.x, to.y].into_iter().all(f64::is_finite) {
            return Err(Error::InvalidStroke);
        }
        // A capsule is symmetric, so put the endpoints in a canonical order.
        // Reversed segments then run identical arithmetic and stamp identical
        // coverage, keeping boundary pixels deterministic.
        let (from, to) = if from
            .x
            .total_cmp(&to.x)
            .then(from.y.total_cmp(&to.y))
            .is_gt()
        {
            (to, from)
        } else {
            (from, to)
        };
        // Normalize before subtraction so opposing finite endpoints cannot
        // overflow their direction vector (for example -f64::MAX to MAX).
        let scale = from
            .x
            .abs()
            .max(from.y.abs())
            .max(to.x.abs())
            .max(to.y.abs())
            .max(1.0);
        let dx = to.x / scale - from.x / scale;
        let dy = to.y / scale - from.y / scale;
        let length = dx.hypot(dy);
        let unit = if length == 0.0 {
            Point::default()
        } else {
            Point::new(dx / length, dy / length)
        };
        let offset = from.x * unit.y - from.y * unit.x;
        Ok(Self {
            from,
            to,
            unit,
            offset,
            taper: None,
            tip,
        })
    }

    fn distance(&self, point: Point) -> f64 {
        let from = Point::new(point.x - self.from.x, point.y - self.from.y);
        let to = Point::new(point.x - self.to.x, point.y - self.to.y);
        if self.unit == Point::default() || from.x * self.unit.x + from.y * self.unit.y <= 0.0 {
            from.x.hypot(from.y)
        } else if to.x * self.unit.x + to.y * self.unit.y >= 0.0 {
            to.x.hypot(to.y)
        } else {
            (point.x * self.unit.y - point.y * self.unit.x - self.offset).abs()
        }
    }

    fn coverage(&self, x: u32, y: u32) -> u8 {
        let point = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
        let distance = self.distance(point);
        let width = if let Some(taper) = &self.taper {
            let along =
                (point.x - self.from.x) * self.unit.x + (point.y - self.from.y) * self.unit.y;
            (taper.first + (taper.last - taper.first) * (along / taper.length).clamp(0., 1.))
                .max(BrushTip::MIN_WIDTH)
        } else {
            self.tip.width
        };
        let radius = width / 2.0;
        edge_coverage(distance, radius, self.tip.antialias, self.tip.hardness)
    }

    fn visit(
        &self,
        width: u32,
        height: u32,
        mut visitor: impl FnMut(u32, u32, u8) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let reach = self.tip.width / 2.0 + if self.tip.antialias { 0.5 } else { 0.0 };
        let first = saturating_u32(
            (self.from.y.min(self.to.y) - reach)
                .floor()
                .clamp(0.0, f64::from(height)),
        );
        let end = saturating_u32(
            (self.from.y.max(self.to.y) + reach)
                .ceil()
                .clamp(0.0, f64::from(height)),
        );
        for y in first..end {
            let (left, right) = self.row_bounds(f64::from(y) + 0.5, reach);
            let start = saturating_u32(left.floor().clamp(0.0, f64::from(width)));
            let end = saturating_u32(right.ceil().clamp(0.0, f64::from(width)));
            for x in start..end {
                let coverage = self.coverage(x, y);
                if coverage != 0 {
                    visitor(x, y, coverage)?;
                }
            }
        }
        Ok(())
    }

    fn row_bounds(&self, y: f64, reach: f64) -> (f64, f64) {
        if self.from.y == self.to.y {
            return (
                self.from.x.min(self.to.x) - reach,
                self.from.x.max(self.to.x) + reach,
            );
        }
        let scale = self.from.y.abs().max(self.to.y.abs()).max(1.0);
        let dy = self.to.y / scale - self.from.y / scale;
        let at = |edge: f64| {
            let t = ((edge / scale - self.from.y / scale) / dy).clamp(0.0, 1.0);
            self.from.x * (1.0 - t) + self.to.x * t
        };
        let a = at(y - reach);
        let b = at(y + reach);
        // Conservatively include interpolation roundoff for distant endpoints.
        let padding = reach + 8.0 * f64::EPSILON * self.from.x.abs().max(self.to.x.abs());
        (a.min(b) - padding, a.max(b) + padding)
    }
}

#[cfg(test)]
mod tests;
