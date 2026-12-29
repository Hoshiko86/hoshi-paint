//! Unlimited session timeline. Archived states hold disk references, not RAM pixels.
use crate::{
    Error, State,
    history_store::{HistoryStore, StateRecord},
};
use std::path::{Path, PathBuf};

/// What a history step did. Text for each label lives in the adapter's
/// locale catalogs; the core holds no user-facing strings (#111).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HistoryLabel {
    /// The first row: the oldest state still available, not necessarily the
    /// original document.
    OldestAvailableState,
    AddLayer,
    /// Duplicated a layer above its original.
    DuplicateLayer,
    DeleteLayer,
    RenameLayer,
    LayerProperties,
    ReorderLayer,
    Rectangle,
    Ellipse,
    Brush,
    /// Painted a one-pixel pencil stroke.
    Pencil,
    Eraser,
    Resolution,
    CanvasSize,
    Resize,
    FlipHorizontal,
    FlipVertical,
    RotateClockwise,
    RotateCounterClockwise,
    Rotate180,
    /// Mirrored the active layer left to right.
    FlipLayerHorizontal,
    /// Mirrored the active layer top to bottom.
    FlipLayerVertical,
    /// Rotated the active layer by half a turn.
    RotateLayer180,
    Flatten,
    FlattenForSave,
    /// Selected a rectangle.
    RectangleSelect,
    /// Selected an ellipse.
    EllipseSelect,
    /// Selected a freehand area.
    LassoSelect,
    /// Selected the entire canvas.
    SelectAll,
    /// Cleared the selection.
    DeselectAll,
    /// Selected the canvas complement.
    InvertSelection,
    /// Cleared selected pixels to transparent black.
    EraseSelection,
    /// Replaced selected pixels with a color.
    FillSelection,
    /// Cleared cut pixels to transparent white.
    Cut,
    /// Cropped every layer to the selection.
    CropToSelection,
    /// Lifted or translated floating pixels.
    MovePixels,
    /// Committed the floating pixels to their layer.
    FinishPixels,
    /// Merged a layer into the layer below it.
    MergeLayerDown,
    /// Committed a line or curve.
    LineCurve,
    /// Committed a rounded rectangle.
    RoundedRectangle,
    /// Selected pixels matching a seed color.
    MagicWand,
    /// Inverted the layer colors.
    InvertColors,
    /// Converted the layer to grayscale.
    BlackAndWhite,
    /// Adjusted brightness and contrast.
    BrightnessContrast,
    /// Filled pixels matching a seed color.
    PaintBucket,
    /// Inverted the layer alpha while preserving RGB.
    InvertAlpha,
    /// Placed external pixels as a floating selection.
    Paste,
    /// Placed floating pixels on a newly inserted layer.
    PasteIntoNewLayer,
    /// Applied pasted selection geometry.
    PasteSelection,
    /// Imported an image as a new layer, including any canvas growth.
    ImportFromFile,
    /// Painted pixels from a fixed source offset.
    CloneStamp,
    /// Reduced the number of levels in each RGB channel.
    Posterize,
    /// Applied a sepia tone.
    Sepia,
    /// Applied a Gaussian blur.
    GaussianBlur,
    /// Adjusted hue, saturation and lightness.
    HueSaturation,
    /// Applied an emboss effect.
    Emboss,
    /// Applied a relief effect.
    Relief,
    /// Applied the pixelate effect.
    Pixelate,
    /// Adjusted input and output levels and gamma.
    Levels,
    /// Applied the add noise effect.
    AddNoise,
    /// Applied a motion blur.
    MotionBlur,
    /// Applied the median filter.
    Median,
    /// Applied an outline effect.
    Outline,
    /// Applied the reduce noise effect.
    ReduceNoise,
    /// Applied the sharpen effect.
    Sharpen,
    /// Transformed the selection outline without moving pixels.
    MoveSelection,
    /// Drew a diamond.
    Diamond,
    /// Drew a trapezoid.
    Trapezoid,
    /// Drew a parallelogram.
    Parallelogram,
    /// Drew a triangle.
    Triangle,
    /// Drew a right triangle.
    RightTriangle,
    /// Drew a pentagon.
    Pentagon,
    /// Drew a hexagon.
    Hexagon,
    /// Drew a heptagon.
    Heptagon,
    /// Drew an octagon.
    Octagon,
    /// Drew a three-point star.
    ThreePointStar,
    /// Drew a four-point star.
    FourPointStar,
    /// Drew a five-point star.
    FivePointStar,
    /// Drew a six-point star.
    SixPointStar,
    /// Applied the curves adjustment.
    Curves,
    /// Applied zoom blur.
    ZoomBlur,
    /// Applied radial blur.
    RadialBlur,
    /// Applied square blur.
    SquareBlur,
    /// Applied the fragment effect.
    Fragment,
    /// Applied surface blur.
    SurfaceBlur,
    /// Applied sketch blur.
    SketchBlur,
    /// Applied bokeh blur.
    BokehBlur,
    /// Stretched the layer channels automatically.
    AutoLevel,
    /// Drew a right-pointing arrow.
    Arrow,
    /// Drew a right-pointing arrow with a notched tail.
    NotchedArrow,
    /// Drew a right-pointing pentagonal arrow.
    PentagonArrow,
    /// Drew a right-pointing chevron arrow.
    ChevronArrow,
    /// Drew a gradient.
    Gradient,
    /// Adjusted exposure in photographic stops.
    Exposure,
    /// Adjusted color temperature and tint.
    TemperatureTint,
    /// Adjusted highlights and shadows using local luminance.
    HighlightsShadows,
}

impl HistoryLabel {
    /// Every label, so adapters can prove each one has text.
    pub const ALL: [Self; 96] = [
        Self::OldestAvailableState,
        Self::AddLayer,
        Self::DuplicateLayer,
        Self::DeleteLayer,
        Self::RenameLayer,
        Self::LayerProperties,
        Self::ReorderLayer,
        Self::Rectangle,
        Self::Ellipse,
        Self::Brush,
        Self::Pencil,
        Self::Eraser,
        Self::Resolution,
        Self::CanvasSize,
        Self::Resize,
        Self::FlipHorizontal,
        Self::FlipVertical,
        Self::RotateClockwise,
        Self::RotateCounterClockwise,
        Self::Rotate180,
        Self::FlipLayerHorizontal,
        Self::FlipLayerVertical,
        Self::RotateLayer180,
        Self::Flatten,
        Self::FlattenForSave,
        Self::RectangleSelect,
        Self::EllipseSelect,
        Self::LassoSelect,
        Self::SelectAll,
        Self::DeselectAll,
        Self::InvertSelection,
        Self::EraseSelection,
        Self::FillSelection,
        Self::Cut,
        Self::CropToSelection,
        Self::MovePixels,
        Self::FinishPixels,
        Self::MergeLayerDown,
        Self::LineCurve,
        Self::RoundedRectangle,
        Self::MagicWand,
        Self::InvertColors,
        Self::BlackAndWhite,
        Self::BrightnessContrast,
        Self::PaintBucket,
        Self::InvertAlpha,
        Self::Paste,
        Self::PasteIntoNewLayer,
        Self::PasteSelection,
        Self::ImportFromFile,
        Self::CloneStamp,
        Self::Posterize,
        Self::Sepia,
        Self::GaussianBlur,
        Self::HueSaturation,
        Self::Emboss,
        Self::Relief,
        Self::Pixelate,
        Self::Levels,
        Self::AddNoise,
        Self::MotionBlur,
        Self::Median,
        Self::Outline,
        Self::ReduceNoise,
        Self::Sharpen,
        Self::MoveSelection,
        Self::Diamond,
        Self::Trapezoid,
        Self::Parallelogram,
        Self::Triangle,
        Self::RightTriangle,
        Self::Pentagon,
        Self::Hexagon,
        Self::Heptagon,
        Self::Octagon,
        Self::ThreePointStar,
        Self::FourPointStar,
        Self::FivePointStar,
        Self::SixPointStar,
        Self::Curves,
        Self::ZoomBlur,
        Self::RadialBlur,
        Self::SquareBlur,
        Self::Fragment,
        Self::SurfaceBlur,
        Self::SketchBlur,
        Self::BokehBlur,
        Self::AutoLevel,
        Self::Arrow,
        Self::NotchedArrow,
        Self::PentagonArrow,
        Self::ChevronArrow,
        Self::Gradient,
        Self::Exposure,
        Self::TemperatureTint,
        Self::HighlightsShadows,
    ];
}

struct Entry {
    record: StateRecord,
    label: HistoryLabel,
    selected: usize,
    // The disk record stores keep_original for both copy lifts and pastes.
    pasted: bool,
}

impl Entry {
    fn new(record: StateRecord, label: HistoryLabel, state: &State) -> Self {
        Self {
            record,
            label,
            selected: state.selected,
            pasted: state.floating.as_ref().is_some_and(|f| f.pasted),
        }
    }
}
pub(crate) struct History {
    store: Option<HistoryStore>,
    entries: Vec<Entry>,
    cursor: usize,
    generation: u64,
    structure_generation: u64,
    directory: Option<PathBuf>,
    compact_pending: bool,
}
impl Default for History {
    fn default() -> Self {
        Self {
            store: None,
            entries: Vec::new(),
            cursor: 0,
            generation: 0,
            structure_generation: 0,
            directory: std::env::var_os("HOSHI_HISTORY_DIR").map(PathBuf::from),
            compact_pending: false,
        }
    }
}
impl History {
    #[cfg(test)]
    pub(crate) fn store_mut(&mut self) -> Option<&mut HistoryStore> {
        self.store.as_mut()
    }
    pub fn set_directory(&mut self, path: &Path) -> Result<(), Error> {
        if !self.entries.is_empty() {
            return Err(Error::InvalidHistoryStep);
        }
        self.store = None;
        self.directory = Some(path.to_path_buf());
        Ok(())
    }
    pub fn position(&self) -> usize {
        self.cursor
    }
    pub fn len(&self) -> usize {
        self.entries.len().max(1)
    }
    pub fn redo_len(&self) -> usize {
        self.len() - self.cursor - 1
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn structure_generation(&self) -> u64 {
        self.structure_generation
    }
    pub fn cleanup_pending(&self) -> bool {
        self.compact_pending
    }
    pub fn bytes(&self) -> u64 {
        self.store.as_ref().map_or(0, HistoryStore::bytes)
    }
    pub fn label(&self, index: usize) -> Option<HistoryLabel> {
        if index == 0 {
            Some(HistoryLabel::OldestAvailableState)
        } else {
            self.entries.get(index).map(|e| e.label)
        }
    }
    pub fn checkpoint(
        &mut self,
        before: &State,
        after: &State,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        self.checkpoint_with_finished_pixels(before, None, after, label)
    }

    // Publish both entries only after every state has been archived successfully.
    pub(crate) fn checkpoint_with_finished_pixels(
        &mut self,
        before: &State,
        finished: Option<&State>,
        after: &State,
        label: HistoryLabel,
    ) -> Result<(), Error> {
        let desired = self
            .cursor
            .checked_add(2 + usize::from(finished.is_some()))
            .ok_or(Error::MemoryLimit)?;
        if desired > self.entries.len() {
            self.entries
                .try_reserve(desired - self.entries.len())
                .map_err(|_| Error::MemoryLimit)?;
        }
        let store = match self.store.as_mut() {
            Some(store) => store,
            None => self
                .store
                .insert(HistoryStore::new(self.directory.as_deref())?),
        };
        let capture_before = self.entries.is_empty();
        let records = match (capture_before, finished) {
            (true, Some(finished)) => store.archive_many(&[before, finished, after])?,
            (false, Some(finished)) => store.archive_many(&[finished, after])?,
            (true, None) => store.archive_many(&[before, after])?,
            (false, None) => store.archive_many(&[after])?,
        };
        let finished_entry = finished
            .map(|state| {
                let record = records
                    .iter()
                    .rev()
                    .nth(1)
                    .copied()
                    .ok_or(Error::HistoryIo)?;
                Ok::<_, Error>(Entry::new(record, HistoryLabel::FinishPixels, state))
            })
            .transpose()?;
        let (Some(&first), Some(&after_record)) = (records.first(), records.last()) else {
            return Err(Error::HistoryIo);
        };
        let branched = self.redo_len() > 0;
        if self.entries.is_empty() {
            self.entries.push(Entry::new(
                first,
                HistoryLabel::OldestAvailableState,
                before,
            ))
        } else {
            // Layer selection is navigation metadata, not an image edit.
            self.entries[self.cursor].selected = before.selected;
        }
        if branched {
            self.structure_generation = self.structure_generation.wrapping_add(1);
        }
        self.entries.truncate(self.cursor + 1);
        if let Some(entry) = finished_entry {
            self.entries.push(entry);
        }
        self.entries.push(Entry::new(after_record, label, after));
        let added = 1 + usize::from(finished.is_some());
        self.cursor += added;
        self.generation = self.generation.wrapping_add(added as u64);
        // Disk reclamation is best-effort after the new edit is safely archived.
        // A cleanup failure cannot erase an edit or any reachable history state.
        if branched || self.compact_pending {
            self.compact_pending = !self.compact()
        }
        Ok(())
    }
    pub fn navigate(&mut self, current: &State, target: usize) -> Result<Option<State>, Error> {
        if target >= self.len() {
            return Err(Error::InvalidHistoryStep);
        }
        if target == self.cursor {
            return Ok(None);
        }
        let store = self.store.as_mut().ok_or(Error::InvalidHistoryStep)?;
        // Selection overrides stay in the small session descriptor. Undo/Redo
        // never need disk writes, including after changing the selected layer.
        // Read first so failures leave both descriptors and the cursor intact.
        let mut state = store.restore(self.entries[target].record)?;
        if self.entries[target].selected >= state.layers.len() {
            return Err(Error::HistoryCorrupt);
        }
        if self.entries[target].pasted {
            let floating = state
                .floating
                .as_mut()
                .and_then(std::sync::Arc::get_mut)
                .ok_or(Error::HistoryCorrupt)?;
            floating.pasted = true;
        }
        state.selected = self.entries[target].selected;
        self.entries[self.cursor].selected = current.selected;
        self.cursor = target;
        self.generation = self.generation.wrapping_add(1);
        Ok(Some(state))
    }
    fn compact(&mut self) -> bool {
        let mut records = Vec::new();
        if records.try_reserve_exact(self.entries.len()).is_err() {
            return false;
        }
        records.extend(self.entries.iter().map(|e| e.record));
        let Some(store) = &mut self.store else {
            return true;
        };
        if store.compact(&mut records).is_err() {
            return false;
        }
        for (entry, record) in self.entries.iter_mut().zip(records) {
            entry.record = record
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::HistoryLabel;
    use std::collections::HashSet;

    fn position(label: HistoryLabel) -> usize {
        match label {
            HistoryLabel::OldestAvailableState => 0,
            HistoryLabel::AddLayer => 1,
            HistoryLabel::DuplicateLayer => 2,
            HistoryLabel::DeleteLayer => 3,
            HistoryLabel::RenameLayer => 4,
            HistoryLabel::LayerProperties => 5,
            HistoryLabel::ReorderLayer => 6,
            HistoryLabel::Rectangle => 7,
            HistoryLabel::Ellipse => 8,
            HistoryLabel::Brush => 9,
            HistoryLabel::Pencil => 10,
            HistoryLabel::Eraser => 11,
            HistoryLabel::Resolution => 12,
            HistoryLabel::CanvasSize => 13,
            HistoryLabel::Resize => 14,
            HistoryLabel::FlipHorizontal => 15,
            HistoryLabel::FlipVertical => 16,
            HistoryLabel::RotateClockwise => 17,
            HistoryLabel::RotateCounterClockwise => 18,
            HistoryLabel::Rotate180 => 19,
            HistoryLabel::FlipLayerHorizontal => 20,
            HistoryLabel::FlipLayerVertical => 21,
            HistoryLabel::RotateLayer180 => 22,
            HistoryLabel::Flatten => 23,
            HistoryLabel::FlattenForSave => 24,
            HistoryLabel::RectangleSelect => 25,
            HistoryLabel::EllipseSelect => 26,
            HistoryLabel::LassoSelect => 27,
            HistoryLabel::SelectAll => 28,
            HistoryLabel::DeselectAll => 29,
            HistoryLabel::InvertSelection => 30,
            HistoryLabel::EraseSelection => 31,
            HistoryLabel::FillSelection => 32,
            HistoryLabel::Cut => 33,
            HistoryLabel::CropToSelection => 34,
            HistoryLabel::MovePixels => 35,
            HistoryLabel::FinishPixels => 36,
            HistoryLabel::MergeLayerDown => 37,
            HistoryLabel::LineCurve => 38,
            HistoryLabel::RoundedRectangle => 39,
            HistoryLabel::MagicWand => 40,
            HistoryLabel::InvertColors => 41,
            HistoryLabel::BlackAndWhite => 42,
            HistoryLabel::BrightnessContrast => 43,
            HistoryLabel::PaintBucket => 44,
            HistoryLabel::InvertAlpha => 45,
            HistoryLabel::Paste => 46,
            HistoryLabel::PasteIntoNewLayer => 47,
            HistoryLabel::PasteSelection => 48,
            HistoryLabel::ImportFromFile => 49,
            HistoryLabel::CloneStamp => 50,
            HistoryLabel::Posterize => 51,
            HistoryLabel::Sepia => 52,
            HistoryLabel::GaussianBlur => 53,
            HistoryLabel::HueSaturation => 54,
            HistoryLabel::Emboss => 55,
            HistoryLabel::Relief => 56,
            HistoryLabel::Pixelate => 57,
            HistoryLabel::Levels => 58,
            HistoryLabel::AddNoise => 59,
            HistoryLabel::MotionBlur => 60,
            HistoryLabel::Median => 61,
            HistoryLabel::Outline => 62,
            HistoryLabel::ReduceNoise => 63,
            HistoryLabel::Sharpen => 64,
            HistoryLabel::MoveSelection => 65,
            HistoryLabel::Diamond => 66,
            HistoryLabel::Trapezoid => 67,
            HistoryLabel::Parallelogram => 68,
            HistoryLabel::Triangle => 69,
            HistoryLabel::RightTriangle => 70,
            HistoryLabel::Pentagon => 71,
            HistoryLabel::Hexagon => 72,
            HistoryLabel::Heptagon => 73,
            HistoryLabel::Octagon => 74,
            HistoryLabel::ThreePointStar => 75,
            HistoryLabel::FourPointStar => 76,
            HistoryLabel::FivePointStar => 77,
            HistoryLabel::SixPointStar => 78,
            HistoryLabel::Curves => 79,
            HistoryLabel::ZoomBlur => 80,
            HistoryLabel::RadialBlur => 81,
            HistoryLabel::SquareBlur => 82,
            HistoryLabel::Fragment => 83,
            HistoryLabel::SurfaceBlur => 84,
            HistoryLabel::SketchBlur => 85,
            HistoryLabel::BokehBlur => 86,
            HistoryLabel::AutoLevel => 87,
            HistoryLabel::Arrow => 88,
            HistoryLabel::NotchedArrow => 89,
            HistoryLabel::PentagonArrow => 90,
            HistoryLabel::ChevronArrow => 91,
            HistoryLabel::Gradient => 92,
            HistoryLabel::Exposure => 93,
            HistoryLabel::TemperatureTint => 94,
            HistoryLabel::HighlightsShadows => 95,
        }
    }

    #[test]
    fn all_lists_each_history_label_once() {
        for label in HistoryLabel::ALL {
            assert_eq!(HistoryLabel::ALL[position(label)], label);
        }
        let distinct: HashSet<_> = HistoryLabel::ALL.into_iter().collect();
        assert_eq!(distinct.len(), HistoryLabel::ALL.len());
    }
}
