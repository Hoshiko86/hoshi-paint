//! Parameter schemas and per-pixel adjustments.
mod adjust;
use crate::Color;

/// Stable, locale-independent identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectId(pub &'static str);

/// Menu group for an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// A color adjustment.
    Adjustment,
}

/// Parameter constraints. Schema authors must supply valid defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamKind {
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
    /// Integer setting.
    Int(i32),
    /// Floating-point setting.
    Float(f64),
    /// Switch state.
    Bool(bool),
    /// Zero-based option index.
    Choice(usize),
}

/// Values in schema order.
#[derive(Debug, PartialEq)]
pub struct Params(Vec<ParamValue>);

impl Params {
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

/// Failure to match an operation's schema.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EffectError {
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
            (ParamKind::Bool { .. }, ParamValue::Bool(_)) => true,
            (ParamKind::Choice { options, .. }, ParamValue::Choice(i)) => i < options.len(),
            _ => false,
        };
        if !valid {
            return Err(EffectError::InvalidParameter { param: spec.id });
        }
    }
    Ok(Params(values.to_vec()))
}

/// Builds the defaults declared by a trusted static schema.
pub fn defaults(schema: &'static [ParamSpec]) -> Params {
    Params(
        schema
            .iter()
            .map(|spec| match spec.kind {
                ParamKind::Int { default, .. } => ParamValue::Int(default),
                ParamKind::Float { default, .. } => ParamValue::Float(default),
                ParamKind::Bool { default, .. } => ParamValue::Bool(default),
                ParamKind::Choice { default, .. } => ParamValue::Choice(default),
            })
            .collect(),
    )
}

/// An independent transformation of one straight-alpha pixel.
pub trait PixelOp: Sync {
    /// Stable operation id.
    fn id(&self) -> EffectId;
    /// Menu group.
    fn category(&self) -> Category {
        Category::Adjustment
    }
    /// Parameter order and constraints.
    fn schema(&self) -> &'static [ParamSpec];
    /// Uses this operation's parameters, preserving alpha and canonicalizing transparent pixels.
    fn apply(&self, params: &Params, c: Color) -> Color;
}

/// Built-in adjustments in Paint.NET menu order.
pub fn adjustments() -> &'static [&'static dyn PixelOp] {
    &[
        &adjust::BlackAndWhite,
        &adjust::BrightnessContrast,
        &adjust::InvertColors,
    ]
}
