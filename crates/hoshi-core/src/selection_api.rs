use std::sync::Arc;

use crate::flood::{self, FloodMode, Tolerance, ToleranceAlpha};
use crate::geometry::{Frame, Point};
use crate::selection::{CombineMode, Selection, SelectionShape};
use crate::{Document, Error, HistoryLabel};

/// Source of the seed and candidate colors for a flood selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloodSampling {
    /// Raw pixels of the selected layer.
    Layer,
    /// Composite of visible layers without previews.
    Image,
}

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

impl SelectionArea<'_> {
    fn shape_and_label(
        self,
        coordinates: &mut Vec<(f64, f64)>,
    ) -> Result<(SelectionShape<'_>, HistoryLabel), Error> {
        Ok(match self {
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
                    SelectionShape::Lasso(coordinates),
                    HistoryLabel::LassoSelect,
                )
            }
        })
    }
}

impl Document {
    /// Returns the committed selection, if any.
    pub(crate) fn selection(&self) -> Option<&Selection> {
        self.state.selection.as_deref()
    }

    /// Replaces the committed selection in one history step when it changes.
    pub(crate) fn set_selection(
        &mut self,
        next: Option<Selection>,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        self.editable(self.state.selected)?;
        if next
            .as_ref()
            .is_some_and(|selection| selection.canvas() != (self.width(), self.height()))
        {
            return Err(Error::InvalidShape);
        }
        if next.as_ref() == self.selection() {
            return Ok(());
        }
        self.finish_pixels()?;
        let before = self.state.clone();
        self.state.selection = next.map(Arc::new);
        self.checkpoint(before, label)
    }

    /// Combines an area with the current selection in one history step if it changes.
    pub fn select(&mut self, area: SelectionArea<'_>, mode: SelectionMode) -> Result<(), Error> {
        self.editable(self.selected_layer())?;
        let mut coordinates = Vec::new();
        let (shape, label) = area.shape_and_label(&mut coordinates)?;
        self.combine_selection(shape, mode.into(), label)
    }

    /// Combines pixels matching the seed with the selection in one history step
    /// if it changes. An out-of-canvas seed leaves the selection untouched.
    pub fn select_flood(
        &mut self,
        seed: (u32, u32),
        tolerance: Tolerance,
        mode: FloodMode,
        alpha: ToleranceAlpha,
        sampling: FloodSampling,
        combine: SelectionMode,
    ) -> Result<(), flood::Error> {
        self.editable(self.selected_layer())?;
        let layer = self
            .layers()
            .get(self.selected_layer())
            .ok_or(Error::InvalidLayer)?;
        let image = self.sampler(false);
        let sample = |x, y| match sampling {
            FloodSampling::Layer => layer.pixels.get(x, y),
            FloodSampling::Image => image.pixel(x, y),
        };
        let mask = flood::flood_mask(
            sample,
            self.width(),
            self.height(),
            seed,
            tolerance,
            mode,
            alpha,
        )?;
        let traced = flood::trace(&mask)?;
        drop(mask);
        self.combine_selection(
            SelectionShape::Traced(&traced),
            combine.into(),
            HistoryLabel::MagicWand,
        )?;
        Ok(())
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

    /// Returns the combined outline without changing the selection or history.
    pub fn preview_selection_contours(
        &self,
        area: SelectionArea<'_>,
        mode: SelectionMode,
    ) -> Result<Vec<Vec<Point>>, Error> {
        let mut coordinates = Vec::new();
        let (shape, _) = area.shape_and_label(&mut coordinates)?;
        let next = Selection::combine(
            self.selection(),
            shape,
            mode.into(),
            (self.width(), self.height()),
        )?;
        Ok(next
            .iter()
            .flat_map(Selection::contours)
            .map(|contour| contour.iter().map(|&(x, y)| Point::new(x, y)).collect())
            .collect())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Anchor, BrushTip, Color, ImageTransform, Resampling, Shape, ShapeKind, ShapeStyle,
        StrokeBlend, StrokeStyle, configure_memory_budget, memory_usage,
    };

    fn rectangle() -> SelectionShape<'static> {
        SelectionShape::Rect {
            x: 2.,
            y: 1.,
            width: 8.,
            height: 5.,
        }
    }

    fn selection(document: &Document, shape: SelectionShape<'_>) -> Selection {
        Selection::combine(
            None,
            shape,
            CombineMode::Replace,
            (document.width(), document.height()),
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn undo_redo_and_history_jump_restore_exact_contours() {
        let mut document = Document::new(24, 20).unwrap();
        let ellipse = SelectionShape::Ellipse(Frame {
            center: Point::new(10., 8.),
            width: 13.,
            height: 4.,
            angle_degrees: 42.,
            flip_horizontal: false,
            flip_vertical: false,
        });
        for shape in [rectangle(), ellipse, ellipse] {
            document
                .set_selection(Some(selection(&document, shape)), HistoryLabel::Rectangle)
                .unwrap();
        }
        assert_eq!(document.undo_len(), 2);
        assert!(document.undo().unwrap());
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
        assert!(document.undo().unwrap());
        assert_eq!(document.selection(), None);
        assert!(document.redo().unwrap());
        assert!(document.redo().unwrap());
        assert_eq!(document.selection(), Some(&selection(&document, ellipse)));
        assert!(document.go_to_history_step(1).unwrap());
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
    }

    #[test]
    fn geometry_edits_clear_selection_and_undo_brings_it_back() {
        let mut document = Document::new(24, 20).unwrap();
        document
            .set_selection(
                Some(selection(&document, rectangle())),
                HistoryLabel::Rectangle,
            )
            .unwrap();
        let anchor = Anchor { column: 1, row: 1 };
        type GeometryEdit = fn(&mut Document) -> Result<(), Error>;
        let edits: [GeometryEdit; 7] = [
            |doc: &mut Document| doc.resize_image(28, 16, 96., Resampling::Nearest),
            |doc| doc.resize_canvas(28, 16, Anchor { column: 1, row: 1 }, Color::TRANSPARENT),
            |doc| doc.transform_image(ImageTransform::FlipHorizontal),
            |doc| doc.transform_image(ImageTransform::FlipVertical),
            |doc| doc.transform_image(ImageTransform::RotateClockwise),
            |doc| doc.transform_image(ImageTransform::RotateCounterClockwise),
            |doc| doc.transform_image(ImageTransform::Rotate180),
        ];
        for edit in edits {
            edit(&mut document).unwrap();
            assert_eq!(document.selection(), None);
            assert!(document.undo().unwrap());
            assert_eq!(
                document.selection(),
                Some(&selection(&document, rectangle()))
            );
            assert_eq!((document.width(), document.height()), (24, 20));
        }
        document
            .resize_canvas(24, 20, anchor, Color::TRANSPARENT)
            .unwrap();
        assert_eq!(document.selection(), None);
    }

    #[test]
    fn live_shape_and_stroke_reject_selection_changes() {
        let mut document = Document::new(24, 20).unwrap();
        document
            .set_selection(
                Some(selection(&document, rectangle())),
                HistoryLabel::Rectangle,
            )
            .unwrap();
        document
            .begin_shape(Shape::new(
                ShapeKind::Rectangle,
                0,
                0,
                2,
                2,
                ShapeStyle::Fill(Color::rgba(0, 0, 0, 255)),
            ))
            .unwrap();
        assert_eq!(
            document.set_selection(None, HistoryLabel::Rectangle),
            Err(Error::ActiveShape)
        );
        document.cancel_shape();
        document
            .begin_stroke(
                StrokeStyle {
                    tip: BrushTip::DEFAULT,
                    blend: StrokeBlend::Erase,
                },
                Point::new(2., 2.),
            )
            .unwrap();
        assert_eq!(
            document.set_selection(None, HistoryLabel::Rectangle),
            Err(Error::ActiveStroke)
        );
        assert_eq!(
            document.selection(),
            Some(&selection(&document, rectangle()))
        );
        assert_eq!(document.undo_len(), 1);
    }

    #[test]
    fn selection_manifest_budget_failure_rolls_back_the_edit() {
        const CHILD: &str = "HOSHI_SELECTION_MANIFEST_BUDGET_TEST";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "selection_api::tests::selection_manifest_budget_failure_rolls_back_the_edit",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return;
        }
        let mut document = Document::new(24, 20).unwrap();
        let next = selection(&document, rectangle());
        configure_memory_budget(memory_usage() + 16).unwrap();
        assert_eq!(
            document.set_selection(Some(next), HistoryLabel::Rectangle),
            Err(Error::MemoryLimit)
        );
        assert_eq!(document.selection(), None);
        assert_eq!(document.undo_len(), 0);
    }
}
