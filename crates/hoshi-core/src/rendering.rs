//! Shared shape paints and pixel coverage. Geometry lives in local coordinates;
//! transforms, antialiasing and paint sampling are independent of primitive kind.
use crate::{Color, Error, MAX_DIMENSION};
mod paint;
mod raster;
pub use paint::{FillPattern, LineStyle};
pub(crate) use raster::RasterShape;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rectangle,
    /// A rectangle with equal circular arcs at the four corners.
    RoundedRectangle,
    Ellipse,
    /// Joins the four side midpoints.
    Diamond,
    /// Has a centered top edge half the width of the base.
    Trapezoid,
    /// Has a top edge shifted right by a quarter of the box width.
    Parallelogram,
    /// Has its apex at the top midpoint.
    Triangle,
    /// Has its right angle at the bottom left.
    RightTriangle,
    /// A five-sided polygon with a vertex at the top.
    Pentagon,
    /// A six-sided polygon with a flat top edge.
    Hexagon,
    /// A seven-sided polygon with a vertex at the top.
    Heptagon,
    /// An eight-sided polygon with a flat top edge.
    Octagon,
    /// A three-point star with a point at the top.
    ThreePointStar,
    /// A four-point star with a point at the top.
    FourPointStar,
    /// A five-point star with a point at the top.
    FivePointStar,
    /// A six-point star with a point at the top.
    SixPointStar,
    /// A right-pointing arrow.
    Arrow,
    /// A right-pointing arrow with a notched tail.
    NotchedArrow,
    /// A right-pointing pentagonal arrow.
    PentagonArrow,
    /// A right-pointing chevron arrow.
    ChevronArrow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeStyle {
    Fill(Color),
    Outline {
        color: Color,
        width: f64,
    },
    Both {
        fill: Color,
        outline: Color,
        width: f64,
    },
}

/// Integer local bounds; outline is drawn inside the bounds. Rotation is about
/// the bounds' center, clockwise in screen coordinates, at whole-degree steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub kind: ShapeKind,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Finite, nonnegative radius in canvas pixels, used only for rounded rectangles.
    pub corner_radius: f64,
    pub rotation_degrees: i32,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub style: ShapeStyle,
    pub rendering: RenderOptions,
}

impl ShapeKind {
    /// All presets in declaration order for the shape picker and keyboard cycling.
    pub const ALL: [Self; 20] = [
        Self::Rectangle,
        Self::RoundedRectangle,
        Self::Ellipse,
        Self::Diamond,
        Self::Trapezoid,
        Self::Parallelogram,
        Self::Triangle,
        Self::RightTriangle,
        Self::Pentagon,
        Self::Hexagon,
        Self::Heptagon,
        Self::Octagon,
        Self::ThreePointStar,
        Self::FourPointStar,
        Self::FivePointStar,
        Self::SixPointStar,
        Self::Arrow,
        Self::NotchedArrow,
        Self::PentagonArrow,
        Self::ChevronArrow,
    ];

    /// Whether covered corners imply coverage of the entire enclosed region.
    pub fn is_convex(self) -> bool {
        match self {
            Self::Rectangle
            | Self::RoundedRectangle
            | Self::Ellipse
            | Self::Diamond
            | Self::Trapezoid
            | Self::Parallelogram
            | Self::Triangle
            | Self::RightTriangle
            | Self::Pentagon
            | Self::Hexagon
            | Self::Heptagon
            | Self::Octagon
            | Self::PentagonArrow => true,
            Self::ThreePointStar
            | Self::FourPointStar
            | Self::FivePointStar
            | Self::SixPointStar
            | Self::Arrow
            | Self::NotchedArrow
            | Self::ChevronArrow => false,
        }
    }
}

impl Shape {
    pub fn new(
        kind: ShapeKind,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        style: ShapeStyle,
    ) -> Self {
        Self {
            kind,
            x,
            y,
            width,
            height,
            corner_radius: 0.0,
            rotation_degrees: 0,
            flip_horizontal: false,
            flip_vertical: false,
            style,
            rendering: RenderOptions::default(),
        }
    }

    pub(crate) fn validate(self) -> Result<(), Error> {
        if self.width == 0
            || self.height == 0
            || self.width > MAX_DIMENSION
            || self.height > MAX_DIMENSION
            || !self.corner_radius.is_finite()
            || self.corner_radius < 0.0
        {
            return Err(Error::InvalidShape);
        }
        let width = match self.style {
            ShapeStyle::Fill(_) => return Ok(()),
            ShapeStyle::Outline { width, .. } | ShapeStyle::Both { width, .. } => width,
        };
        if !width.is_finite() || !(0.01..=65_536.).contains(&width) {
            Err(Error::InvalidShape)
        } else {
            Ok(())
        }
    }

    fn inset_radius(self, inset: f64) -> f64 {
        let limit = f64::from(self.width.min(self.height)) / 2.0;
        (self.corner_radius.min(limit) - inset).max(0.0)
    }

    fn primitive_contains(self, x: f64, y: f64, inset: f64) -> bool {
        let width = f64::from(self.width) - 2.0 * inset;
        let height = f64::from(self.height) - 2.0 * inset;
        if width <= 0.0 || height <= 0.0 {
            return false;
        }
        let left = f64::from(self.x) + inset;
        let top = f64::from(self.y) + inset;
        if x < left || y < top || x >= left + width || y >= top + height {
            return false;
        }
        match self.kind {
            ShapeKind::Rectangle => true,
            ShapeKind::RoundedRectangle => {
                let radius = self.inset_radius(inset);
                // Distance to the nearest point of the rectangle joining the arc centers.
                let dx = (radius - (x - left).min(left + width - x)).max(0.0);
                let dy = (radius - (y - top).min(top + height - y)).max(0.0);
                dx * dx + dy * dy <= radius * radius
            }
            ShapeKind::Ellipse => {
                let dx = (x - left - width / 2.0) / (width / 2.0);
                let dy = (y - top - height / 2.0) / (height / 2.0);
                dx * dx + dy * dy <= 1.0
            }
            // Polygon samples use the prepared local edges instead.
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderOptions {
    pub antialias: bool,
    pub line_style: LineStyle,
    pub fill_pattern: FillPattern,
    /// The other workspace color, used in the background of a patterned fill.
    pub pattern_color: Color,
}
impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            antialias: true,
            line_style: LineStyle::Solid,
            fill_pattern: FillPattern::Solid,
            pattern_color: Color::rgba(255, 255, 255, 255),
        }
    }
}

impl RenderOptions {
    /// Resolve inactive/equivalent paints once before rasterization. UI defaults
    /// remain unchanged, but hidden settings must never alter pixel coverage.
    pub(crate) fn for_style(mut self, style: ShapeStyle) -> Self {
        match style {
            ShapeStyle::Fill(color) => {
                self.line_style = LineStyle::Solid;
                if color == self.pattern_color {
                    self.fill_pattern = FillPattern::Solid;
                }
            }
            ShapeStyle::Outline { .. } => self.fill_pattern = FillPattern::Solid,
            ShapeStyle::Both { fill, outline, .. } => {
                if fill == self.pattern_color {
                    self.fill_pattern = FillPattern::Solid;
                }
                if fill == outline && self.fill_pattern == FillPattern::Solid {
                    self.line_style = LineStyle::Solid;
                }
            }
        }
        self
    }
}

#[test]
fn shape_presets_include_every_kind_once_in_declaration_order() {
    assert_eq!(ShapeKind::ALL.len(), 20);
    for (index, kind) in ShapeKind::ALL.into_iter().enumerate() {
        let expected = match kind {
            ShapeKind::Rectangle => 0,
            ShapeKind::RoundedRectangle => 1,
            ShapeKind::Ellipse => 2,
            ShapeKind::Diamond => 3,
            ShapeKind::Trapezoid => 4,
            ShapeKind::Parallelogram => 5,
            ShapeKind::Triangle => 6,
            ShapeKind::RightTriangle => 7,
            ShapeKind::Pentagon => 8,
            ShapeKind::Hexagon => 9,
            ShapeKind::Heptagon => 10,
            ShapeKind::Octagon => 11,
            ShapeKind::ThreePointStar => 12,
            ShapeKind::FourPointStar => 13,
            ShapeKind::FivePointStar => 14,
            ShapeKind::SixPointStar => 15,
            ShapeKind::Arrow => 16,
            ShapeKind::NotchedArrow => 17,
            ShapeKind::PentagonArrow => 18,
            ShapeKind::ChevronArrow => 19,
        };
        assert_eq!(index, expected, "{kind:?}");
        assert_eq!(index, kind as usize, "{kind:?}");
    }
}
