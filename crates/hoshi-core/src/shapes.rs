use std::sync::Arc;

use crate::active_edit::{ActiveEdit, ActiveShape};
use crate::convert::saturating_u32;
use crate::mask::MaskStore;
use crate::rendering::RasterShape;
use crate::{
    Document, Error, FillPattern, HistoryLabel, LineStyle, MemoryReservation, PixelStore, Shape,
    ShapeKind, ShapeStyle, TILE_SIZE,
};

impl Document {
    pub fn begin_shape(&mut self, shape: Shape) -> Result<(), Error> {
        shape.validate()?;
        self.reject_active_stroke()?;
        let preview_clip = self.prepare_preview()?;
        self.active = Some(ActiveEdit::Shape(ActiveShape {
            shape,
            preview_clip,
        }));
        Ok(())
    }

    pub fn adjust_shape(&mut self, shape: Shape) -> Result<(), Error> {
        shape.validate()?;
        let active = self.active_shape_mut().ok_or(Error::NoActiveShape)?;
        active.shape = shape;
        Ok(())
    }

    pub fn cancel_shape(&mut self) {
        if self.active_shape_preview().is_some() {
            self.active = None;
        }
    }

    // Replacing an active shape or line can reuse its mask because the selection
    // stays fixed throughout a live edit.
    pub(crate) fn prepare_preview(&mut self) -> Result<Option<MaskStore>, Error> {
        if self.active_line_preview().is_some() {
            self.commit_line_pixels()?;
            let clip = self
                .active_line_mut()
                .and_then(|active| active.preview_clip.take());
            self.cancel_line();
            return Ok(clip);
        }
        if self.active_shape_preview().is_none() {
            let clip = self.build_preview_clip()?;
            self.finish_pixels()?;
            return Ok(clip);
        }
        self.commit_shape_pixels()?;
        let preview_clip = self
            .active_shape_mut()
            .and_then(|active| active.preview_clip.take());
        self.cancel_shape();
        Ok(preview_clip)
    }

    /// Returns whether layer pixels changed. A no-op never adds history.
    pub fn commit_shape(&mut self) -> Result<bool, Error> {
        let changed = self.commit_shape_pixels()?;
        self.cancel_shape();
        Ok(changed)
    }

    fn commit_shape_pixels(&mut self) -> Result<bool, Error> {
        let Some(active) = self.active_shape_preview() else {
            return Ok(false);
        };
        let mut shape = active.shape;
        shape.rendering = shape.rendering.for_style(shape.style);
        let before = self.state.clone();
        let label = match shape.kind {
            ShapeKind::Rectangle => HistoryLabel::Rectangle,
            ShapeKind::RoundedRectangle => HistoryLabel::RoundedRectangle,
            ShapeKind::Ellipse => HistoryLabel::Ellipse,
        };
        let raster = RasterShape::new(shape);
        let source = &self.state.layers[self.state.selected].pixels;
        let background = source.background();
        let has_fill = !matches!(shape.style, ShapeStyle::Outline { .. });
        let patterned_fill = has_fill && shape.rendering.fill_pattern != FillPattern::Solid;
        let solid = match shape.style {
            ShapeStyle::Fill(c) if !patterned_fill => Some(c),
            ShapeStyle::Both { fill, outline, .. } if !patterned_fill && fill == outline => {
                Some(fill)
            }
            ShapeStyle::Outline { color, width }
                if shape.rendering.line_style == LineStyle::Solid
                    && width * 2. >= f64::from(shape.width.min(shape.height)) =>
            {
                Some(color)
            }
            _ => None,
        };
        let corners = [
            (0, 0),
            (self.width() - 1, 0),
            (0, self.height() - 1),
            (self.width() - 1, self.height() - 1),
        ];
        if let Some(color) = solid
            && (color.a == 255 || source.is_uniform())
            && corners
                .into_iter()
                .all(|(x, y)| raster.color_at(x, y) == Some(color))
        {
            let result = color.over(background, 255);
            let pixels = PixelStore::new(self.width(), self.height(), result);
            let pixels = self.clip_to_selection(source, pixels, active.preview_clip.as_ref())?;
            let changed = **source != pixels;
            if changed {
                self.state.layers[self.state.selected].pixels = Arc::new(pixels);
            }
            self.checkpoint(before, label)?;
            return Ok(changed);
        }
        let unchanged_background = (!patterned_fill
            || shape.rendering.pattern_color.over(background, 255) == background)
            && match shape.style {
                ShapeStyle::Fill(c) | ShapeStyle::Outline { color: c, .. } => {
                    c.over(background, 255) == background
                }
                ShapeStyle::Both { fill, outline, .. } => {
                    fill.over(background, 255) == background
                        && outline.over(background, 255) == background
                }
            };
        let mut pixels = (*self.state.layers[self.state.selected].pixels).clone();
        let angle = f64::from(shape.rotation_degrees).to_radians();
        let halfw = f64::from(shape.width) / 2.;
        let halfh = f64::from(shape.height) / 2.;
        let rx = halfw * angle.cos().abs() + halfh * angle.sin().abs();
        let ry = halfw * angle.sin().abs() + halfh * angle.cos().abs();
        let cx = f64::from(shape.x) + halfw;
        let cy = f64::from(shape.y) + halfh;
        let left = saturating_u32((cx - rx - 1.).max(0.).min(f64::from(self.width())));
        let right = saturating_u32((cx + rx + 1.).ceil().max(0.).min(f64::from(self.width())));
        let top = saturating_u32((cy - ry - 1.).max(0.).min(f64::from(self.height())));
        let bottom = saturating_u32((cy + ry + 1.).ceil().max(0.).min(f64::from(self.height())));
        let mut paint_rects = vec![(left, top, right, bottom)];
        if shape.kind == ShapeKind::Rectangle
            && shape.rotation_degrees.rem_euclid(90) == 0
            && let ShapeStyle::Outline { width, .. } = shape.style
            && width < halfw.min(halfh)
        {
            // Quarter-turn rectangle outlines are four strips. Visiting their
            // bounding-box interior would make a thin large outline quadratic.
            let iw = halfw - width;
            let ih = halfh - width;
            let irx = iw * angle.cos().abs() + ih * angle.sin().abs();
            let iry = iw * angle.sin().abs() + ih * angle.cos().abs();
            let il = saturating_u32((cx - irx).ceil().max(f64::from(left)).min(f64::from(right)));
            let ir = saturating_u32((cx + irx).floor().max(f64::from(il)).min(f64::from(right)));
            let it = saturating_u32((cy - iry).ceil().max(f64::from(top)).min(f64::from(bottom)));
            let ib = saturating_u32((cy + iry).floor().max(f64::from(it)).min(f64::from(bottom)));
            paint_rects = vec![
                (left, top, right, it),
                (left, ib, right, bottom),
                (left, it, il, ib),
                (ir, it, right, ib),
            ];
        }
        let rects: Vec<_> = if unchanged_background {
            pixels
                .allocated_rects()
                .flat_map(|(l, t, r, b)| {
                    paint_rects
                        .iter()
                        .map(move |&(pl, pt, pr, pb)| (l.max(pl), t.max(pt), r.min(pr), b.min(pb)))
                })
                .collect()
        } else {
            let mut bytes = 0u64;
            for &(l, t, r, b) in &paint_rects {
                if l < r && t < b {
                    let l = l / TILE_SIZE * TILE_SIZE;
                    let t = t / TILE_SIZE * TILE_SIZE;
                    let r = (r.div_ceil(TILE_SIZE) * TILE_SIZE).min(self.width());
                    let b = (b.div_ceil(TILE_SIZE) * TILE_SIZE).min(self.height());
                    bytes = bytes
                        .checked_add(u64::from(r - l) * u64::from(b - t) * 4)
                        .ok_or(Error::MemoryLimit)?;
                }
            }
            {
                let _check = MemoryReservation::new(bytes)?;
            }
            paint_rects
        };
        let mut changed = false;
        for (l, t, r, b) in rects {
            for y in t..b {
                for x in l..r {
                    if let Some(color) = raster.color_at(x, y) {
                        let previous = pixels.get(x, y);
                        let result = color.over(previous, 255);
                        if result != previous {
                            pixels.set(x, y, result)?;
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            let pixels = self.clip_to_selection(source, pixels, active.preview_clip.as_ref())?;
            changed = **source != pixels;
            if changed {
                self.state.layers[self.state.selected].pixels = Arc::new(pixels);
            }
        }
        self.checkpoint(before, label)?;
        Ok(changed)
    }
}
