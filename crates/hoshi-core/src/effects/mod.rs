//! Parameter schemas, adjustments and effects.
mod adjust;
mod blur;
mod blur_box;
mod blur_paths;
mod blur_sketch;
mod blur_surface;
mod distort;
mod local_histogram;
mod noise;
mod photo;
mod render;
mod stylize;
mod tone;
use crate::{Color, HistoryLabel};
pub use render::{
    EffectRenderer, SerialRenderer, SourceView, TileBuf, effect_tile_positions, render_layer,
    render_tiles,
};

/// Stable, locale-independent identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectId(pub &'static str);

/// Menu group for an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// A color adjustment.
    Adjustment,
    /// A blur effect.
    Blur,
    /// A distortion effect.
    Distort,
    /// A noise effect.
    Noise,
    /// A photographic effect.
    Photo,
    /// A stylization effect.
    Stylize,
}

/// Two to 32 control points in strictly increasing input order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurvePoints {
    data: [(u8, u8); 32],
    len: usize,
}

impl CurvePoints {
    /// Straight line preserving every input.
    pub const IDENTITY: Self = {
        let mut data = [(0, 0); 32];
        data[1] = (255, 255);
        Self { data, len: 2 }
    };

    /// Rejects counts outside 2..=32 and duplicate or decreasing inputs.
    pub fn new(points: &[(u8, u8)]) -> Result<Self, EffectError> {
        let mut data = [(0, 0); 32];
        let len = points.len();
        if !(2..=data.len()).contains(&len) || points.array_windows().any(|[a, b]| a.0 >= b.0) {
            return Err(EffectError::InvalidParameter { param: "curve" });
        }
        data[..len].copy_from_slice(points);
        Ok(Self { data, len })
    }

    /// Samples the rendering spline at every input level without rounding the outputs.
    pub fn outputs(&self) -> [f64; 256] {
        let spline = adjust::Spline::new(self);
        std::array::from_fn(|i| spline.evaluate(crate::convert::index_f64(i)))
    }

    /// Returns the validated input/output pairs in order.
    pub fn points(&self) -> &[(u8, u8)] {
        &self.data[..self.len]
    }
}

/// Parameter constraints. Schema authors must supply valid defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
    /// Validated curve control points.
    Curve { default: CurvePoints },
    /// Integer with inclusive bounds.
    Int { min: i32, max: i32, default: i32 },
    /// Finite number with inclusive bounds and a suggested step.
    Float {
        min: f64,
        max: f64,
        default: f64,
        step: f64,
    },
    /// Two-state switch.
    Bool { default: bool },
    /// Zero-based index into stable option ids.
    Choice {
        options: &'static [&'static str],
        default: usize,
    },
}

/// One position in an ordered parameter schema.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSpec {
    /// Stable id within the operation.
    pub id: &'static str,
    /// Allowed values and default.
    pub kind: ParamKind,
}

/// A supplied value before schema validation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamValue {
    /// Validated curve control points.
    Curve(CurvePoints),
    /// Integer setting.
    Int(i32),
    /// Floating-point setting.
    Float(f64),
    /// Switch state.
    Bool(bool),
    /// Zero-based option index.
    Choice(usize),
}

/// A switch that keeps a group of parameters synchronized during editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamLink {
    /// Index of the Boolean parameter that enables the link.
    pub switch: usize,
    /// Indices of parameters of one kind, in priority order.
    pub members: &'static [usize],
}

impl ParamLink {
    /// Copies an edited member to its peers, using the first member when enabled.
    /// Disabled or incomplete groups and unrelated edits leave all values unchanged.
    pub fn propagate(&self, values: &mut [ParamValue], changed: usize) {
        if values.get(self.switch) != Some(&ParamValue::Bool(true))
            || self.members.iter().any(|&i| i >= values.len())
        {
            return;
        }
        let source = if changed == self.switch {
            self.members.first().copied()
        } else {
            self.members.contains(&changed).then_some(changed)
        };
        let Some(&value) = source.and_then(|i| values.get(i)) else {
            return;
        };
        for &index in self.members {
            if let Some(member) = values.get_mut(index) {
                *member = value;
            }
        }
    }
}

/// Values in schema order.
#[derive(Clone, Debug, PartialEq)]
pub struct Params(Vec<ParamValue>, Vec<(usize, adjust::Spline)>);

impl Params {
    fn new(values: Vec<ParamValue>) -> Self {
        // Solve once per parameter set. Missing splines are identity mappings.
        let mut splines = Vec::new();
        for (index, value) in values.iter().enumerate() {
            if let ParamValue::Curve(points) = value
                && *points != CurvePoints::IDENTITY
            {
                splines.push((index, adjust::Spline::new(points)));
            }
        }
        Self(values, splines)
    }

    /// Returns the curve, or None for a missing or mismatched entry.
    pub fn curve(&self, index: usize) -> Option<CurvePoints> {
        match self.0.get(index) {
            Some(ParamValue::Curve(points)) => Some(*points),
            _ => None,
        }
    }

    /// Returns the int value, or None for a missing or mismatched entry.
    pub fn int(&self, index: usize) -> Option<i32> {
        match self.0.get(index) {
            Some(ParamValue::Int(value)) => Some(*value),
            _ => None,
        }
    }

    /// Returns the float value, or None for a missing or mismatched entry.
    pub fn float(&self, index: usize) -> Option<f64> {
        match self.0.get(index) {
            Some(ParamValue::Float(value)) => Some(*value),
            _ => None,
        }
    }

    /// Returns the bool value, or None for a missing or mismatched entry.
    pub fn bool(&self, index: usize) -> Option<bool> {
        match self.0.get(index) {
            Some(ParamValue::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    /// Returns the choice value, or None for a missing or mismatched entry.
    pub fn choice(&self, index: usize) -> Option<usize> {
        match self.0.get(index) {
            Some(ParamValue::Choice(value)) => Some(*value),
            _ => None,
        }
    }
}

/// Parameter validation or rendering failure.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EffectError {
    /// Scratch storage could not be reserved.
    #[error("memory limit")]
    MemoryLimit,
    /// Failure while writing the output layer.
    #[error(transparent)]
    Core(#[from] crate::Error),
    /// First mismatched or out-of-range parameter.
    #[error("invalid parameter {param}")]
    InvalidParameter { param: &'static str },
    /// Supplied and required lengths differ.
    #[error("expected {expected} parameters, found {found}")]
    ParameterCount { expected: usize, found: usize },
}

/// Checks count, types and ranges before taking an owned copy.
pub fn validate(
    schema: &'static [ParamSpec],
    values: &[ParamValue],
) -> Result<Params, EffectError> {
    check_values(schema, values)?;
    Ok(Params::new(values.to_vec()))
}

fn check_values(schema: &[ParamSpec], values: &[ParamValue]) -> Result<(), EffectError> {
    if schema.len() != values.len() {
        return Err(EffectError::ParameterCount {
            expected: schema.len(),
            found: values.len(),
        });
    }
    for (spec, value) in schema.iter().zip(values) {
        let valid = match (spec.kind, *value) {
            (ParamKind::Int { min, max, .. }, ParamValue::Int(v)) => (min..=max).contains(&v),
            (ParamKind::Float { min, max, .. }, ParamValue::Float(v)) => {
                v.is_finite() && (min..=max).contains(&v)
            }
            (ParamKind::Curve { .. }, ParamValue::Curve(_)) => true,
            (ParamKind::Bool { .. }, ParamValue::Bool(_)) => true,
            (ParamKind::Choice { options, .. }, ParamValue::Choice(i)) => i < options.len(),
            _ => false,
        };
        if !valid {
            return Err(EffectError::InvalidParameter { param: spec.id });
        }
    }
    Ok(())
}

/// Builds the defaults declared by a trusted static schema.
pub fn defaults(schema: &'static [ParamSpec]) -> Params {
    Params::new(
        schema
            .iter()
            .map(|spec| match spec.kind {
                ParamKind::Curve { default } => ParamValue::Curve(default),
                ParamKind::Int { default, .. } => ParamValue::Int(default),
                ParamKind::Float { default, .. } => ParamValue::Float(default),
                ParamKind::Bool { default, .. } => ParamValue::Bool(default),
                ParamKind::Choice { default, .. } => ParamValue::Choice(default),
            })
            .collect(),
    )
}

/// Lookup tables for the red, green and blue channels, in that order.
pub struct ChannelTables(pub [[u8; 256]; 3]);

impl ChannelTables {
    fn apply(&self, c: Color) -> Color {
        if c.a == 0 {
            return c;
        }
        let [r, g, b] = &self.0;
        Color::rgba(
            r[usize::from(c.r)],
            g[usize::from(c.g)],
            b[usize::from(c.b)],
            c.a,
        )
    }
}

/// An independent transformation of one straight-alpha pixel.
pub trait PixelOp: Sync {
    /// Stable operation id.
    fn id(&self) -> EffectId;
    /// Label for a committed application of this operation.
    fn history_label(&self) -> HistoryLabel;
    /// Menu group.
    fn category(&self) -> Category {
        Category::Adjustment
    }
    /// Parameter order and constraints.
    fn schema(&self) -> &'static [ParamSpec];
    /// Optional synchronization rule for parameter edits.
    fn param_link(&self) -> Option<ParamLink> {
        None
    }
    /// When Some, the op maps each channel through its table and keeps alpha;
    /// pixels with alpha 0 stay unchanged.
    fn channel_tables(&self, _params: &Params) -> Option<ChannelTables> {
        None
    }
    /// Transforms the stored RGBA channels using this operation's parameters.
    fn apply(&self, params: &Params, c: Color) -> Color;
}

/// The immediate adjustment, also used to repeat the saved stretch.
pub fn auto_level_effect() -> &'static dyn Effect {
    &adjust::AutoLevel
}

/// Paint.NET's formula is unpublished. For comparison with 5.2 in January,
/// Hoshi stretches straight RGB channels independently between their 0.5%
/// tails to remove color casts, with no gamma step. Every nontransparent
/// pixel in the whole layer contributes equally. A selection clips the
/// result only. A selection-only histogram is a follow-up.
pub fn auto_level_params(layer: &crate::PixelStore) -> Params {
    let mut bins = [[0_u64; 256]; 3];
    let n = count_visible(layer, |c, weight| {
        for (histogram, value) in bins.iter_mut().zip([c.r, c.g, c.b]) {
            histogram[usize::from(value)] += weight;
        }
    });

    let values = bins.each_ref().map(|histogram| {
        let levels = (0..256).zip(histogram.iter().copied());
        let low = tail_endpoint(levels.clone(), n).unwrap_or(0);
        let high = tail_endpoint(levels.rev(), n).unwrap_or(255);
        let bounds = if low < high { [low, high] } else { [0, 255] };
        bounds.map(ParamValue::Int)
    });
    let schema = auto_level_effect().schema();
    validate(schema, values.as_flattened()).unwrap_or_else(|_| defaults(schema))
}

/// Visible pixel counts by straight RGB channel and intensity.
#[derive(Debug, PartialEq, Eq)]
pub struct RgbHistogram {
    /// Red, green and blue bins indexed by the channel's byte value.
    pub bins: [[u64; 256]; 3],
}

impl RgbHistogram {
    /// Largest count across all three channels, or zero for an empty layer.
    pub fn max(&self) -> u64 {
        self.bins.as_flattened().iter().copied().max().unwrap_or(0)
    }

    fn add(&mut self, color: Color, counts: [u64; 3]) {
        for ((channel, value), count) in self
            .bins
            .iter_mut()
            .zip([color.r, color.g, color.b])
            .zip(counts)
        {
            let bin = &mut channel[usize::from(value)];
            *bin = bin.saturating_add(count);
        }
    }
}

/// Counts nontransparent pixels, including the implicit sparse background.
pub fn rgb_histogram(layer: &crate::PixelStore) -> RgbHistogram {
    let mut histogram = RgbHistogram {
        bins: [[0; 256]; 3],
    };
    count_visible(layer, |color, weight| histogram.add(color, [weight; 3]));
    histogram
}

/// Maps visible counts through Levels without scanning the source again.
pub fn levels_output_histogram(input: &RgbHistogram, params: &Params) -> RgbHistogram {
    let mut output = RgbHistogram {
        bins: [[0; 256]; 3],
    };
    // Levels treats channels independently, so one gray sample maps all three.
    for v in 0..=u8::MAX {
        let mapped = adjust::Levels.apply(params, Color::rgba(v, v, v, 255));
        output.add(
            mapped,
            input.bins.each_ref().map(|bins| bins[usize::from(v)]),
        );
    }
    output
}

/// Paint.NET's rule is unpublished. Pending comparison with Paint.NET 5.2,
/// Hoshi pools visible RGB samples and uses their 0.5% tails for one shared
/// Levels range. Unlike Auto-Level, this preserves the channel balance.
pub fn levels_auto_params(layer: &crate::PixelStore) -> Params {
    // Three samples per pixel can exceed u64 for a sparse store with u32 dimensions.
    let mut bins = [0_u128; 256];
    let pixels = count_visible(layer, |c, weight| {
        for value in [c.r, c.g, c.b] {
            bins[usize::from(value)] += u128::from(weight);
        }
    });
    let schema = PixelOp::schema(&adjust::Levels);
    let samples = u128::from(pixels) * 3;
    let levels = (0..256).zip(bins.iter().copied());
    let low = tail_endpoint(levels.clone(), samples);
    let high = tail_endpoint(levels.rev(), samples);
    let (Some(low), Some(high)) = (low, high) else {
        return defaults(schema);
    };
    if low >= high {
        return defaults(schema);
    }
    let values = [
        ParamValue::Int(low),
        ParamValue::Int(high),
        ParamValue::Int(0),
        ParamValue::Int(255),
        ParamValue::Float(1.0),
        ParamValue::Bool(true),
        ParamValue::Bool(true),
        ParamValue::Bool(true),
    ];
    validate(schema, &values).unwrap_or_else(|_| defaults(schema))
}

fn count_visible(layer: &crate::PixelStore, mut visit: impl FnMut(Color, u64)) -> u64 {
    let mut n = 0;
    let mut count = |c: Color, weight: u64| {
        if c.a != 0 {
            n += weight;
            visit(c, weight);
        }
    };
    let mut remaining = u64::from(layer.width()) * u64::from(layer.height());
    for (_, _, tile) in layer.shared_tiles() {
        remaining -= u64::from(tile.width()) * u64::from(tile.height());
        for &color in tile.colors() {
            count(color, 1);
        }
    }
    count(layer.background(), remaining);
    n
}

fn tail_endpoint<T: Into<u128>>(levels: impl Iterator<Item = (i32, T)>, n: T) -> Option<i32> {
    let threshold = n.into() / 200;
    let mut cumulative = 0_u128;
    for (value, frequency) in levels {
        cumulative += frequency.into();
        // Strictly exceed 0.5% without multiplying large counts.
        if cumulative > threshold {
            return Some(value);
        }
    }
    None
}

/// Built-in adjustments in Paint.NET menu order.
pub fn adjustments() -> &'static [&'static dyn PixelOp] {
    &[
        &adjust::AutoLevel,
        &adjust::BlackAndWhite,
        &adjust::BrightnessContrast,
        &adjust::HueSaturation,
        &adjust::InvertAlpha,
        &adjust::InvertColors,
        &adjust::Levels,
        &adjust::Posterize,
        &adjust::Sepia,
        &adjust::Curves,
        &adjust::Exposure,
        &adjust::TemperatureTint,
    ]
}

/// Spatial effects, including adjustments that require neighboring pixels.
pub fn effects() -> &'static [&'static dyn Effect] {
    &[
        &blur_box::BokehBlur,
        &blur_paths::Fragment,
        &blur::GaussianBlur,
        &blur::Median,
        &blur::MotionBlur,
        &blur_paths::RadialBlur,
        &blur_sketch::SketchBlur,
        &blur_box::SquareBlur,
        &blur_surface::SurfaceBlur,
        &blur_paths::ZoomBlur,
        &distort::Pixelate,
        &noise::AddNoise,
        &noise::ReduceNoise,
        &photo::Sharpen,
        &stylize::Emboss,
        &stylize::Outline,
        &stylize::Relief,
        &tone::HighlightsShadows,
    ]
}

/// A deterministic tile transformation over an immutable layer.
pub trait Effect: Sync {
    /// Stable operation id.
    fn id(&self) -> EffectId;
    /// Label for a committed application of this operation.
    fn history_label(&self) -> HistoryLabel;
    /// Menu group.
    fn category(&self) -> Category;
    /// Parameter order and constraints.
    fn schema(&self) -> &'static [ParamSpec];
    /// Optional synchronization rule for parameter edits.
    fn param_link(&self) -> Option<ParamLink> {
        None
    }
    /// Source margin in pixels. Zero promises a position-independent pixel mapping.
    fn halo(&self, params: &Params) -> u32;
    /// Writes every output pixel using parameters validated against this schema.
    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError>;
}

// Registry references need a sized receiver for coercion to &dyn Effect.
impl PixelOp for &dyn PixelOp {
    fn history_label(&self) -> HistoryLabel {
        (**self).history_label()
    }
    fn id(&self) -> EffectId {
        (**self).id()
    }
    fn category(&self) -> Category {
        (**self).category()
    }
    fn schema(&self) -> &'static [ParamSpec] {
        (**self).schema()
    }
    fn param_link(&self) -> Option<ParamLink> {
        (**self).param_link()
    }
    fn channel_tables(&self, params: &Params) -> Option<ChannelTables> {
        (**self).channel_tables(params)
    }
    fn apply(&self, params: &Params, c: Color) -> Color {
        (**self).apply(params, c)
    }
}

impl<T: PixelOp> Effect for T {
    fn history_label(&self) -> HistoryLabel {
        PixelOp::history_label(self)
    }
    fn id(&self) -> EffectId {
        PixelOp::id(self)
    }
    fn category(&self) -> Category {
        PixelOp::category(self)
    }
    fn schema(&self) -> &'static [ParamSpec] {
        PixelOp::schema(self)
    }
    fn param_link(&self) -> Option<ParamLink> {
        PixelOp::param_link(self)
    }
    fn halo(&self, _: &Params) -> u32 {
        0
    }
    fn render(
        &self,
        params: &Params,
        src: &SourceView<'_>,
        out: &mut TileBuf,
    ) -> Result<(), EffectError> {
        if let Some(tables) = self.channel_tables(params) {
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = tables.apply(src.get(x.into(), y.into()));
            }
        } else {
            for (x, y, pixel) in out.pixels_mut() {
                *pixel = self.apply(params, src.get(x.into(), y.into()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharpen_has_a_unique_registry_entry_with_one_amount_parameter() {
        let mut matches = effects()
            .iter()
            .filter(|op| op.id() == EffectId("photo.sharpen"));
        let sharpen = matches.next().unwrap();
        assert!(matches.next().is_none());
        assert_eq!(
            sharpen.schema(),
            &[ParamSpec {
                id: "amount",
                kind: ParamKind::Int {
                    min: 1,
                    max: 20,
                    default: 2,
                },
            }]
        );
    }
}
