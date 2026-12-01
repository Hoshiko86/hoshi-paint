//! Brush gestures use the document's isolated, single-entry stroke preview.
use super::tools::{PointerInput, ToolState, brush::BrushTool};
use super::{
    ActiveDrag, BrushSettings, BrushWidth, Controller, ControllerError, PointerButton, Tool,
    ToolSettings,
};
use hoshi_core::{BrushTip, FillPattern, Hardness, Spacing, StrokeBlend, StrokeStyle, TipShape};

impl Controller {
    /// Circular brush diameter, shared with shape outlines, in document pixels.
    pub fn brush_width(&self) -> f64 {
        self.stroke_width_pixels()
    }

    /// Set the shared outline width after validating the circular brush limits.
    pub fn set_brush_width(&mut self, width: f64) -> Result<(), ControllerError> {
        BrushTip::new(width, self.settings.antialias)?;
        self.set_settings(ToolSettings {
            brush: BrushSettings {
                width: BrushWidth::new(width)?,
                ..self.settings.brush
            },
            ..self.settings
        })
    }

    /// Returns a snapshot of the settings shared by Brush and Eraser.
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

    /// Changes smoothing for future Brush and Eraser strokes without recording history.
    pub fn set_path_smoothing(&mut self, enabled: bool) {
        self.settings.brush.smoothing = enabled;
    }

    pub(super) fn begin_paint(
        &mut self,
        p: PointerInput,
        button: PointerButton,
    ) -> Result<(), ControllerError> {
        self.commit()?;
        let settings = self.brush_settings();
        let tip = match settings.shape {
            TipShape::Round => BrushTip::new(settings.width.get(), self.settings.antialias)?,
        }
        .with_hardness(settings.hardness)
        .with_spacing(settings.spacing)
        .with_fill(settings.fill);
        let blend = if self.tool == Tool::Eraser {
            StrokeBlend::Erase
        } else {
            StrokeBlend::Paint(match button {
                PointerButton::Primary => self.colors.primary,
                PointerButton::Secondary => self.colors.secondary,
            })
        };
        self.begin_tool(
            ToolState::Brush(BrushTool::new(
                StrokeStyle { tip, blend },
                settings.smoothing,
            )),
            p,
            false,
        )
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
