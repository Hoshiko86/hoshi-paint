//! Stroke lifecycle: an isolated preview that commits as one
//! history entry, mirroring the shape draw → commit contract.

use crate::active_edit::ActiveEdit;
use crate::geometry::Point;
use crate::mask::MaskStore;
use crate::stroke::{CoverageMask, Pressure, StrokeBlend, StrokeStyle};
use crate::{Color, Document, Error, HistoryLabel, PixelStore};
use std::sync::Arc;

// A clone source starts as a layer index and becomes a snapshot after preview setup.
enum StrokeKind<T> {
    Standard(HistoryLabel),
    CloneStamp { source: T, offset: (i64, i64) },
}

/// A stroke in progress. Its coverage lives outside layer pixels until commit,
/// so the preview never changes committed state.
pub(crate) struct ActiveStroke {
    layer: usize,
    style: StrokeStyle,
    kind: StrokeKind<Arc<PixelStore>>,
    last: Point,
    pressure: Pressure,
    carry: f64,
    mask: CoverageMask,
    preview_clip: Option<MaskStore>,
}

impl ActiveStroke {
    /// Revision of this stroke's coverage at tile coordinates.
    pub(crate) fn tile_revision(&self, tx: u32, ty: u32) -> u64 {
        self.mask.tile_revision(tx, ty)
    }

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
        let blend = match &self.kind {
            StrokeKind::Standard(_) => self.style.blend,
            StrokeKind::CloneStamp {
                source,
                offset: (dx, dy),
            } => {
                let sx = i64::from(x).saturating_add(*dx);
                let sy = i64::from(y).saturating_add(*dy);
                let color = match (u32::try_from(sx), u32::try_from(sy)) {
                    (Ok(sx), Ok(sy)) if sx < source.width() && sy < source.height() => {
                        source.get(sx, sy)
                    }
                    _ => Color::TRANSPARENT,
                };
                StrokeBlend::Paint(color)
            }
        };
        blend.apply(destination, self.mask.coverage(x, y))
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
        self.start_stroke(style, at, pressure, StrokeKind::Standard(label))
    }

    /// Starts a full-pressure stroke recorded as Pencil on commit.
    pub fn begin_pencil_stroke(&mut self, style: StrokeStyle, at: Point) -> Result<(), Error> {
        self.start_stroke(
            style,
            at,
            Pressure::FULL,
            StrokeKind::Standard(HistoryLabel::Pencil),
        )
    }

    /// Paints from a snapshot of `source_layer`, ignoring `style.blend`.
    /// The fixed offset is source minus destination in document pixels.
    pub fn begin_clone_stroke(
        &mut self,
        style: StrokeStyle,
        at: Point,
        pressure: Pressure,
        source_layer: usize,
        offset: (i64, i64),
    ) -> Result<(), Error> {
        self.start_stroke(
            style,
            at,
            pressure,
            StrokeKind::CloneStamp {
                source: source_layer,
                offset,
            },
        )
    }

    fn start_stroke(
        &mut self,
        style: StrokeStyle,
        at: Point,
        pressure: Pressure,
        kind: StrokeKind<usize>,
    ) -> Result<(), Error> {
        if !(at.x.is_finite() && at.y.is_finite()) {
            return Err(Error::InvalidStroke);
        }
        self.reject_active_stroke()?;
        if let StrokeKind::CloneStamp { source, .. } = kind
            && source >= self.state.layers.len()
        {
            return Err(Error::InvalidLayer);
        }
        let mut mask = CoverageMask::new(self.width(), self.height());
        mask.stamp_segment(at, at, style.tip.scaled(pressure))?;
        let preview_clip = self.prepare_preview()?;
        let kind = match kind {
            StrokeKind::Standard(label) => StrokeKind::Standard(label),
            StrokeKind::CloneStamp { source, offset } => {
                let layer = self.state.layers.get(source).ok_or(Error::InvalidLayer)?;
                StrokeKind::CloneStamp {
                    source: Arc::clone(&layer.pixels),
                    offset,
                }
            }
        };
        self.active = Some(ActiveEdit::Stroke(ActiveStroke {
            layer: self.state.selected,
            style,
            kind,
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
        let clip = stroke.preview_clip();
        let mut changed = false;
        for (left, top, right, bottom) in rects {
            for y in top..bottom {
                for x in left..right {
                    let coverage = clip.map_or(255, |mask| mask.get(x, y));
                    if coverage == 0 {
                        continue;
                    }
                    let previous = pixels.get(x, y);
                    let edited = stroke.apply(x, y, previous);
                    if edited == previous {
                        continue;
                    }
                    let next = crate::clip::clip_color(previous, edited, coverage);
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
        let before = self.state.clone();
        self.state.layers[stroke.layer].pixels = Arc::new(pixels);
        let label = match stroke.kind {
            StrokeKind::Standard(label) => label,
            StrokeKind::CloneStamp { .. } => HistoryLabel::CloneStamp,
        };
        if let Err(error) = self.checkpoint(before, label) {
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
