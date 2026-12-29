use std::sync::Arc;

use crate::convert::saturating_u32;
use crate::effects::{Effect, Params};
use crate::floating::Floating;
use crate::geometry::Frame;
use crate::mask::{MaskStore, TileView};
use crate::painting::ActiveStroke;
use crate::{Document, Error, Gradient, LineCurve, Selection, Shape, TILE_SIZE};

/// The single live preview edit (ADR 0001 §5).
pub(crate) enum ActiveEdit {
    Shape(ActiveShape),
    Line(ActiveLine),
    Gradient(ActiveGradient),
    Stroke(ActiveStroke),
    Effect(EffectPreview),
    MoveSelection {
        base: Arc<Selection>,
        preview: Option<Arc<Selection>>,
    },
    MovePixels {
        revision: u64,
        base: Arc<Floating>,
        preview: Arc<Floating>,
    },
}

/// Rendered adjustment and coverage fixed to the layer selected at begin.
pub(crate) struct EffectPreview {
    pub(crate) layer: usize,
    pub(crate) effect: &'static dyn Effect,
    pub(crate) params: Params,
    pub(crate) revision: u64,
    pub(crate) preview_clip: Option<MaskStore>,
    /// Placement staged until the effect and its history entry can commit together.
    pub(crate) finished: Option<Box<crate::State>>,
    pub(crate) rendered: crate::PixelStore,
}

/// A shape preview and the selection coverage captured when it began.
pub(crate) struct ActiveShape {
    pub(crate) shape: Shape,
    pub(crate) revision: u64,
    pub(crate) preview_clip: Option<MaskStore>,
}

/// A live gradient with selection coverage fixed at begin time.
pub(crate) struct ActiveGradient {
    pub(crate) gradient: Gradient,
    pub(crate) revision: u64,
    pub(crate) preview_clip: Option<MaskStore>,
}

/// A live line with selection coverage fixed at begin time.
pub(crate) struct ActiveLine {
    pub(crate) line: LineCurve,
    // Computing bounds flattens the curve. Reuse the result from validation.
    pub(crate) bounds: (i64, i64, u32, u32),
    pub(crate) revision: u64,
    pub(crate) preview_clip: Option<MaskStore>,
}

type Bounds = (u32, u32, u32, u32);

fn intersect((left, top, right, bottom): Bounds, other: Bounds) -> Option<Bounds> {
    let (l, t, r, b) = other;
    let (left, top, right, bottom) = (left.max(l), top.max(t), right.min(r), bottom.min(b));
    (left < right && top < bottom).then_some((left, top, right, bottom))
}

fn union((left, top, right, bottom): Bounds, (l, t, r, b): Bounds) -> Bounds {
    (left.min(l), top.min(t), right.max(r), bottom.max(b))
}

fn shape_bounds(shape: Shape, width: u32, height: u32) -> Option<Bounds> {
    let frame = Frame::from_shape(shape);
    let (u, v) = frame.axes();
    // The maximum offset of the rotated corners along each document axis.
    let dx = (u.x.abs() * frame.width + v.x.abs() * frame.height) / 2.;
    let dy = (u.y.abs() * frame.width + v.y.abs() * frame.height) / 2.;
    let (left, right) = (frame.center.x - dx, frame.center.x + dx);
    let (top, bottom) = (frame.center.y - dy, frame.center.y + dy);
    if right <= 0. || bottom <= 0. || left >= f64::from(width) || top >= f64::from(height) {
        return None;
    }
    // Round outward and add one pixel for antialiasing.
    Some((
        saturating_u32(left.floor() - 1.),
        saturating_u32(top.floor() - 1.),
        saturating_u32(right.ceil() + 1.),
        saturating_u32(bottom.ceil() + 1.),
    ))
}

impl Document {
    /// Identifies the live content of an intersecting tile. Pair with its
    /// committed signature to validate a cached composite.
    pub fn live_tile_revision(&self, tx: u32, ty: u32) -> Option<u64> {
        let (x, y, w, h) = self.live_edit_bounds()?;
        if !(x / TILE_SIZE..(x + w).div_ceil(TILE_SIZE)).contains(&tx)
            || !(y / TILE_SIZE..(y + h).div_ceil(TILE_SIZE)).contains(&ty)
        {
            return None;
        }
        // Selection masks allocate tiles only for nonzero coverage.
        let clipped_revision = |clip: Option<&MaskStore>, revision| {
            clip.is_none_or(|mask| !matches!(mask.tile(tx, ty), TileView::Background(0)))
                .then_some(revision)
        };
        Some(match self.active.as_ref()? {
            ActiveEdit::Shape(active) => active.revision,
            ActiveEdit::Line(active) => active.revision,
            ActiveEdit::Gradient(active) => {
                clipped_revision(active.preview_clip.as_ref(), active.revision)?
            }
            ActiveEdit::Effect(active) => {
                clipped_revision(active.preview_clip.as_ref(), active.revision)?
            }
            ActiveEdit::MoveSelection { .. } => return None,
            ActiveEdit::MovePixels { revision, .. } => *revision,
            ActiveEdit::Stroke(stroke) => stroke.tile_revision(tx, ty),
        })
    }

    /// Conservative canvas-clipped bounds as (x, y, width, height) where
    /// `sampler(true)` may differ from `sampler(false)`. Returns `None` when
    /// there is no live edit or its possible changes miss the canvas.
    pub fn live_edit_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        let canvas = (0, 0, self.width(), self.height());
        let (bounds, clip) = match self.active.as_ref()? {
            ActiveEdit::Gradient(active) => (canvas, active.preview_clip.as_ref()),
            ActiveEdit::Effect(active) => (canvas, active.preview_clip.as_ref()),
            ActiveEdit::Shape(active) => (
                shape_bounds(active.shape, self.width(), self.height())?,
                active.preview_clip.as_ref(),
            ),
            ActiveEdit::Line(active) => {
                let (x, y, w, h) = active.bounds;
                let clamp = |n: i64, limit: u32| u32::try_from(n.clamp(0, i64::from(limit))).ok();
                let bounds = (
                    clamp(x, self.width())?,
                    clamp(y, self.height())?,
                    clamp(x.saturating_add(i64::from(w)), self.width())?,
                    clamp(y.saturating_add(i64::from(h)), self.height())?,
                );
                (bounds, active.preview_clip.as_ref())
            }
            ActiveEdit::Stroke(stroke) => (stroke.covered_bounds()?, stroke.preview_clip()),
            ActiveEdit::MoveSelection { .. } => return None,
            ActiveEdit::MovePixels { base, preview, .. } => (
                base.affected_bounds()
                    .chain(preview.affected_bounds())
                    .reduce(union)?,
                None,
            ),
        };
        let limit = match clip {
            Some(mask) => intersect(canvas, mask.covered_bounds()?)?,
            None => canvas,
        };
        let (left, top, right, bottom) = intersect(bounds, limit)?;
        Some((left, top, right - left, bottom - top))
    }

    /// Borrows the active shape and its cached clip.
    pub(crate) fn active_shape_preview(&self) -> Option<&ActiveShape> {
        match &self.active {
            Some(ActiveEdit::Shape(shape)) => Some(shape),
            _ => None,
        }
    }

    /// Mutably borrows the shape preview when present.
    pub(crate) fn active_shape_mut(&mut self) -> Option<&mut ActiveShape> {
        match &mut self.active {
            Some(ActiveEdit::Shape(shape)) => Some(shape),
            _ => None,
        }
    }

    /// Borrows the active line and its cached clip.
    pub(crate) fn active_line_preview(&self) -> Option<&ActiveLine> {
        match &self.active {
            Some(ActiveEdit::Line(line)) => Some(line),
            _ => None,
        }
    }

    /// Mutably borrows the line preview when present.
    pub(crate) fn active_line_mut(&mut self) -> Option<&mut ActiveLine> {
        match &mut self.active {
            Some(ActiveEdit::Line(line)) => Some(line),
            _ => None,
        }
    }

    /// Borrows the stroke preview when present.
    pub(crate) fn active_stroke(&self) -> Option<&ActiveStroke> {
        match &self.active {
            Some(ActiveEdit::Stroke(stroke)) => Some(stroke),
            _ => None,
        }
    }

    /// Mutably borrows the stroke preview when present.
    pub(crate) fn active_stroke_mut(&mut self) -> Option<&mut ActiveStroke> {
        match &mut self.active {
            Some(ActiveEdit::Stroke(stroke)) => Some(stroke),
            _ => None,
        }
    }

    /// Takes the stroke for commit, preserving any shape preview.
    pub(crate) fn take_active_stroke(&mut self) -> Option<ActiveStroke> {
        match self.active.take() {
            Some(ActiveEdit::Stroke(stroke)) => Some(stroke),
            other => {
                self.active = other;
                None
            }
        }
    }

    /// Reports the edit that must finish before this command can run.
    pub(crate) fn reject_live_edit(&self) -> Result<(), Error> {
        match &self.active {
            Some(ActiveEdit::Shape(_) | ActiveEdit::Line(_) | ActiveEdit::Gradient(_)) => {
                Err(Error::ActiveShape)
            }
            Some(ActiveEdit::Stroke(_)) => Err(Error::ActiveStroke),
            Some(ActiveEdit::Effect(_)) => Err(Error::ActiveEffect),
            Some(ActiveEdit::MoveSelection { .. }) => Err(Error::ActiveSelectionDrag),
            Some(ActiveEdit::MovePixels { .. }) => Err(Error::ActivePixelDrag),
            None => Ok(()),
        }
    }

    /// Allows commands that can proceed with or commit a shape, line or gradient preview.
    pub(crate) fn reject_active_stroke(&self) -> Result<(), Error> {
        match &self.active {
            Some(ActiveEdit::Shape(_) | ActiveEdit::Line(_) | ActiveEdit::Gradient(_)) | None => {
                Ok(())
            }
            _ => self.reject_live_edit(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;
    use crate::{
        BrushTip, Color, HistoryLabel, ProjectError, ShapeKind, ShapeStyle, StrokeBlend,
        StrokeStyle,
    };

    const RED: Color = Color::rgba(255, 0, 0, 255);

    fn shape() -> Shape {
        Shape::new(ShapeKind::Rectangle, 0, 0, 2, 2, ShapeStyle::Fill(RED))
    }

    fn begin_stroke(doc: &mut Document) -> Result<(), Error> {
        let style = StrokeStyle {
            tip: BrushTip::new(3., false)?,
            blend: StrokeBlend::Paint(RED),
        };
        doc.begin_stroke(style, Point::new(5.5, 5.5))
    }

    #[test]
    fn beginning_a_stroke_commits_the_shape() {
        let mut doc = Document::new(8, 8).unwrap();
        let before = doc.composite_pixel(0, 0, false);
        doc.begin_shape(shape()).unwrap();
        let preview = doc.composite_pixel(0, 0, true);
        assert_ne!(before, preview);

        begin_stroke(&mut doc).unwrap();
        assert!(matches!(doc.active, Some(ActiveEdit::Stroke(_))));
        assert_eq!(doc.active_shape(), None);
        assert_eq!(doc.composite_pixel(0, 0, false), preview);
        assert_eq!(doc.undo_len(), 1);
        assert_eq!(doc.history_step(1).unwrap().label, HistoryLabel::Rectangle);
    }

    #[test]
    fn failed_shape_commit_preserves_the_shape_when_starting_a_stroke() {
        let mut doc = Document::new(8, 8).unwrap();
        let scratch = tempfile::tempdir().unwrap();
        doc.set_history_directory(scratch.path().join("missing"))
            .unwrap();
        let before = doc.composite(false);
        doc.begin_shape(shape()).unwrap();

        assert_eq!(begin_stroke(&mut doc), Err(Error::HistoryIo));
        assert_eq!(doc.active_shape(), Some(shape()));
        assert!(!doc.has_active_stroke());
        assert_eq!(doc.composite(false), before);
        assert_eq!(doc.undo_len(), 0);
    }

    #[test]
    fn beginning_a_shape_during_a_stroke_preserves_the_stroke() {
        let mut doc = Document::new(8, 8).unwrap();
        begin_stroke(&mut doc).unwrap();
        let preview = doc.composite(true);

        assert_eq!(doc.begin_shape(shape()), Err(Error::ActiveStroke));
        assert!(!doc.commit_shape().unwrap());
        doc.cancel_shape();
        assert!(doc.has_active_stroke());
        assert_eq!(doc.composite(true), preview);
        assert_eq!(doc.undo_len(), 0);
    }

    #[test]
    fn commands_report_the_specific_live_edit() {
        type Command = fn(&mut Document) -> Result<(), Error>;
        let commands: &[Command] = &[
            |doc| doc.add_layer("layer").map(drop),
            Document::select_all,
            Document::deselect_all,
            Document::invert_selection,
            Document::flatten,
            |doc| doc.flatten_for_save(None),
            |doc| doc.set_resolution(96.),
            |doc| doc.go_to_history_step(0).map(drop),
            |doc| doc.redo().map(drop),
        ];
        let starts: &[(Command, Error)] = &[
            (|doc| doc.begin_shape(shape()), Error::ActiveShape),
            (begin_stroke, Error::ActiveStroke),
        ];
        for &(start, error) in starts {
            let mut doc = Document::new(8, 8).unwrap();
            start(&mut doc).unwrap();
            for command in commands {
                assert_eq!(command(&mut doc), Err(error));
            }
            assert!(matches!(
                doc.write_project(Vec::new()),
                Err(ProjectError::ActiveShape)
            ));
            assert_eq!(doc.reject_live_edit(), Err(error));
            assert_eq!(doc.undo_len(), 0);
        }
    }

    #[test]
    fn stroke_commands_preserve_a_shape_preview() {
        let mut doc = Document::new(8, 8).unwrap();
        doc.begin_shape(shape()).unwrap();
        assert!(!doc.commit_stroke().unwrap());
        doc.cancel_stroke();
        assert_eq!(doc.active_shape(), Some(shape()));
        assert_eq!(doc.undo_len(), 0);
    }
}
