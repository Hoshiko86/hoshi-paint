use crate::convert::saturating_u8;
use crate::mask::{MaskStore, TileView};
use crate::selection::{ClipQuality, Selection};
use crate::{Color, Document, Error, PixelStore, TILE_SIZE};

/// Blends the edit by selection coverage in premultiplied space.
pub(crate) fn clip_color(before: Color, edited: Color, coverage: u8) -> Color {
    match coverage {
        0 => return before,
        255 => return edited,
        _ => {}
    }
    let before_alpha = f32::from(before.a) * f32::from(255 - coverage);
    let edited_alpha = f32::from(edited.a) * f32::from(coverage);
    let alpha = before_alpha + edited_alpha;
    if alpha == 0. {
        return Color::TRANSPARENT;
    }
    let channel = |before: u8, edited: u8| {
        let value = (f32::from(before) * before_alpha + f32::from(edited) * edited_alpha) / alpha;
        saturating_u8(f64::from(value.round()))
    };
    Color::rgba(
        channel(before.r, edited.r),
        channel(before.g, edited.g),
        channel(before.b, edited.b),
        saturating_u8(f64::from((alpha / 255.).round())),
    )
}

fn covers_canvas(selection: &Selection) -> bool {
    let (width, height) = selection.canvas();
    if selection.bounds() != (0, 0, width, height) {
        return false;
    }
    let mut contours = selection.contours();
    let Some(contour) = contours.next() else {
        return false;
    };
    let (right, bottom) = (f64::from(width), f64::from(height));
    let corners = [(0., 0.), (right, 0.), (right, bottom), (0., bottom)];
    contours.next().is_none()
        && contour.len() == corners.len()
        && corners.iter().all(|corner| contour.contains(corner))
        && contour
            .iter()
            .zip(contour.iter().cycle().skip(1))
            .all(|(&(ax, ay), &(bx, by))| (ax == bx) ^ (ay == by))
}

impl Document {
    /// Builds coverage once for the lifetime of a live edit.
    pub(crate) fn build_preview_clip(&self) -> Result<Option<MaskStore>, Error> {
        self.selection()
            .filter(|selection| !covers_canvas(selection))
            .map(|selection| selection.mask(ClipQuality::Antialiased))
            .transpose()
    }

    /// Limits edited layer pixels using the live edit's selection coverage.
    pub(crate) fn clip_to_selection(
        &self,
        before: &PixelStore,
        after: PixelStore,
        mask: Option<&MaskStore>,
    ) -> Result<PixelStore, Error> {
        // No selection and full-canvas rectangles preserve sparse edits.
        let (Some(selection), Some(mask)) = (self.selection(), mask) else {
            return Ok(after);
        };
        let (left, top, right, bottom) = selection.bounds();
        let mut clipped = before.clone();
        for ty in top / TILE_SIZE..bottom.div_ceil(TILE_SIZE) {
            for tx in left / TILE_SIZE..right.div_ceil(TILE_SIZE) {
                let tile = mask.tile(tx, ty);
                if matches!(tile, TileView::Background(0)) {
                    continue;
                }
                let x0 = tx * TILE_SIZE;
                let y0 = ty * TILE_SIZE;
                for y in y0.max(top)..(y0 + TILE_SIZE).min(bottom) {
                    for x in x0.max(left)..(x0 + TILE_SIZE).min(right) {
                        match tile.get(x - x0, y - y0) {
                            0 => {}
                            255 => clipped.set(x, y, after.get(x, y))?,
                            coverage => {
                                let old = before.get(x, y);
                                let edited = after.get(x, y);
                                if old != edited {
                                    clipped.set(x, y, clip_color(old, edited, coverage))?;
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(clipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::rgba(255, 0, 0, 255);
    const BLUE: Color = Color::rgba(0, 0, 255, 255);

    #[test]
    fn endpoints_return_exact_colors() {
        let hidden_red = Color::rgba(255, 0, 0, 0);
        let hidden_blue = Color::rgba(0, 0, 255, 0);
        assert_eq!(clip_color(hidden_red, hidden_blue, 0), hidden_red);
        assert_eq!(clip_color(hidden_red, hidden_blue, 255), hidden_blue);
    }

    #[test]
    fn partial_coverage_interpolates_opaque_colors() {
        assert_eq!(clip_color(RED, BLUE, 128), Color::rgba(127, 0, 128, 255));
    }

    #[test]
    fn partial_erasure_preserves_hue() {
        assert_eq!(
            clip_color(RED, Color::TRANSPARENT, 128),
            Color::rgba(255, 0, 0, 127)
        );
    }

    #[test]
    fn transparent_inputs_give_canonical_transparency() {
        assert_eq!(
            clip_color(Color::rgba(255, 0, 0, 0), Color::rgba(0, 0, 255, 0), 128),
            Color::TRANSPARENT
        );
    }
}
