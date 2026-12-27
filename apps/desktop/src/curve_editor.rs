//! Point gestures and the projection of the Curves schema into the graph.
use crate::{
    AppWindow, CurveHandle, EffectDialogState, EffectParamRow, SharedController, effect_dialog,
};
use hoshi_core::{convert::channel_u8, effects::CurvePoints};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::fmt::Write;

fn press(curve: CurvePoints, x: u8, y: u8, right: bool) -> Option<(CurvePoints, Option<usize>)> {
    let points = curve.points();
    let hit = points
        .iter()
        .enumerate()
        .filter(|(_, (px, py))| px.abs_diff(x) <= 6 && py.abs_diff(y) <= 6)
        .min_by_key(|(_, (px, py))| px.abs_diff(x).pow(2) + py.abs_diff(y).pow(2))
        .map(|(index, _)| index);
    if right {
        let index = hit?;
        if index == 0 || index + 1 == points.len() {
            return None;
        }
        let mut remaining = points.to_vec();
        remaining.remove(index);
        return Some((CurvePoints::new(&remaining).ok()?, None));
    }
    if let Some(index) = hit {
        return Some((curve, Some(index)));
    }
    let index = points.binary_search_by_key(&x, |p| p.0).err()?;
    let mut added = points.to_vec();
    added.insert(index, (x, y));
    Some((CurvePoints::new(&added).ok()?, Some(index)))
}

fn drag(curve: CurvePoints, index: usize, x: i32, y: i32) -> Option<CurvePoints> {
    let mut points = curve.points().to_vec();
    let mut input = points.get(index)?.0;
    if let (Some(left), Some(right)) = (points.get(index.wrapping_sub(1)), points.get(index + 1)) {
        input = channel_u8(x).clamp(left.0 + 1, right.0 - 1);
    }
    *points.get_mut(index)? = (input, channel_u8(y));
    CurvePoints::new(&points).ok()
}

/// Stores both the draggable knots and the unrounded rendering path for a row.
pub(super) fn set_points(row: &mut EffectParamRow, curve: CurvePoints) {
    row.points = ModelRc::new(VecModel::from(
        curve
            .points()
            .iter()
            .map(|&(x, y)| CurveHandle {
                x: x.into(),
                y: y.into(),
            })
            .collect::<Vec<_>>(),
    ));
    let mut commands = String::new();
    for (x, y) in curve.outputs().into_iter().enumerate() {
        let op = if x == 0 { 'M' } else { 'L' };
        let _ = write!(commands, "{op}{x} {}", 255. - y);
    }
    row.commands = commands.into();
}

/// Validates the row's control points before using them for preview or gestures.
pub(super) fn points(row: &EffectParamRow) -> Option<CurvePoints> {
    let pairs = row
        .points
        .iter()
        .map(|p| Some((u8::try_from(p.x).ok()?, u8::try_from(p.y).ok()?)))
        .collect::<Option<Vec<_>>>()?;
    CurvePoints::new(&pairs).ok()
}

// Schema order is mode, luminosity, red, green, blue.
fn targets(rows: &[EffectParamRow]) -> impl Iterator<Item = usize> + '_ {
    let rgb = rows.first().is_some_and(|mode| mode.value != 0.);
    rows.iter()
        .enumerate()
        .skip(1)
        .filter_map(move |(index, row)| {
            (if rgb {
                index >= 2 && row.ticked
            } else {
                index == 1
            })
            .then_some(index)
        })
}

fn copy_curve(rows: &mut [EffectParamRow], curve: CurvePoints) -> Vec<usize> {
    let indices: Vec<_> = targets(rows).collect();
    for &index in &indices {
        if let Some(row) = rows.get_mut(index) {
            set_points(row, curve);
        }
    }
    indices
}

/// Ends any drag and selects the handles for the current mode and checked channels.
pub(super) fn refresh(dialog: &EffectDialogState<'_>) {
    dialog.set_drag_index(-1);
    if dialog.get_has_curves() {
        let rows: Vec<_> = dialog.get_rows().iter().collect();
        let handles = targets(&rows)
            .next()
            .and_then(|i| rows.get(i))
            .map(|r| r.points.clone());
        dialog.set_curve_handles(handles.unwrap_or_default());
    }
}

enum Gesture {
    Press { right: bool },
    Move,
}

fn gesture(ui: &AppWindow, state: &SharedController, x: i32, y: i32, event: Gesture) {
    let dialog = ui.global::<EffectDialogState>();
    if !dialog.get_open_dialog() || !dialog.get_has_curves() {
        return;
    }
    let model = dialog.get_rows();
    let mut rows: Vec<_> = model.iter().collect();
    let Some(index) = targets(&rows).next() else {
        return;
    };
    let Some(current) = rows.get(index).and_then(points) else {
        return;
    };
    let (curve, dragging) = if let Gesture::Press { right } = event {
        dialog.set_drag_index(-1);
        let Some(result) = press(current, channel_u8(x), channel_u8(y), right) else {
            return;
        };
        result
    } else {
        let Ok(index) = usize::try_from(dialog.get_drag_index()) else {
            return;
        };
        let Some(curve) = drag(current, index, x, y) else {
            return;
        };
        (curve, Some(index))
    };
    if curve != current {
        let changed = copy_curve(&mut rows, curve);
        if !effect_dialog::preview(ui, state, &mut rows) {
            return;
        }
        for (i, row) in rows.into_iter().enumerate() {
            if changed.contains(&i) {
                model.set_row_data(i, row);
            }
        }
        refresh(&dialog);
    }
    dialog.set_drag_index(dragging.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
}

/// Routes graph input through the same preview transaction as scalar parameters.
pub(super) fn bind(ui: &AppWindow, state: SharedController) {
    let dialog = ui.global::<EffectDialogState>();
    let (weak, controller) = (ui.as_weak(), state.clone());
    dialog.on_curve_press(move |x, y, right| {
        if let Some(ui) = weak.upgrade() {
            gesture(&ui, &controller, x, y, Gesture::Press { right });
        }
    });
    let weak = ui.as_weak();
    dialog.on_curve_move(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            gesture(&ui, &state, x, y, Gesture::Move);
        }
    });
    let weak = ui.as_weak();
    dialog.on_curve_release(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<EffectDialogState>().set_drag_index(-1);
        }
    });
    let weak = ui.as_weak();
    dialog.on_curve_channel(move |index, ticked| {
        let Some(ui) = weak.upgrade() else { return };
        let dialog = ui.global::<EffectDialogState>();
        if !dialog.get_open_dialog() || !dialog.get_has_curves() || !(0..3).contains(&index) {
            return;
        }
        let Ok(row_index) = usize::try_from(index + 2) else {
            return;
        };
        let rows = dialog.get_rows();
        if let Some(mut row) = rows.row_data(row_index) {
            row.ticked = ticked;
            rows.set_row_data(row_index, row);
            refresh(&dialog);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: CurvePoints = CurvePoints::IDENTITY;

    #[test]
    fn press_adds_or_selects_a_handle_and_rejects_duplicate_inputs() {
        let (curve, index) = press(LINE, 128, 150, false).unwrap();
        assert_eq!(index, Some(1));
        assert_eq!(curve.points(), &[(0, 0), (128, 150), (255, 255)]);
        assert_eq!(press(curve, 134, 144, false), Some((curve, index)));
        assert_eq!(press(curve, 128, 157, false), None);
        let (curve, index) = press(curve, 50, 90, false).unwrap();
        assert_eq!(index, Some(1));
        assert_eq!(curve.points()[2], (128, 150));
    }

    #[test]
    fn drag_stays_between_neighbors_and_within_output_range() {
        let curve =
            CurvePoints::new(&[(0, 0), (40, 90), (90, 100), (120, 120), (255, 255)]).unwrap();
        assert_eq!(drag(curve, 2, -5, 300).unwrap().points()[2], (41, 255));
        assert_eq!(drag(curve, 2, 200, -1).unwrap().points()[2], (119, 0));
        assert_eq!(drag(curve, 2, 80, 53).unwrap().points()[2], (80, 53));
    }

    #[test]
    fn endpoints_only_move_vertically_and_cannot_be_removed() {
        assert_eq!(drag(LINE, 0, 90, 32).unwrap().points()[0], (0, 32));
        assert_eq!(drag(LINE, 1, 90, 220).unwrap().points()[1], (255, 220));
        assert_eq!(press(LINE, 0, 0, true), None);
        let (curve, _) = press(LINE, 77, 100, false).unwrap();
        assert_eq!(press(curve, 0, 0, true), None);
        assert_eq!(press(curve, 255, 255, true), None);
        assert_eq!(press(curve, 90, 100, true), None);
        assert_eq!(press(curve, 77, 100, true), Some((LINE, None)));
    }

    #[test]
    fn full_curve_still_allows_dragging_existing_handles() {
        let mut curve = LINE;
        for i in 1..=30 {
            curve = press(curve, i * 8, 128, false).unwrap().0;
        }
        assert_eq!(curve.points().len(), 32);
        assert_eq!(press(curve, 248, 128, false), None);
        assert_eq!(press(curve, 240, 128, false), Some((curve, Some(30))));
    }

    #[test]
    fn rgb_copies_only_to_checked_channels() {
        let mut rows: [EffectParamRow; 5] = std::array::from_fn(|_| EffectParamRow::default());
        rows[0].value = 1.;
        for row in &mut rows[1..] {
            set_points(row, LINE);
        }
        rows[3].ticked = true;
        rows[4].ticked = true;
        let (curve, _) = press(LINE, 64, 88, false).unwrap();
        assert_eq!(copy_curve(&mut rows, curve), [3, 4]);
        assert_eq!(points(&rows[1]), Some(LINE));
        assert_eq!(points(&rows[2]), Some(LINE));
        assert_eq!(points(&rows[3]), Some(curve));
        assert_eq!(points(&rows[4]), Some(curve));
    }
}
