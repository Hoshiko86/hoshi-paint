use crate::{Error, FillPattern};

/// Finite pen pressure in the inclusive range 0–1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressure(pub(super) f32);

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
    pub(super) width: f64,
    pub(super) antialias: bool,
    pub(super) shape: TipShape,
    pub(super) hardness: Hardness,
    pub(super) spacing: Spacing,
    pub(super) fill: FillPattern,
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
