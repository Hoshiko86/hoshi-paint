//! Document color metadata and reusable display conversion.
use moxcms::{
    ColorProfile as Icc, DataColorSpace, Layout, ProfileClass, RenderingIntent,
    Transform8BitExecutor, TransformOptions,
};
use std::sync::Arc;

pub(crate) const MAX_ICC_BYTES: usize = 1024 * 1024;

/// Failure to parse or use an embedded ICC profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    /// Malformed or oversized profile data.
    #[error("invalid icc profile")]
    Invalid,
    /// Unsupported color space, device class or display transform.
    #[error("unsupported icc profile")]
    Unsupported,
}

/// An RGB input or display profile, identified by its exact ICC bytes.
#[derive(Debug)]
pub struct ColorProfile {
    bytes: Box<[u8]>,
    parsed: Icc,
}

impl PartialEq for ColorProfile {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}
impl Eq for ColorProfile {}

impl ColorProfile {
    /// Parses one complete ICC profile of at most 1 MiB.
    pub fn from_icc(bytes: &[u8]) -> Result<Self, ProfileError> {
        let size = bytes.first_chunk::<4>().ok_or(ProfileError::Invalid)?;
        if bytes.len() > MAX_ICC_BYTES || u32::from_be_bytes(*size) as usize != bytes.len() {
            return Err(ProfileError::Invalid);
        }
        let parsed = Icc::new_from_slice(bytes).map_err(|_| ProfileError::Invalid)?;
        if parsed.color_space != DataColorSpace::Rgb
            || !matches!(
                parsed.profile_class,
                ProfileClass::InputDevice | ProfileClass::DisplayDevice
            )
        {
            return Err(ProfileError::Unsupported);
        }
        Ok(Self {
            bytes: bytes.into(),
            parsed,
        })
    }

    /// Original bytes for lossless serialization.
    pub fn icc_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Requires a matrix profile with matching colorants and less than half
    /// an encoded sRGB level of error at every 8-bit input on each channel.
    pub fn is_srgb(&self) -> bool {
        let srgb = Icc::new_srgb();
        let p = &self.parsed;
        if p.lut_a_to_b_perceptual.is_some()
            || p.lut_a_to_b_colorimetric.is_some()
            || p.lut_a_to_b_saturation.is_some()
            || p.lut_b_to_a_perceptual.is_some()
            || p.lut_b_to_a_colorimetric.is_some()
            || p.lut_b_to_a_saturation.is_some()
        {
            return false;
        }
        if p.colorant_matrix()
            .v
            .iter()
            .flatten()
            .zip(srgb.colorant_matrix().v.iter().flatten())
            .any(|(a, b)| (a - b).abs() > 0.001)
        {
            return false;
        }
        let Some(curve) = srgb.red_trc else {
            return false;
        };
        let (Ok(reference), Ok(encode)) =
            (curve.make_linear_evaluator(), curve.make_gamma_evaluator())
        else {
            return false;
        };
        [&p.red_trc, &p.green_trc, &p.blue_trc]
            .into_iter()
            .all(|curve| {
                let Some(actual) = curve.as_ref().and_then(|t| t.make_linear_evaluator().ok())
                else {
                    return false;
                };
                (0..=255u8).all(|i| {
                    let x = f32::from(i) / 255.;
                    let expected = encode.evaluate_value(reference.evaluate_value(x));
                    let encoded = encode.evaluate_value(actual.evaluate_value(x));
                    (encoded - expected).abs() < 0.5 / 255.
                })
            })
    }

    /// Builds a reusable RGBA8 display transform, preferring perceptual intent.
    pub fn to_srgb_transform(&self) -> Result<DisplayTransform, ProfileError> {
        let srgb = Icc::new_srgb();
        let build = |rendering_intent| {
            self.parsed.create_transform_8bit(
                Layout::Rgba,
                &srgb,
                Layout::Rgba,
                TransformOptions {
                    rendering_intent,
                    ..Default::default()
                },
            )
        };
        build(RenderingIntent::Perceptual)
            .or_else(|_| build(RenderingIntent::RelativeColorimetric))
            .map(DisplayTransform)
            .map_err(|_| ProfileError::Unsupported)
    }
}

/// Shared, immutable transform from document RGB to sRGB.
pub struct DisplayTransform(Arc<Transform8BitExecutor>);

impl DisplayTransform {
    /// Converts complete RGBA pixels in place, preserving alpha and any trailing bytes.
    pub fn apply_rgba8(&self, rgba: &mut [u8]) {
        let (pixels, _) = rgba.as_chunks_mut::<4>();
        let mut output = [[0u8; 4]; 1024];
        for block in pixels.chunks_mut(output.len()) {
            let (dst, _) = output.split_at_mut(block.len());
            // Both buffers always contain the same number of complete RGBA pixels.
            if self
                .0
                .transform(block.as_flattened(), dst.as_flattened_mut())
                .is_ok()
            {
                for ([r, g, b, _], [red, green, blue, _]) in block.iter_mut().zip(dst) {
                    (*r, *g, *b) = (*red, *green, *blue);
                }
            }
        }
    }
}
