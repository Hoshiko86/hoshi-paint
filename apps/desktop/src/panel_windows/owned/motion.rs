use super::super::{
    geometry::{followed, snapped_drag},
    window_rect::pointer_geometry,
};
use super::{Drag, FloatRect, Gesture, OwnedPanels, Panel, Window, apply_rect, outer_rect};

impl OwnedPanels {
    pub(super) fn flush_follow(&self, refresh: &dyn Fn()) {
        if self.follow_pending.replace(false) {
            if !self.initialize() {
                self.follow();
            }
            refresh();
        }
    }

    pub(super) fn follow(&self) {
        let Some(current) = self.workspace() else {
            return;
        };
        let unchanged = self
            .workspace
            .borrow()
            .as_ref()
            .is_some_and(|old| old.frame == current.frame && old.rect == current.rect);
        let rect = current.rect.clone();
        let Some(previous) = self.workspace.replace(Some(current)) else {
            return;
        };
        if unchanged || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        for panel in &self.panels {
            (panel.visit)(&mut |window| {
                let start = panel.rect.borrow().clone();
                if let Some(start) = start {
                    let Some(next) = followed(
                        &start,
                        panel.anchor.get(),
                        previous.rect.clone(),
                        rect.clone(),
                    ) else {
                        // AppKit may have moved the child along with its parent.
                        if window.is_visible() && outer_rect(window).as_ref() != Some(&start) {
                            apply_rect(window, &start, true);
                        }
                        return;
                    };
                    let actual = if window.is_visible() {
                        apply_rect(window, &next, true);
                        outer_rect(window)
                    } else {
                        None
                    };
                    panel.rect.replace(Some(actual.unwrap_or(next)));
                }
            });
        }
    }

    pub(super) fn moved(&self, panel: &Panel, window: &Window, point: (f32, f32), min: (f32, f32)) {
        let Some(workspace) = self.workspace() else {
            return;
        };
        let Some((pointer, minimum)) = pointer_geometry(window, point, min) else {
            return;
        };
        if let Some(gesture) = panel.pending_gesture.take() {
            // The chrome forwards a pointer sample immediately after the begin callback.
            if let Some(rect) = outer_rect(window) {
                panel.drag.replace(Some(Drag {
                    gesture,
                    rect,
                    pointer,
                }));
            }
            return;
        }
        let Some((rect, resize)) = panel.drag.borrow().as_ref().map(|drag| {
            let others = self.peers(window);
            (
                snapped_drag(drag, pointer, workspace.rect, &others, minimum),
                matches!(drag.gesture, Gesture::Resize(_)),
            )
        }) else {
            return;
        };
        apply_rect(window, &rect, resize);
        panel.rect.replace(outer_rect(window));
    }

    fn peers(&self, moving: &Window) -> Vec<FloatRect> {
        let mut rects = Vec::with_capacity(self.panels.len() - 1);
        for panel in &self.panels {
            (panel.visit)(&mut |window| {
                if !std::ptr::eq(window, moving)
                    && window.is_visible()
                    && let Some(rect) = outer_rect(window)
                {
                    rects.push(rect);
                }
            });
        }
        rects
    }
}
