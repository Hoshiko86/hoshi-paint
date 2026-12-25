use hoshi_core::{Error, effects::EffectError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerError {
    InvalidInput,
    InvalidLayerName,
    NoActiveShape,
    Core(Error),
    /// A flood operation failed.
    Flood(hoshi_core::FloodError),
}

impl std::fmt::Display for ControllerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Flood(e) => std::fmt::Display::fmt(e, f),
            Self::Core(e) => std::fmt::Display::fmt(e, f),
            _ => write!(f, "{self:?}"),
        }
    }
}
impl std::error::Error for ControllerError {}

impl From<hoshi_core::FloodError> for ControllerError {
    fn from(value: hoshi_core::FloodError) -> Self {
        Self::Flood(value)
    }
}

impl From<Error> for ControllerError {
    fn from(value: Error) -> Self {
        Self::Core(value)
    }
}

impl From<EffectError> for ControllerError {
    fn from(value: EffectError) -> Self {
        match value {
            EffectError::Core(error) => Self::Core(error),
            EffectError::MemoryLimit => Self::Core(Error::MemoryLimit),
            EffectError::InvalidParameter { .. } | EffectError::ParameterCount { .. } => {
                Self::InvalidInput
            }
        }
    }
}
