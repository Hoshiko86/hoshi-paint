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
        let revision = crate::pixels::next_tile_id()?;
        let preview_clip = self.prepare_preview()?;
        self.active = Some(ActiveEdit::Shape(ActiveShape {
            revision,
            shape,
            preview_clip,
        }));
        Ok(())
    }

    pub fn adjust_shape(&mut self, shape: Shape) -> Result<(), Error> {
        shape.validate()?;
        let active = self.active_shape_mut().ok_or(Error::NoActiveShape)?;
        if active.shape != shape {
            active.revision = crate::pixels::next_tile_id()?;
            active.shape = shape;
        }
        Ok(())
    }

    pub fn cancel_shape(&mut self) {
        if self.active_shape_preview().is_some() {
            self.active = None;
        }
    }

    // Replacing a drawing preview can reuse its mask because the selection
    // stays fixed throughout a live edit.
    pub(crate) fn prepare_preview(&mut self) -> Result<Option<MaskStore>, Error> {
        if self.active_gradient().is_some() {
            self.commit_gradient_pixels()?;
            if let Some(ActiveEdit::Gradient(active)) = self.active.take() {
                return Ok(active.preview_clip);
            }
        }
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
            ShapeKind::Diamond => HistoryLabel::Diamond,
            ShapeKind::Trapezoid => HistoryLabel::Trapezoid,
            ShapeKind::Parallelogram => HistoryLabel::Parallelogram,
            ShapeKind::Triangle => HistoryLabel::Triangle,
            ShapeKind::RightTriangle => HistoryLabel::RightTriangle,
            ShapeKind::Pentagon => HistoryLabel::Pentagon,
            ShapeKind::Hexagon => HistoryLabel::Hexagon,
            ShapeKind::Heptagon => HistoryLabel::Heptagon,
            ShapeKind::Octagon => HistoryLabel::Octagon,
            ShapeKind::ThreePointStar => HistoryLabel::ThreePointStar,
            ShapeKind::FourPointStar => HistoryLabel::FourPointStar,
            ShapeKind::FivePointStar => HistoryLabel::FivePointStar,
            ShapeKind::SixPointStar => HistoryLabel::SixPointStar,
            ShapeKind::Arrow => HistoryLabel::Arrow,
            ShapeKind::NotchedArrow => HistoryLabel::NotchedArrow,
            ShapeKind::PentagonArrow => HistoryLabel::PentagonArrow,
            ShapeKind::ChevronArrow => HistoryLabel::ChevronArrow,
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
            && shape.kind.is_convex()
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
        if matches!(
            shape.kind,
            ShapeKind::Rectangle | ShapeKind::RoundedRectangle
        ) && shape.rotation_degrees.rem_euclid(90) == 0
            && let ShapeStyle::Outline { width, .. } = shape.style
            && width < halfw.min(halfh)
        {
            let radii = if shape.rotation_degrees.rem_euclid(180) == 0 {
                (halfw, halfh)
            } else {
                (halfh, halfw)
            };
            let radius = if shape.kind == ShapeKind::RoundedRectangle {
                shape.corner_radius.min(halfw.min(halfh))
            } else {
                0.
            };
            paint_rects =
                outline_strips((left, top, right, bottom), (cx, cy), radii, radius, width);
        }
        let rects: Vec<_> = if unchanged_background {
            pixels
                .allocated_rects()
                .flat_map(|(l, t, r, b)| {
                    // Strips are ordered vertically, so only intersect this tile row.
                    let first = paint_rects.partition_point(|&(_, _, _, bottom)| bottom <= t);
                    paint_rects
                        .iter()
                        .skip(first)
                        .take_while(move |&&(_, top, _, _)| top < b)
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

type PaintRect = (u32, u32, u32, u32);

// Keep strips disjoint so translucent pixels are blended only once.
fn outline_strips(
    (left, top, right, bottom): PaintRect,
    (cx, cy): (f64, f64),
    (rx, ry): (f64, f64),
    radius: f64,
    width: f64,
) -> Vec<PaintRect> {
    let start = saturating_u32((cy - ry + width).ceil()).clamp(top, bottom);
    let end = saturating_u32((cy + ry - width).floor()).clamp(start, bottom);
    let mut strips = vec![(left, top, right, start)];
    let mut y = start;
    while y < end {
        // Square inner corners need just two side strips. For rounded corners
        // bound the arcs in each tile row by their widest outer span and
        // narrowest inner span over the entire row, including pixel edges.
        let mut next = end;
        let mut outer = rx;
        let mut inner = rx - width;
        if radius > width {
            next = ((y / TILE_SIZE + 1) * TILE_SIZE).min(end);
            let arc_x = rx - radius;
            let arc_y = ry - radius;
            let near = (cy - f64::from(next)).max(f64::from(y) - cy);
            let far = (cy - f64::from(y)).max(f64::from(next) - cy);
            let span = |r: f64, distance: f64| {
                let dy = (distance - arc_y).max(0.);
                arc_x + (r * r - dy * dy).max(0.).sqrt()
            };
            outer = span(radius, near);
            inner = span(radius - width, far);
        }
        let l = saturating_u32(cx - outer).clamp(left, right);
        let r = saturating_u32((cx + outer).ceil()).clamp(l, right);
        let il = saturating_u32((cx - inner).ceil()).clamp(l, r);
        let ir = saturating_u32((cx + inner).floor()).clamp(il, r);
        strips.push((l, y, il, next));
        strips.push((ir, y, r, next));
        y = next;
    }
    strips.push((left, end, right, bottom));
    strips
}
