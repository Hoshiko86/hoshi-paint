use super::Floating;
use crate::clip::clip_color;
use crate::convert::{saturating_i64, saturating_u8};
use crate::geometry::{Affine, Point};
use crate::resampling::cubic;
use crate::{Color, Resampling};

impl Floating {
    fn sample_source(&self, x: i64, y: i64) -> (Color, u8) {
        let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
            return (Color::TRANSPARENT, 0);
        };
        let coverage = self.mask.get(x, y);
        if coverage == 0 {
            (Color::TRANSPARENT, 0)
        } else {
            (self.source.get(x, y), coverage)
        }
    }

    fn placed_pixel(&self, x: u32, y: u32, resampling: Resampling) -> Color {
        let coverage = if self.transform == Affine::IDENTITY {
            self.mask.get(x, y)
        } else {
            self.moved_mask.as_ref().map_or(0, |mask| mask.get(x, y))
        };
        if coverage == 0 {
            return Color::TRANSPARENT;
        }
        let source = self
            .inverse
            .apply(Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5));
        let color = if self.integer_translation || resampling == Resampling::Nearest {
            self.sample_source(
                saturating_i64(source.x.floor()),
                saturating_i64(source.y.floor()),
            )
            .0
        } else {
            let (sx, sy) = (source.x - 0.5, source.y - 0.5);
            let (ix, iy) = (sx.floor(), sy.floor());
            // The source footprint here is point reconstruction. A downscale
            // prefilter can be added separately.
            let weights = |f| match resampling {
                Resampling::Bilinear => [0., 1. - f, f, 0.],
                _ => [
                    cubic(1. + f, 0., 0.5),
                    cubic(f, 0., 0.5),
                    cubic(1. - f, 0., 0.5),
                    cubic(2. - f, 0., 0.5),
                ],
            };
            self.interpolate(
                saturating_i64(ix),
                saturating_i64(iy),
                weights(sx - ix),
                weights(sy - iy),
            )
        };
        clip_color(Color::TRANSPARENT, color, coverage)
    }

    fn interpolate(&self, x: i64, y: i64, wx: [f64; 4], wy: [f64; 4]) -> Color {
        let mut total = 0.;
        let mut alpha = 0.;
        let (mut red, mut green, mut blue) = (0., 0., 0.);
        for (ox, wx) in (-1_i64..=2).zip(wx).filter(|&(_, weight)| weight != 0.) {
            for (oy, wy) in (-1_i64..=2).zip(wy).filter(|&(_, weight)| weight != 0.) {
                let (color, coverage) =
                    self.sample_source(x.saturating_add(ox), y.saturating_add(oy));
                let weight = wx * wy * f64::from(coverage);
                total += weight;
                let contribution = weight * f64::from(color.a);
                alpha += contribution;
                red += contribution * f64::from(color.r);
                green += contribution * f64::from(color.g);
                blue += contribution * f64::from(color.b);
            }
        }
        if alpha <= 0. || total <= 0. {
            return Color::TRANSPARENT;
        }
        Color::rgba(
            saturating_u8((red / alpha).round()),
            saturating_u8((green / alpha).round()),
            saturating_u8((blue / alpha).round()),
            saturating_u8((alpha / total).round()),
        )
    }

    /// Samples the layer with the hole and transformed source applied.
    pub(crate) fn pixel(&self, original: Color, x: u32, y: u32, resampling: Resampling) -> Color {
        if !self.pasted && self.transform == Affine::IDENTITY {
            return original;
        }
        let base = if self.keep_original {
            original
        } else {
            clip_color(original, Color::TRANSPARENT, self.mask.get(x, y))
        };
        let placed = self.placed_pixel(x, y, resampling);
        if placed.a == 0 {
            base
        } else {
            placed.over(base, 255)
        }
    }
}
