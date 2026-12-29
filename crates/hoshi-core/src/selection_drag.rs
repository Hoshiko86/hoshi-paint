use std::sync::Arc;

use crate::floating::Floating;
use crate::geometry::Affine;
use crate::{ActiveEdit, Document, Error, HistoryLabel};

impl Document {
    /// Starts an outline preview from the committed selection with no floating pixels.
    pub fn begin_selection_drag(&mut self) -> Result<(), Error> {
        self.reject_live_edit()?;
        if self.has_floating() {
            return Err(Error::FloatingPixels);
        }
        let base = self.state.selection.as_ref().ok_or(Error::NoSelection)?;
        self.active = Some(ActiveEdit::MoveSelection {
            base: Arc::clone(base),
            preview: Some(Arc::clone(base)),
        });
        Ok(())
    }

    /// Replaces the preview relative to the original outline, keeping it on error.
    pub fn update_selection_drag_transform(&mut self, transform: Affine) -> Result<(), Error> {
        let Some(ActiveEdit::MoveSelection { base, preview }) = &mut self.active else {
            return Err(Error::NoActiveSelectionDrag);
        };
        Floating::placement_inverse(&transform)?;
        *preview = base.transformed(&transform)?.map(Arc::new);
        Ok(())
    }

    /// Commits a changed, nonempty outline as one undo step. Errors keep the drag live.
    pub fn end_selection_drag(&mut self) -> Result<bool, Error> {
        let Some(ActiveEdit::MoveSelection { base, preview }) = &self.active else {
            return Err(Error::NoActiveSelectionDrag);
        };
        let changed = preview
            .as_ref()
            .is_some_and(|next| !next.same_outline(base));
        if changed {
            let before = self.state.clone();
            self.state.selection = preview.clone();
            self.checkpoint(before, HistoryLabel::MoveSelection)?;
        }
        self.active = None;
        Ok(changed)
    }

    /// Discards only the selection preview, leaving committed state untouched.
    pub fn cancel_selection_drag(&mut self) {
        if self.has_selection_drag() {
            self.active = None;
        }
    }

    /// Returns whether an outline drag is live, even if its preview is empty.
    pub fn has_selection_drag(&self) -> bool {
        matches!(self.active, Some(ActiveEdit::MoveSelection { .. }))
    }
}
