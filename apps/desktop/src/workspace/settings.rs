use super::{Workspace, WorkspaceError};
use hoshi_controller::{Color, ColorState, Controller, ControllerError, ToolSettings};
use hoshi_core::ShapeKind;

#[derive(Clone, Copy)]
pub(super) struct Shared {
    pub(super) settings: ToolSettings,
    pub(super) colors: ColorState,
    shape_kind: ShapeKind,
    corner_radius: f64,
}
impl Shared {
    pub(super) fn from_controller(controller: &Controller) -> Self {
        Self {
            settings: controller.settings(),
            colors: controller.colors(),
            shape_kind: controller.shape_kind(),
            corner_radius: controller.corner_radius(),
        }
    }

    pub(super) fn apply(&self, target: &mut Controller) -> Result<(), ControllerError> {
        target.set_settings(self.settings)?;
        target.set_colors(self.colors)?;
        target.set_shape_kind(self.shape_kind)?;
        target.set_corner_radius(self.corner_radius)
    }
}

impl Workspace {
    /// Returns live tool settings when a tab is open, or the stored workspace settings.
    pub fn settings(&self) -> ToolSettings {
        self.active_tab()
            .map_or(self.shared.settings, |tab| tab.controller.settings())
    }

    /// Returns live colors when a tab is open, or the stored workspace colors.
    pub fn colors(&self) -> ColorState {
        self.active_tab()
            .map_or(self.shared.colors, |tab| tab.controller.colors())
    }

    /// Returns Secondary for the New dialog, including when all tabs are closed.
    pub fn secondary_color(&self) -> Color {
        self.colors().secondary
    }

    /// Returns the active tab's shape kind or the stored workspace choice.
    pub fn shape_kind(&self) -> ShapeKind {
        self.active_tab()
            .map_or(self.shared.shape_kind, |tab| tab.controller.shape_kind())
    }

    /// Returns the active tab's corner radius or the stored workspace value in pixels.
    pub fn corner_radius(&self) -> f64 {
        self.active_tab().map_or(self.shared.corner_radius, |tab| {
            tab.controller.corner_radius()
        })
    }

    /// Returns the shared shape mode even when there is no active tab.
    pub(crate) fn shape_mode(&self) -> hoshi_controller::ShapeMode {
        self.settings().shape.mode
    }

    /// Applies one settings-only edit, using a scratch controller when no tab is open.
    /// The edit must leave settings intact on error and must not edit the document.
    pub fn edit_tool(
        &mut self,
        edit: impl FnOnce(&mut Controller) -> Result<(), ControllerError>,
    ) -> Result<(), WorkspaceError> {
        self.shared = if let Some(tab) = self.tabs.get_mut(self.active) {
            edit(&mut tab.controller)?;
            Shared::from_controller(&tab.controller)
        } else {
            let mut scratch = Controller::default();
            self.shared.apply(&mut scratch)?;
            edit(&mut scratch)?;
            Shared::from_controller(&scratch)
        };
        Ok(())
    }

    /// Stores validated tool settings after the active tab accepts them.
    pub fn set_settings(&mut self, settings: ToolSettings) -> Result<(), WorkspaceError> {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_settings(settings)?;
        }
        self.shared.settings = settings;
        Ok(())
    }

    /// Stores colors and selection after the active tab accepts them.
    pub fn set_colors(&mut self, colors: ColorState) -> Result<(), WorkspaceError> {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_colors(colors)?;
        }
        self.shared.colors = colors;
        Ok(())
    }

    /// Stores the shape kind after the active tab accepts it.
    pub fn set_shape_kind(&mut self, kind: ShapeKind) -> Result<(), WorkspaceError> {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_shape_kind(kind)?;
        }
        self.shared.shape_kind = kind;
        Ok(())
    }

    /// Selects the adjacent shared shape preset, wrapping at either end.
    pub fn cycle_shape_kind(&mut self, reverse: bool) -> Result<(), WorkspaceError> {
        let kinds = ShapeKind::ALL;
        let current = self.shape_kind();
        let index = kinds
            .iter()
            .position(|&kind| kind == current)
            .ok_or(ControllerError::InvalidInput)?;
        let step = if reverse { kinds.len() - 1 } else { 1 };
        let next = kinds
            .get((index + step) % kinds.len())
            .ok_or(ControllerError::InvalidInput)?;
        self.set_shape_kind(*next)
    }

    /// Rejects out-of-range edits before the controller can cap the radius.
    pub fn set_corner_radius(&mut self, radius: f64) -> Result<(), WorkspaceError> {
        if !(0.0..=1000.0).contains(&radius) {
            return Err(ControllerError::InvalidInput.into());
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.controller.set_corner_radius(radius)?;
        }
        self.shared.corner_radius = radius;
        Ok(())
    }

    pub(super) fn shared_settings(&self) -> Shared {
        self.active_tab()
            .map_or(self.shared, |tab| Shared::from_controller(&tab.controller))
    }
}
