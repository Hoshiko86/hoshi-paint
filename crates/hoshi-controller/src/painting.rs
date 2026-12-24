//! Brush gestures use the document's isolated, single-entry stroke preview.
use super::tools::{PointerInput, ToolState, brush::BrushTool};
use super::{
    ActiveDrag, BrushSettings, CloneSource, Controller, ControllerError, PointerButton, Tool,
};
use crate::convert;
use hoshi_core::geometry::Point;
use hoshi_core::{BrushTip, FillPattern, Hardness, Spacing, StrokeBlend, StrokeStyle, TipShape};

impl Controller {
    /// Circular brush diameter, shared with shape outlines, in document pixels.
    pub fn brush_width(&self) -> f64 {
        self.stroke_width_pixels()
    }

    /// Set the shared outline width after validating the circular brush limits.
    pub fn set_brush_width(&mut self, width: f64) -> Result<(), ControllerError> {
        BrushTip::new(width, self.settings.antialias)?;
        self.set_stroke_width_pixels(width)
    }

    /// Returns a snapshot of the settings shared by Brush, Eraser and Clone Stamp.
    pub fn brush_settings(&self) -> BrushSettings {
        self.settings.brush
    }

    /// Sets edge hardness for future strokes without recording history.
    /// Invalid percentages leave it unchanged.
    pub fn set_brush_hardness(&mut self, percent: u8) -> Result<(), ControllerError> {
        self.settings.brush.hardness = Hardness::new(percent)?;
        Ok(())
    }

    /// Sets dab spacing for future strokes without recording history.
    /// Invalid percentages leave it unchanged.
    pub fn set_brush_spacing(&mut self, percent: u16) -> Result<(), ControllerError> {
        self.settings.brush.spacing = Spacing::new(percent)?;
        Ok(())
    }

    /// Sets the fill pattern for future Brush and Eraser strokes without recording history.
    pub fn set_brush_fill(&mut self, fill: FillPattern) {
        self.settings.brush.fill = fill;
    }

    /// Changes smoothing for future brush strokes without recording history.
    pub fn set_path_smoothing(&mut self, enabled: bool) {
        self.settings.brush.smoothing = enabled;
    }

    /// Returns the last Clone Stamp source in document coordinates.
    pub fn clone_source(&self) -> Option<Point> {
        self.clone_source.as_ref().map(|source| source.point)
    }

    /// Returns source minus destination, locked by the first clone stroke.
    pub fn clone_offset(&self) -> Option<(i64, i64)> {
        self.clone_offset
    }

    /// The destination exists only while the active brush owns a clone stroke.
    pub(super) fn clone_destination(&self) -> Option<Point> {
        match &self.drag {
            Some(ActiveDrag::Tool {
                state: ToolState::Brush(tool),
                ..
            }) => tool.clone_destination(),
            _ => None,
        }
    }

    fn clone_target(&mut self, point: Point) -> Option<(usize, (i64, i64))> {
        if self.modifiers.control {
            self.clone_source = Some(CloneSource {
                layer: self.document.selected_layer(),
                point,
            });
            self.clone_offset = None;
            return None;
        }
        let source = self.clone_source.as_ref()?;
        if source.layer >= self.document.layers().len() {
            self.clone_source = None;
            self.clone_offset = None;
            return None;
        }
        let offset = self.clone_offset.get_or_insert_with(|| {
            (
                convert::saturating_i64((source.point.x - point.x).round()),
                convert::saturating_i64((source.point.y - point.y).round()),
            )
        });
        Some((source.layer, *offset))
    }

    pub(super) fn begin_paint(
        &mut self,
        p: PointerInput,
        button: PointerButton,
        point: Point,
    ) -> Result<(), ControllerError> {
        let source = if self.tool == Tool::CloneStamp {
            let Some(target) = self.clone_target(point) else {
                return Ok(());
            };
            Some(target)
        } else {
            None
        };
        self.commit()?;
        let settings = self.brush_settings();
        let tip = match settings.shape {
            TipShape::Round => BrushTip::new(settings.width.get(), self.settings.antialias)?,
        }
        .with_hardness(settings.hardness)
        .with_spacing(settings.spacing)
        .with_fill(if source.is_some() {
            FillPattern::Solid
        } else {
            settings.fill
        });
        let blend = if self.tool == Tool::Eraser {
            StrokeBlend::Erase
        } else {
            StrokeBlend::Paint(match button {
                PointerButton::Primary => self.colors.primary,
                PointerButton::Secondary => self.colors.secondary,
            })
        };
        let mut tool = BrushTool::new(StrokeStyle { tip, blend }, settings.smoothing);
        if let Some((layer, offset)) = source {
            tool = tool.with_clone_source(layer, offset);
        }
        self.begin_tool(ToolState::Brush(tool), p, false)
    }

    pub(super) fn finish_stroke(&mut self) -> Result<bool, ControllerError> {
        let tail = if let Some(ActiveDrag::Tool {
            state: ToolState::Brush(tool),
            ..
        }) = &self.drag
        {
            let tail = tool.finish_path(&mut self.document);
            self.clear_gesture();
            tail
        } else {
            Ok(())
        };
        match tail.and_then(|()| self.document.commit_stroke()) {
            Ok(changed) => Ok(changed),
            // A failed finish discards the stroke, leaving the document as it
            // was before the stroke (Paint.NET parity; owner decision, #77).
            // The core keeps a failed stroke active only so callers can choose.
            Err(error) => {
                self.document.cancel_stroke();
                Err(error.into())
            }
        }
    }
}
