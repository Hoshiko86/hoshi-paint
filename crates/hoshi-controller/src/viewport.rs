//! Shared camera coordinates and canvas navigation, independent of native DPI APIs.
use super::{Controller, ControllerError, MAX_VIEW_OFFSET};

const MIN_ZOOM: f64 = 1.0 / 4096.0;
const MAX_ZOOM: f64 = 64.0;

// Below 1%, halve each preset until the viewport minimum.
const ZOOM_STEPS: &[f64] = &[
    MIN_ZOOM,
    0.01 / 32.,
    0.01 / 16.,
    0.01 / 8.,
    0.01 / 4.,
    0.01 / 2.,
    0.01,
    0.02,
    0.03,
    0.04,
    0.05,
    0.06,
    0.08,
    0.12,
    0.16,
    0.20,
    0.25,
    0.33,
    0.50,
    0.67,
    1.,
    1.5,
    2.,
    3.,
    4.,
    5.,
    6.,
    8.,
    10.,
    12.,
    14.,
    16.,
    20.,
    24.,
    28.,
    32.,
    40.,
    48.,
    56.,
    MAX_ZOOM,
];

/// Placement of an image corner within the logical canvas view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAnchor {
    /// Align the top-left corners.
    TopLeft,
    /// Align the bottom-right corners.
    BottomRight,
    /// Center the image's top-left corner.
    TopLeftToCenter,
    /// Center the image's bottom-right corner.
    BottomRightToCenter,
}

/// Direction of a single step between zoom presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomStep {
    /// Select the next larger scale.
    In,
    /// Select the next smaller scale.
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub zoom: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

impl Viewport {
    /// Apply a logical-pixel offset only when both resulting coordinates are valid.
    pub(crate) fn pan_by(&mut self, dx: f64, dy: f64) -> Result<(), ControllerError> {
        self.set_offset(self.offset_x + dx, self.offset_y + dy)
    }

    fn set_offset(&mut self, x: f64, y: f64) -> Result<(), ControllerError> {
        if !x.is_finite()
            || !y.is_finite()
            || x.abs() > MAX_VIEW_OFFSET
            || y.abs() > MAX_VIEW_OFFSET
        {
            return Err(ControllerError::InvalidInput);
        }
        self.offset_x = x;
        self.offset_y = y;
        Ok(())
    }

    pub fn to_document(self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.offset_x) / self.zoom,
            (y - self.offset_y) / self.zoom,
        )
    }

    pub fn to_logical(self, x: f64, y: f64) -> (f64, f64) {
        (x * self.zoom + self.offset_x, y * self.zoom + self.offset_y)
    }

    /// For adapters receiving physical pixels. Slint pointer positions are
    /// already logical, so Slint adapters must not apply this conversion again.
    pub fn physical_to_document(self, x: f64, y: f64, scale_factor: f64) -> Option<(f64, f64)> {
        if !x.is_finite() || !y.is_finite() || !scale_factor.is_finite() || scale_factor <= 0.0 {
            return None;
        }
        let point = self.to_document(x / scale_factor, y / scale_factor);
        (point.0.is_finite() && point.1.is_finite()).then_some(point)
    }
}

impl Controller {
    /// Center the document at the current zoom within a logical viewport.
    pub fn center_viewport(&mut self, width: f64, height: f64) -> Result<(), ControllerError> {
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            return Err(ControllerError::InvalidInput);
        }
        let x = (width - f64::from(self.document.width()) * self.viewport.zoom) / 2.;
        let y = (height - f64::from(self.document.height()) * self.viewport.zoom) / 2.;
        if x.abs() > MAX_VIEW_OFFSET || y.abs() > MAX_VIEW_OFFSET {
            return Err(ControllerError::InvalidInput);
        }
        self.viewport.offset_x = x;
        self.viewport.offset_y = y;
        Ok(())
    }

    pub fn pan(&mut self, dx: f64, dy: f64) -> Result<(), ControllerError> {
        self.viewport.pan_by(dx, dy)
    }

    /// Place an image corner at the current zoom, leaving invalid moves unapplied.
    pub fn scroll_to(
        &mut self,
        anchor: ScrollAnchor,
        view_width: f64,
        view_height: f64,
    ) -> Result<(), ControllerError> {
        if !view_width.is_finite()
            || !view_height.is_finite()
            || view_width <= 0.
            || view_height <= 0.
        {
            return Err(ControllerError::InvalidInput);
        }
        let width = f64::from(self.document.width()) * self.viewport.zoom;
        let height = f64::from(self.document.height()) * self.viewport.zoom;
        let (x, y) = match anchor {
            ScrollAnchor::TopLeft => (0., 0.),
            ScrollAnchor::BottomRight => (view_width - width, view_height - height),
            ScrollAnchor::TopLeftToCenter => (view_width / 2., view_height / 2.),
            ScrollAnchor::BottomRightToCenter => {
                (view_width / 2. - width, view_height / 2. - height)
            }
        };
        self.viewport.set_offset(x, y)
    }

    /// Keeps the document coordinate beneath a logical pointer fixed.
    pub fn zoom_at(&mut self, x: f64, y: f64, factor: f64) -> Result<(), ControllerError> {
        if !factor.is_finite() || factor <= 0.0 {
            return Err(ControllerError::InvalidInput);
        }
        self.set_zoom_at(
            x,
            y,
            (self.viewport.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM),
        )
    }

    /// Move one preset in the given direction, keeping the logical anchor fixed.
    pub fn zoom_step_at(
        &mut self,
        x: f64,
        y: f64,
        direction: ZoomStep,
    ) -> Result<(), ControllerError> {
        let current = self.viewport.zoom;
        let mut steps = ZOOM_STEPS.iter().copied();
        let zoom = match direction {
            ZoomStep::In => steps.find(|&step| step > current),
            ZoomStep::Out => steps.rfind(|&step| step < current),
        };
        self.set_zoom_at(x, y, zoom.unwrap_or(current))
    }

    fn set_zoom_at(&mut self, x: f64, y: f64, zoom: f64) -> Result<(), ControllerError> {
        let anchor = self.document_point(x, y)?;
        if zoom == self.viewport.zoom {
            return Ok(());
        }
        let next = Viewport {
            zoom,
            offset_x: x - anchor.0 * zoom,
            offset_y: y - anchor.1 * zoom,
        };
        if !next.offset_x.is_finite()
            || !next.offset_y.is_finite()
            || next.offset_x.abs() > MAX_VIEW_OFFSET
            || next.offset_y.abs() > MAX_VIEW_OFFSET
        {
            return Err(ControllerError::InvalidInput);
        }
        self.viewport = next;
        Ok(())
    }

    /// Fit the image with a workspace margin without enlarging it above 100%.
    pub fn fit_viewport(&mut self, width: f64, height: f64) -> Result<(), ControllerError> {
        let bounds = (0, 0, self.document.width(), self.document.height());
        self.fit_bounds(width, height, bounds, 1.)
    }

    /// Fit and center the selection, falling back to fitting the image when empty.
    pub fn zoom_to_selection(&mut self, width: f64, height: f64) -> Result<(), ControllerError> {
        let Some(bounds) = self.selection_bounds() else {
            return self.fit_viewport(width, height);
        };
        self.fit_bounds(width, height, bounds, MAX_ZOOM)
    }

    fn fit_bounds(
        &mut self,
        width: f64,
        height: f64,
        (left, top, right, bottom): (u32, u32, u32, u32),
        max_zoom: f64,
    ) -> Result<(), ControllerError> {
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            return Err(ControllerError::InvalidInput);
        }
        let margin = 16.0_f64.min(width / 4.).min(height / 4.);
        let zoom = ((width - margin * 2.) / f64::from(right - left))
            .min((height - margin * 2.) / f64::from(bottom - top))
            .clamp(MIN_ZOOM, max_zoom);
        let x = (width - (f64::from(left) + f64::from(right)) * zoom) / 2.;
        let y = (height - (f64::from(top) + f64::from(bottom)) * zoom) / 2.;
        self.viewport.set_offset(x, y)?;
        self.viewport.zoom = zoom;
        Ok(())
    }

    pub fn reset_view(&mut self) {
        self.viewport = Viewport::default();
    }
}
