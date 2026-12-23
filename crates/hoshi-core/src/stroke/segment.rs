use super::{BrushTip, Hardness};
use crate::convert::{saturating_u8, saturating_u32};
use crate::{Error, geometry::Point};

pub(super) fn edge_coverage(distance: f64, radius: f64, antialias: bool, hardness: Hardness) -> u8 {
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

pub(super) struct Taper {
    pub(super) first: f64,
    pub(super) last: f64,
    pub(super) length: f64,
}

pub(super) struct Segment {
    pub(super) from: Point,
    to: Point,
    unit: Point,
    offset: f64,
    pub(super) taper: Option<Taper>,
    tip: BrushTip,
}

impl Segment {
    pub(super) fn new(from: Point, to: Point, tip: BrushTip) -> Result<Self, Error> {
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

    pub(super) fn visit(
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
