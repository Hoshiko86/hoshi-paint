use crate::{Controller, ControllerError};
use hoshi_core::geometry::Point;
use hoshi_core::{Error, SelectionArea, SelectionMode};

fn validate_area(area: SelectionArea<'_>) -> Result<(), Error> {
    let finite = |point: &Point| point.x.is_finite() && point.y.is_finite();
    let valid = match area {
        SelectionArea::Rectangle {
            x,
            y,
            width,
            height,
        } => {
            width >= 0.0
                && height >= 0.0
                && [x, y, x + width, y + height]
                    .into_iter()
                    .all(f64::is_finite)
        }
        SelectionArea::Ellipse(frame) => {
            frame.width >= 0.0
                && frame.height >= 0.0
                && [
                    frame.center.x,
                    frame.center.y,
                    frame.width,
                    frame.height,
                    frame.angle_degrees,
                ]
                .into_iter()
                .all(f64::is_finite)
        }
        SelectionArea::Lasso(points) => points.iter().all(finite),
        SelectionArea::Polygons(polygons) => {
            let limit = SelectionArea::MAX_POLYGON_COORDINATE;
            !polygons.is_empty()
                && polygons.iter().all(|points| {
                    points.len() >= 3
                        && points
                            .iter()
                            .all(|point| point.x.abs() <= limit && point.y.abs() <= limit)
                })
        }
    };
    if !valid {
        return Err(Error::InvalidShape);
    }
    Ok(())
}

impl Controller {
    /// Validates the area and commits a live edit before applying the selection.
    pub fn select(
        &mut self,
        area: SelectionArea<'_>,
        mode: SelectionMode,
    ) -> Result<(), ControllerError> {
        validate_area(area)?;
        self.finish_edit()?;
        Ok(self.document.select(area, mode)?)
    }

    /// Commits a live edit before combining valid pasted outlines with the selection.
    pub fn paste_selection(
        &mut self,
        polygons: &[Vec<Point>],
        mode: SelectionMode,
    ) -> Result<(), ControllerError> {
        self.select(SelectionArea::Polygons(polygons), mode)
    }

    /// Returns the committed selection outlines, including oppositely wound holes.
    pub fn selection_polygons(&self) -> Vec<Vec<Point>> {
        self.document.selection_contours()
    }

    /// Commits a live edit, then selects the whole canvas.
    pub fn select_all(&mut self) -> Result<(), ControllerError> {
        self.finish_edit()?;
        Ok(self.document.select_all()?)
    }

    /// Commits a live edit, then clears the selection.
    pub fn deselect_all(&mut self) -> Result<(), ControllerError> {
        self.finish_edit()?;
        Ok(self.document.deselect_all()?)
    }

    /// Commits a live edit, then selects the complement within the canvas.
    pub fn invert_selection(&mut self) -> Result<(), ControllerError> {
        self.finish_edit()?;
        Ok(self.document.invert_selection()?)
    }

    /// Commits a live edit, then erases the selection and deselects.
    pub fn erase_selection(&mut self) -> Result<(), ControllerError> {
        self.finish_edit()?;
        if self.has_selection() {
            self.document.erase_selection()?;
        }
        Ok(())
    }

    /// Commits a live edit, then fills the selection with Primary and keeps it selected.
    pub fn fill_selection(&mut self) -> Result<(), ControllerError> {
        self.finish_edit()?;
        if self.has_selection() {
            self.document.fill_selection(self.primary_color())?;
        }
        Ok(())
    }

    /// Commits a live edit, then crops all layers to the selection and deselects.
    pub fn crop_to_selection(&mut self) -> Result<(), ControllerError> {
        self.finish_edit()?;
        self.document.crop_to_selection()?;
        Ok(())
    }

    /// Returns whether the committed selection is nonempty.
    pub fn has_selection(&self) -> bool {
        self.document.has_selection()
    }

    /// Returns (left, top, right, bottom) bounds with exclusive right and bottom edges.
    pub fn selection_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        self.document.selection_bounds()
    }

    /// Returns the live combined outline during a drag, or the committed outline.
    pub fn selection_contours(&self) -> Vec<Vec<Point>> {
        self.rectangle_select_gesture()
            .and_then(|tool| tool.contours(&self.document))
            .unwrap_or_else(|| self.document.selection_contours())
    }
}
