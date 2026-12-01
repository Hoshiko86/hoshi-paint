use crate::geometry::{Frame, Point};
use crate::selection::{CombineMode, Selection, SelectionShape};
use crate::{Document, Error, HistoryLabel};

/// How a new area combines with the current selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionMode {
    /// Discard the previous selection and use the new area.
    Replace,
    /// Include pixels in either the previous selection or the new area.
    Add,
    /// Remove the new area from the previous selection.
    Subtract,
    /// Keep only the intersection.
    Intersect,
    /// Keep only pixels belonging to exactly one of the two areas.
    Invert,
}

impl From<SelectionMode> for CombineMode {
    fn from(mode: SelectionMode) -> Self {
        match mode {
            SelectionMode::Replace => Self::Replace,
            SelectionMode::Add => Self::Union,
            SelectionMode::Subtract => Self::Exclude,
            SelectionMode::Intersect => Self::Intersect,
            SelectionMode::Invert => Self::Xor,
        }
    }
}

/// A selection area in document pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectionArea<'a> {
    /// Axis-aligned rectangle with its origin at the top-left corner.
    Rectangle {
        /// Left edge.
        x: f64,
        /// Top edge.
        y: f64,
        /// Horizontal extent.
        width: f64,
        /// Vertical extent.
        height: f64,
    },
    /// Ellipse inscribed in the specified frame.
    Ellipse(Frame),
    /// Freehand outline, closed implicitly.
    Lasso(&'a [Point]),
}

impl Document {
    /// Combines an area with the current selection in one history step if it changes.
    pub fn select(&mut self, area: SelectionArea<'_>, mode: SelectionMode) -> Result<(), Error> {
        self.editable(self.selected_layer())?;
        let mut coordinates = Vec::new();
        let (shape, label) = match area {
            SelectionArea::Rectangle {
                x,
                y,
                width,
                height,
            } => (
                SelectionShape::Rect {
                    x,
                    y,
                    width,
                    height,
                },
                HistoryLabel::RectangleSelect,
            ),
            SelectionArea::Ellipse(frame) => {
                (SelectionShape::Ellipse(frame), HistoryLabel::EllipseSelect)
            }
            SelectionArea::Lasso(points) => {
                coordinates
                    .try_reserve_exact(points.len())
                    .map_err(|_| Error::MemoryLimit)?;
                coordinates.extend(points.iter().map(|point| (point.x, point.y)));
                (
                    SelectionShape::Lasso(&coordinates),
                    HistoryLabel::LassoSelect,
                )
            }
        };
        self.combine_selection(shape, mode.into(), label)
    }

    /// Selects the whole canvas in one history step if it changes.
    pub fn select_all(&mut self) -> Result<(), Error> {
        self.editable(self.selected_layer())?;
        self.combine_selection(
            self.canvas_selection(),
            CombineMode::Replace,
            HistoryLabel::SelectAll,
        )
    }

    /// Clears the selection in one history step if any area was selected.
    pub fn deselect_all(&mut self) -> Result<(), Error> {
        self.set_selection(None, HistoryLabel::DeselectAll)
    }

    /// Selects the complement within the canvas, or the whole canvas if empty.
    pub fn invert_selection(&mut self) -> Result<(), Error> {
        self.editable(self.selected_layer())?;
        self.combine_selection(
            self.canvas_selection(),
            CombineMode::Xor,
            HistoryLabel::InvertSelection,
        )
    }

    /// Returns whether the committed selection is nonempty.
    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    /// Returns (left, top, right, bottom) bounds with exclusive right and bottom edges.
    pub fn selection_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        self.selection().map(Selection::bounds)
    }

    /// Returns the committed outline, including oppositely wound holes.
    pub fn selection_contours(&self) -> Vec<Vec<Point>> {
        self.selection()
            .into_iter()
            .flat_map(Selection::contours)
            .map(|contour| contour.iter().map(|&(x, y)| Point::new(x, y)).collect())
            .collect()
    }

    fn canvas_selection(&self) -> SelectionShape<'static> {
        SelectionShape::Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(self.width()),
            height: f64::from(self.height()),
        }
    }

    fn combine_selection(
        &mut self,
        shape: SelectionShape<'_>,
        mode: CombineMode,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        let next =
            Selection::combine(self.selection(), shape, mode, (self.width(), self.height()))?;
        self.set_selection(next, label)
    }
}
