//! Brush/eraser stroke lifecycle: an isolated preview that commits as one
//! history entry, mirroring the shape draw → commit contract.

use crate::active_edit::ActiveEdit;
use crate::geometry::Point;
use crate::mask::MaskStore;
use crate::stroke::{CoverageMask, Pressure, StrokeBlend, StrokeStyle};
use crate::{Color, Document, Error, HistoryLabel};
use std::sync::Arc;

/// A stroke in progress. Its coverage lives outside layer pixels until commit,
/// so the preview never changes committed state.
pub(crate) struct ActiveStroke {
    layer: usize,
    style: StrokeStyle,
    label: HistoryLabel,
    last: Point,
    pressure: Pressure,
    carry: f64,
    mask: CoverageMask,
    preview_clip: Option<MaskStore>,
}

impl ActiveStroke {
    /// Nonzero stroke coverage bounds with exclusive right and bottom edges.
    pub(crate) fn covered_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        self.mask.covered_bounds()
    }

    /// The layer the stroke paints on, fixed when the stroke begins.
    pub(crate) fn layer(&self) -> usize {
        self.layer
    }

    /// The selection coverage cached when the stroke began.
    pub(crate) fn preview_clip(&self) -> Option<&MaskStore> {
        self.preview_clip.as_ref()
    }

    /// The previewed color of `(x, y)` on the stroke's layer.
    pub(crate) fn apply(&self, x: u32, y: u32, destination: Color) -> Color {
        self.style
            .blend
            .apply(destination, self.mask.coverage(x, y))
    }
}

impl Document {
    /// Starts a stroke on the selected layer with a dab at `at`. An active
    /// shape is committed first; if the dab cannot be stamped (for example
    /// over the memory budget) the shape stays editable and nothing changes.
    pub fn begin_stroke(&mut self, style: StrokeStyle, at: Point) -> Result<(), Error> {
        self.begin_stroke_with_pressure(style, at, Pressure::FULL)
    }

    /// Starts a stroke with the initial dab scaled by the supplied pressure.
    pub fn begin_stroke_with_pressure(
        &mut self,
        style: StrokeStyle,
        at: Point,
        pressure: Pressure,
    ) -> Result<(), Error> {
        let label = match style.blend {
            StrokeBlend::Paint(_) => HistoryLabel::Brush,
            StrokeBlend::Erase => HistoryLabel::Eraser,
        };
        self.start_stroke(style, at, pressure, label)
    }

    /// Starts a full-pressure stroke recorded as Pencil on commit.
    pub fn begin_pencil_stroke(&mut self, style: StrokeStyle, at: Point) -> Result<(), Error> {
        self.start_stroke(style, at, Pressure::FULL, HistoryLabel::Pencil)
    }

    fn start_stroke(
        &mut self,
        style: StrokeStyle,
        at: Point,
        pressure: Pressure,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        if !(at.x.is_finite() && at.y.is_finite()) {
            return Err(Error::InvalidStroke);
        }
        self.reject_active_stroke()?;
        let mut mask = CoverageMask::new(self.width(), self.height());
        mask.stamp_segment(at, at, style.tip.scaled(pressure))?;
        let preview_clip = self.prepare_preview()?;
        self.active = Some(ActiveEdit::Stroke(ActiveStroke {
            layer: self.state.selected,
            style,
            label,
            last: at,
            pressure,
            carry: 0.,
            mask,
            preview_clip,
        }));
        Ok(())
    }

    /// Extends the active stroke with a segment from its last point to `to`.
    /// Points may lie outside the canvas; coverage is clipped.
    pub fn extend_stroke(&mut self, to: Point) -> Result<(), Error> {
        self.extend_stroke_with_pressure(to, Pressure::FULL)
    }

    /// Interpolates pressure from the last accepted point to this one.
    pub fn extend_stroke_with_pressure(
        &mut self,
        to: Point,
        pressure: Pressure,
    ) -> Result<(), Error> {
        let stroke = self.active_stroke_mut().ok_or(Error::NoActiveStroke)?;
        stroke.carry = stroke.mask.extend_with_pressure(
            stroke.last,
            to,
            stroke.style.tip,
            stroke.carry,
            stroke.pressure,
            pressure,
        )?;
        stroke.pressure = pressure;
        stroke.last = to;
        Ok(())
    }

    /// Writes the stroke into its layer as one history entry with its original
    /// tool label. Returns whether pixels changed; a no-op adds no
    /// entry. On error the layer and history are unchanged and the stroke
    /// stays active so the caller can retry or cancel.
    pub fn commit_stroke(&mut self) -> Result<bool, Error> {
        let Some(stroke) = self.take_active_stroke() else {
            return Ok(false);
        };
        if stroke.mask.is_empty() {
            return Ok(false);
        }
        let Some(layer) = self.state.layers.get(stroke.layer) else {
            self.active = Some(ActiveEdit::Stroke(stroke));
            return Err(Error::InvalidLayer);
        };
        let mut pixels = (*layer.pixels).clone();
        // One rectangle per touched tile; collected so the stroke can be put
        // back on failure while iterating.
        let rects: Vec<_> = stroke.mask.covered_rects().collect();
        let mut changed = false;
        for (left, top, right, bottom) in rects {
            for y in top..bottom {
                for x in left..right {
                    let previous = pixels.get(x, y);
                    let next = stroke.apply(x, y, previous);
                    if next != previous {
                        if let Err(error) = pixels.set(x, y, next) {
                            self.active = Some(ActiveEdit::Stroke(stroke));
                            return Err(error);
                        }
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return Ok(false);
        }
        let pixels = match self.clip_to_selection(&layer.pixels, pixels, stroke.preview_clip()) {
            Ok(pixels) => pixels,
            Err(error) => {
                self.active = Some(ActiveEdit::Stroke(stroke));
                return Err(error);
            }
        };
        if *layer.pixels == pixels {
            return Ok(false);
        }
        let before = self.state.clone();
        self.state.layers[stroke.layer].pixels = Arc::new(pixels);
        if let Err(error) = self.checkpoint(before, stroke.label) {
            self.active = Some(ActiveEdit::Stroke(stroke));
            return Err(error);
        }
        Ok(true)
    }

    /// Discards the active stroke without touching pixels or history.
    pub fn cancel_stroke(&mut self) {
        if self.has_active_stroke() {
            self.active = None;
        }
    }

    /// Whether a stroke preview is active.
    pub fn has_active_stroke(&self) -> bool {
        self.active_stroke().is_some()
    }
}
