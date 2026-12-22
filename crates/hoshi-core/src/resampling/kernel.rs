use crate::convert::{index_f64, saturating_i64, saturating_u8, saturating_usize, size_u64};
use crate::{Error, MemoryReservation, Resampling};

#[derive(Clone, Copy)]
enum Kernel {
    Triangle,
    Catrom,
    Smooth,
    Lanczos,
    Area,
}
impl Kernel {
    fn select(method: Resampling, ratio: f64) -> Option<Self> {
        Some(match method {
            Resampling::Bicubic => Kernel::Catrom,
            Resampling::BicubicSmooth => Kernel::Smooth,
            Resampling::Bilinear | Resampling::BilinearLowQuality => Kernel::Triangle,
            Resampling::Lanczos => Kernel::Lanczos,
            Resampling::Fant if ratio > 1.0 => Kernel::Area,
            Resampling::Fant => Kernel::Triangle,
            // Paint.NET does not publish its exact adaptive selection rule.
            // Our policy selects a sharp antialiased filter independently per axis.
            Resampling::AdaptiveSharp if ratio > 1.0 => Kernel::Lanczos,
            Resampling::AdaptiveSharp => Kernel::Catrom,
            Resampling::Nearest => return None,
        })
    }
}

pub(super) struct Axis {
    offsets: Vec<usize>,
    taps: Vec<(usize, f64)>,
    _memory: MemoryReservation,
}
impl Axis {
    pub(super) fn new(
        source: usize,
        target: usize,
        method: Resampling,
    ) -> Result<Option<Self>, Error> {
        let ratio = index_f64(source) / index_f64(target);
        let Some(kernel) = Kernel::select(method, ratio) else {
            return Ok(None);
        };
        let scale = if method == Resampling::BilinearLowQuality {
            1.0
        } else {
            ratio.max(1.0)
        };
        let support = match kernel {
            Kernel::Triangle => 1.0,
            Kernel::Catrom | Kernel::Smooth => 2.0,
            Kernel::Lanczos => 3.0,
            Kernel::Area => 0.0,
        };
        // Tap storage grows with axis lengths, not with image area. Reserve an
        // upper bound before allocating so downsampling cannot surprise the budget.
        let tap_limit = if source == target {
            target
        } else if matches!(kernel, Kernel::Area) {
            source.checked_add(target).ok_or(Error::MemoryLimit)?
        } else {
            target
                .checked_mul(saturating_usize((2.0 * support * scale).ceil()) + 2)
                .ok_or(Error::MemoryLimit)?
        };
        let mut axis = Self::allocate(target, tap_limit)?;
        for position in 0..target {
            axis.offsets.push(axis.taps.len());
            if source == target {
                axis.taps.push((position, 1.0));
                continue;
            }
            if matches!(kernel, Kernel::Area) {
                let left = index_f64(position) * ratio;
                let right = index_f64(position + 1) * ratio;
                for index in
                    saturating_usize(left.floor())..saturating_usize(right.ceil()).min(source)
                {
                    let overlap = right.min(index_f64(index + 1)) - left.max(index_f64(index));
                    if overlap > 0.0 {
                        axis.taps.push((index, overlap / ratio));
                    }
                }
            } else {
                let center = (index_f64(position) + 0.5) * ratio - 0.5;
                let start = saturating_i64((center - support * scale).ceil()).max(0);
                let last = i64::try_from(source).map_err(|_| Error::MemoryLimit)? - 1;
                let end = saturating_i64((center + support * scale).floor()).min(last);
                let start = usize::try_from(start).map_err(|_| Error::MemoryLimit)?;
                let end = usize::try_from(end).map_err(|_| Error::MemoryLimit)?;
                for index in start..=end {
                    let distance = (index_f64(index) - center).abs() / scale;
                    let weight = match kernel {
                        Kernel::Triangle => (1.0 - distance).max(0.0),
                        Kernel::Catrom => cubic(distance, 0.0, 0.5),
                        Kernel::Smooth => cubic(distance, 1.0, 0.0),
                        Kernel::Lanczos if distance < 3.0 => sinc(distance) * sinc(distance / 3.0),
                        _ => 0.0,
                    };
                    if weight != 0.0 {
                        axis.taps.push((index, weight));
                    }
                }
            }
            let start = axis.offsets[position];
            let sum: f64 = axis.taps[start..].iter().map(|(_, weight)| *weight).sum();
            debug_assert!(sum.is_finite() && sum.abs() > 1e-12);
            for (_, weight) in &mut axis.taps[start..] {
                *weight /= sum;
            }
        }
        axis.offsets.push(axis.taps.len());
        Ok(Some(axis))
    }
    fn allocate(target: usize, tap_limit: usize) -> Result<Self, Error> {
        let bytes = (size_u64(target)? + 1) * size_u64(std::mem::size_of::<usize>())?
            + size_u64(tap_limit)? * size_u64(std::mem::size_of::<(usize, f64)>())?;
        let memory = MemoryReservation::new(bytes)?;
        let mut offsets = Vec::new();
        offsets
            .try_reserve_exact(target + 1)
            .map_err(|_| Error::MemoryLimit)?;
        let mut taps = Vec::new();
        taps.try_reserve_exact(tap_limit)
            .map_err(|_| Error::MemoryLimit)?;
        Ok(Self {
            offsets,
            taps,
            _memory: memory,
        })
    }

    pub(super) fn weights(&self, position: usize) -> &[(usize, f64)] {
        &self.taps[self.offsets[position]..self.offsets[position + 1]]
    }
}
/// Evaluates the cubic reconstruction kernel at the given distance.
pub(crate) fn cubic(x: f64, b: f64, c: f64) -> f64 {
    if x < 1.0 {
        ((12.0 - 9.0 * b - 6.0 * c) * x.powi(3) + (-18.0 + 12.0 * b + 6.0 * c) * x * x + 6.0
            - 2.0 * b)
            / 6.0
    } else if x < 2.0 {
        ((-b - 6.0 * c) * x.powi(3)
            + (6.0 * b + 30.0 * c) * x * x
            + (-12.0 * b - 48.0 * c) * x
            + 8.0 * b
            + 24.0 * c)
            / 6.0
    } else {
        0.0
    }
}
fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let x = std::f64::consts::PI * x;
        x.sin() / x
    }
}
pub(super) fn decode(value: u8, gamma: bool) -> f64 {
    let x = f64::from(value) / 255.0;
    if !gamma {
        x
    } else if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
pub(super) fn encode(value: f64, gamma: bool) -> u8 {
    let x = value.clamp(0.0, 1.0);
    let x = if !gamma {
        x
    } else if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    saturating_u8((x * 255.0).round())
}
