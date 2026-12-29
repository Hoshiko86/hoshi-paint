//! Validated shared toolbar values and independent workspace colors.
use super::color_picker::PickerSettings;
use crate::ControllerError;
use hoshi_core::{
    Color, CurveKind, Error, FillPattern, FloodMode, FloodSampling, GradientKind, GradientMode,
    GradientRepeat, Hardness, LineCap, LineStyle, Resampling, Spacing, TipShape, Tolerance,
    ToleranceAlpha,
};

/// Drawing style retained for the next shape as well as the active preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeMode {
    /// Fill the shape interior.
    Fill,
    /// Draw only the outline.
    Outline,
    /// Draw the interior and outline.
    Both,
}
/// Workspace color slot selected for color inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSlot {
    /// Primary color slot.
    Primary,
    /// Secondary color slot.
    Secondary,
}

/// Finite brush/outline diameter in document pixels, within 0.01..=65_536.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushWidth(f64);
impl BrushWidth {
    /// Default two-pixel diameter.
    pub const DEFAULT: Self = Self(2.0);
    /// Validate a diameter before it enters toolbar state.
    pub fn new(px: f64) -> Result<Self, Error> {
        if !px.is_finite() || !(0.01..=65_536.).contains(&px) {
            return Err(Error::InvalidShape);
        }
        Ok(Self(px))
    }
    /// Return the validated diameter in document pixels.
    pub fn get(self) -> f64 {
        self.0
    }
}
/// Shared brush options.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSettings {
    /// Validated brush and outline diameter.
    pub width: BrushWidth,
    /// Footprint shape, currently round.
    pub shape: TipShape,
    /// Edge hardness when antialiasing is enabled.
    pub hardness: Hardness,
    /// Distance between stamps as a percentage of the tip diameter.
    pub spacing: Spacing,
    /// Brush coverage pattern anchored at the document origin.
    pub fill: FillPattern,
    /// Whether the pointer path is smoothed.
    pub smoothing: bool,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
            width: BrushWidth::DEFAULT,
            shape: TipShape::Round,
            hardness: Hardness::DEFAULT,
            spacing: Spacing::DEFAULT,
            fill: FillPattern::Solid,
            smoothing: false,
        }
    }
}
/// Shared shape options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeSettings {
    /// Fill/outline combination.
    pub mode: ShapeMode,
    /// Outline dash style.
    pub line_style: LineStyle,
}
/// Interpolation and endpoint styles for four-nub strokes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineSettings {
    /// Interpolation between nubs.
    pub kind: CurveKind,
    /// Start endpoint treatment.
    pub start_cap: LineCap,
    /// End endpoint treatment.
    pub end_cap: LineCap,
}
/// Geometry, extension and compositing for two-color gradients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GradientSettings {
    /// Spatial mapping along the drag axis.
    pub kind: GradientKind,
    /// Behavior beyond the two endpoints.
    pub repeat: GradientRepeat,
    /// How the gradient affects the underlying pixels.
    pub mode: GradientMode,
}

impl Default for GradientSettings {
    fn default() -> Self {
        Self {
            kind: GradientKind::Linear,
            repeat: GradientRepeat::None,
            mode: GradientMode::Color,
        }
    }
}

/// Options for flood matching and bucket painting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloodSettings {
    /// Maximum color difference as a percentage.
    pub tolerance: Tolerance,
    /// Whether matches must be connected to the seed.
    pub mode: FloodMode,
    /// How transparency affects color comparisons.
    pub alpha: ToleranceAlpha,
    /// Source of the colors being compared.
    pub sampling: FloodSampling,
    /// Document-anchored paint pattern, ignored by Magic Wand.
    pub fill: FillPattern,
}

impl Default for FloodSettings {
    fn default() -> Self {
        Self {
            tolerance: Tolerance::DEFAULT,
            mode: FloodMode::Contiguous,
            alpha: ToleranceAlpha::Premultiplied,
            sampling: FloodSampling::Layer,
            fill: FillPattern::Solid,
        }
    }
}

/// Sizing rule for rectangle and ellipse selections.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SelectSize {
    /// Follow the drag, with Shift constraining it to a square.
    #[default]
    Normal,
    /// Preserve a positive width-to-height ratio.
    FixedRatio {
        /// Horizontal part of the ratio.
        width: f64,
        /// Vertical part of the ratio.
        height: f64,
    },
    /// Place a fixed footprint at the pointer.
    FixedSize {
        /// Width in document pixels.
        width: u32,
        /// Height in document pixels.
        height: u32,
    },
}

/// Validated sizing options for rectangle and ellipse selections.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectSettings {
    size: SelectSize,
}

impl SelectSettings {
    /// Require finite positive ratio parts or pixel counts within the core axis limit.
    pub fn new(size: SelectSize) -> Result<Self, ControllerError> {
        let valid = match size {
            SelectSize::Normal => true,
            SelectSize::FixedRatio { width, height } => [width, height]
                .into_iter()
                .all(|part| part.is_finite() && part > 0.),
            SelectSize::FixedSize { width, height } => [width, height]
                .into_iter()
                .all(|part| (1..=hoshi_core::MAX_DIMENSION).contains(&part)),
        };
        if !valid {
            return Err(ControllerError::InvalidInput);
        }
        Ok(Self { size })
    }

    /// Return the validated sizing rule.
    pub fn size(self) -> SelectSize {
        self.size
    }
}

/// Validated toolbar values shared by tools, independent of colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolSettings {
    /// Brush options.
    pub brush: BrushSettings,
    /// Shape fill pattern.
    pub fill: FillPattern,
    /// Smooth raster edges when enabled.
    pub antialias: bool,
    /// Shape options.
    pub shape: ShapeSettings,
    /// Line and curve options.
    pub line: LineSettings,
    /// Two-color gradient options.
    pub gradient: GradientSettings,
    /// Rectangle and ellipse selection options.
    pub select: SelectSettings,
    /// Flood tool options.
    pub flood: FloodSettings,
    /// Canvas Color Picker options.
    pub picker: PickerSettings,
    /// Kernel used to preview and finish lifted pixels.
    pub pixel_resampling: Resampling,
}
impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            brush: BrushSettings::default(),
            fill: FillPattern::Solid,
            antialias: true,
            shape: ShapeSettings {
                mode: ShapeMode::Fill,
                line_style: LineStyle::Solid,
            },
            line: LineSettings::default(),
            gradient: GradientSettings::default(),
            select: SelectSettings::default(),
            flood: FloodSettings::default(),
            picker: PickerSettings::default(),
            pixel_resampling: Resampling::Bicubic,
        }
    }
}
/// Independent workspace colors and selected editing slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorState {
    /// Primary drawing color.
    pub primary: Color,
    /// Secondary drawing color.
    pub secondary: Color,
    /// Slot edited by color inputs.
    pub slot: ColorSlot,
}
impl Default for ColorState {
    fn default() -> Self {
        Self {
            primary: Color::rgba(0, 0, 0, 255),
            secondary: Color::rgba(255, 255, 255, 255),
            slot: ColorSlot::Primary,
        }
    }
}
impl ColorState {
    /// Return the selected slot's color.
    pub fn selected(self) -> Color {
        match self.slot {
            ColorSlot::Primary => self.primary,
            ColorSlot::Secondary => self.secondary,
        }
    }
    /// Write only the selected slot.
    pub fn set_selected(&mut self, color: Color) {
        match self.slot {
            ColorSlot::Primary => self.primary = color,
            ColorSlot::Secondary => self.secondary = color,
        }
    }
    /// Exchange colors while preserving the selected slot.
    pub fn swapped(self) -> Self {
        Self {
            primary: self.secondary,
            secondary: self.primary,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn width_boundaries() {
        for value in [0.01, 65_536.] {
            assert_eq!(BrushWidth::new(value).unwrap().get(), value);
        }
        for value in [
            0.,
            0.009,
            65_536.01,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(BrushWidth::new(value), Err(Error::InvalidShape));
        }
    }
    #[test]
    fn selected_and_swapped_preserve_other_state() {
        for slot in [ColorSlot::Primary, ColorSlot::Secondary] {
            let mut colors = ColorState {
                slot,
                ..ColorState::default()
            };
            let previous = colors;
            let color = Color::rgba(1, 2, 3, 4);
            colors.set_selected(color);
            assert_eq!(colors.selected(), color);
            assert_eq!(colors.slot, slot);
            match slot {
                ColorSlot::Primary => assert_eq!(colors.secondary, previous.secondary),
                ColorSlot::Secondary => assert_eq!(colors.primary, previous.primary),
            }
            let swapped = colors.swapped();
            assert_eq!(swapped.slot, slot);
            assert_eq!(swapped.primary, colors.secondary);
            assert_eq!(swapped.secondary, colors.primary);
        }
    }
}
