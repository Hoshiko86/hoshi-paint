//! Named conversions document intent when reproducing numeric `as` semantics.

use crate::Error;

/// Truncates toward zero, saturating to the u8 range and mapping NaN to zero.
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "float cast intentionally truncates and saturates unsigned channels"
    )
)]
pub fn saturating_u8(value: f64) -> u8 {
    value as u8
}

/// Clamps an integer channel to the inclusive RGBA8 range.
#[inline]
pub fn channel_u8(value: impl Into<i128>) -> u8 {
    u8::try_from(value.into().max(0)).unwrap_or(u8::MAX)
}

/// Clips a signed sample coordinate to the inclusive range from zero to max.
#[inline]
pub fn clamped_coordinate(value: i64, max: u32) -> u32 {
    u32::try_from(value.max(0)).unwrap_or(u32::MAX).min(max)
}

/// Truncates toward zero, saturating to the u32 range and mapping NaN to zero.
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "float cast intentionally truncates and saturates unsigned coordinates"
    )
)]
pub fn saturating_u32(value: f64) -> u32 {
    value as u32
}

/// Truncates toward zero, saturating to the usize range and mapping NaN to zero.
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "float cast intentionally truncates and saturates unsigned indices"
    )
)]
pub fn saturating_usize(value: f64) -> usize {
    value as usize
}

/// Truncates toward zero, saturating to the i64 range and mapping NaN to zero.
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "float cast intentionally truncates and saturates signed bounds"
    )
)]
pub fn saturating_i64(value: f64) -> i64 {
    value as i64
}

/// Truncates toward zero, saturating to the i32 range and mapping NaN to zero.
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "float cast intentionally truncates and saturates signed shape values"
    )
)]
pub fn saturating_i32(value: f64) -> i32 {
    value as i32
}

/// Truncates toward zero, saturating to the i128 range and mapping NaN to zero.
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "float cast intentionally truncates and saturates signed bounds"
    )
)]
pub fn saturating_i128(value: f64) -> i128 {
    value as i128
}

/// Converts an axis length or index exactly up to MAX_DIMENSION (262,144).
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_precision_loss,
        reason = "all image dimensions and axis indices fit in the f64 significand"
    )
)]
pub fn index_f64(value: usize) -> f64 {
    value as f64
}

/// Converts a signed coordinate exactly through magnitude 2^53, rounding beyond it.
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_precision_loss,
        reason = "large signed coordinates intentionally round to the nearest representable f64"
    )
)]
pub fn signed_f64(value: i64) -> f64 {
    value as f64
}

/// Converts a u32 axis length or coordinate exactly, including MAX_DIMENSION (262,144).
#[inline]
pub fn dimension_f64(value: u32) -> f64 {
    f64::from(value)
}

/// Converts a pixel index to a coordinate, saturating at u32::MAX.
#[inline]
pub fn coordinate_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Converts an image coordinate or dimension exactly, failing if it cannot be indexed.
#[inline]
pub fn pixel_index(value: u32) -> Result<usize, Error> {
    usize::try_from(value).map_err(|_| Error::MemoryLimit)
}

/// Converts an allocation count or size exactly for memory accounting.
#[inline]
pub fn size_u64(value: usize) -> Result<u64, Error> {
    u64::try_from(value).map_err(|_| Error::MemoryLimit)
}

/// Narrows with `as` semantics (round to nearest, saturate to ±inf, NaN stays NaN).
#[inline]
#[cfg_attr(
    not(test),
    expect(
        clippy::cast_possible_truncation,
        reason = "unit values intentionally round to the nearest representable f32"
    )
)]
pub fn unit_f32(value: f64) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_DIMENSION;

    #[test]
    fn channel_truncates_and_saturates() {
        assert_eq!(saturating_u8(f64::NAN), 0);
        assert_eq!(saturating_u8(-1.), 0);
        assert_eq!(saturating_u8(254.9), 254);
        assert_eq!(saturating_u8(255.), 255);
        assert_eq!(saturating_u8(256.), 255);
    }

    #[test]
    fn integer_channels_saturate_at_both_limits() {
        assert_eq!(channel_u8(i32::MIN), 0);
        assert_eq!(channel_u8(0_i32), 0);
        assert_eq!(channel_u8(254_u32), 254);
        assert_eq!(channel_u8(255_u64), 255);
        assert_eq!(channel_u8(256_u32), 255);
        assert_eq!(channel_u8(u64::MAX), 255);
    }

    #[test]
    fn signed_samples_clip_to_both_edges() {
        assert_eq!(clamped_coordinate(i64::MIN, 12), 0);
        assert_eq!(clamped_coordinate(7, 12), 7);
        assert_eq!(clamped_coordinate(13, 12), 12);
        assert_eq!(clamped_coordinate(i64::MAX, u32::MAX), u32::MAX);
        assert_eq!(clamped_coordinate(1, 0), 0);
    }

    #[test]
    fn coordinate_truncates_and_saturates() {
        let max = f64::from(u32::MAX);
        assert_eq!(saturating_u32(f64::NAN), 0);
        assert_eq!(saturating_u32(-1.), 0);
        assert_eq!(saturating_u32(1.9), 1);
        assert_eq!(saturating_u32(max), u32::MAX);
        assert_eq!(saturating_u32(max + 1.), u32::MAX);
    }

    #[test]
    fn index_truncates_and_saturates() {
        let limit = 2_f64.powi(usize::BITS as i32);
        assert_eq!(saturating_usize(f64::NAN), 0);
        assert_eq!(saturating_usize(-1.), 0);
        assert_eq!(saturating_usize(0.), 0);
        assert_eq!(saturating_usize(1.9), 1);
        assert_eq!(saturating_usize(limit), usize::MAX);
        assert_eq!(saturating_usize(f64::INFINITY), usize::MAX);
    }

    #[test]
    fn signed_bound_truncates_and_saturates() {
        let limit = 2_f64.powi(63);
        assert_eq!(saturating_i64(f64::NAN), 0);
        assert_eq!(saturating_i64(-1.9), -1);
        assert_eq!(saturating_i64(-limit), i64::MIN);
        assert_eq!(saturating_i64(f64::NEG_INFINITY), i64::MIN);
        assert_eq!(saturating_i64(limit), i64::MAX);
    }

    #[test]
    fn wide_bound_truncates_and_saturates() {
        assert_eq!(saturating_i128(f64::NAN), 0);
        assert_eq!(saturating_i128(-1.9), -1);
        assert_eq!(saturating_i128(1.9), 1);
        assert_eq!(saturating_i128(f64::NEG_INFINITY), i128::MIN);
        assert_eq!(saturating_i128(f64::INFINITY), i128::MAX);
    }

    #[test]
    fn signed_coordinates_round_at_the_precision_limit() {
        assert_eq!(signed_f64(i64::MIN), -2_f64.powi(63));
        assert_eq!(signed_f64((1_i64 << 53) + 1), 2_f64.powi(53));
        assert_eq!(signed_f64(-7), -7.);
    }

    #[test]
    fn axis_conversions_are_exact_through_max_dimension() {
        for dimension in [0, 1, MAX_DIMENSION - 1, MAX_DIMENSION] {
            let index = pixel_index(dimension).unwrap();
            assert_eq!(dimension_f64(dimension), f64::from(dimension));
            assert_eq!(index_f64(index), dimension_f64(dimension));
            assert_eq!(coordinate_u32(index), dimension);
        }
    }

    #[test]
    fn integer_limits_preserve_sizes_and_saturate_coordinates() {
        assert_eq!(coordinate_u32(pixel_index(u32::MAX).unwrap()), u32::MAX);
        assert_eq!(coordinate_u32(usize::MAX), u32::MAX);
        assert_eq!(size_u64(0).unwrap(), 0);
        assert_eq!(size_u64(usize::MAX).unwrap(), usize::MAX as u64);
    }
}
