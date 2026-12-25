use super::{sync_in_window, update_colors};
use crate::{
    AppWindow, ColorPickerWindow, SharedController, ToolOptionsState, localization::Localizer,
    screen_pick::PickResult, update,
};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc, sync::mpsc::TryRecvError, time::Duration};

pub(super) fn bind_screen_pick(
    ui: &AppWindow,
    picker: &ColorPickerWindow,
    controller: &SharedController,
    request: &Rc<RefCell<Option<crate::screen_pick::ScreenPick>>>,
    timer: &Rc<slint::Timer>,
    text: &Localizer,
) {
    // Retain the request and polling timer with the picker callbacks.
    let (main, colors, state) = (ui.as_weak(), picker.as_weak(), controller.clone());
    let (pending, polling) = (request.clone(), timer.clone());
    let words = text.clone();
    ui.global::<ToolOptionsState>().on_pick_screen(move || {
        if pending.borrow().is_some() {
            return;
        }
        let Some(ui) = main.upgrade() else { return };
        if ui.get_modal_visible() {
            return;
        }
        if !ui.get_colors_visible() {
            ui.invoke_show_colors();
        }
        // Finish the pointer gesture before the system picker takes activation.
        update(&main, &state, |c| c.pointer_up());
        if let Some(picker) = colors.upgrade() {
            picker.set_error(words.text("screen_pick_prompt").into());
            picker.set_screen_picking(true);
            sync_in_window(&ui, &picker);
        }
        *pending.borrow_mut() = Some(crate::screen_pick::start());
        let (pending, main, colors, state, words) = (
            pending.clone(),
            main.clone(),
            colors.clone(),
            state.clone(),
            words.clone(),
        );
        let timer = Rc::downgrade(&polling);
        polling.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(30),
            move || {
                let result = {
                    let borrowed = pending.borrow();
                    let Some(request) = borrowed.as_ref() else {
                        return;
                    };
                    match request.receiver.try_recv() {
                        Ok(value) => ScreenPickOutcome::Sampled(value),
                        Err(TryRecvError::Empty) => return,
                        Err(TryRecvError::Disconnected) => ScreenPickOutcome::Closed,
                    }
                };
                pending.borrow_mut().take();
                if let Some(timer) = timer.upgrade() {
                    timer.stop();
                }
                finish_screen_pick(&main, &state, &colors, result, &words);
            },
        );
    });
}

/// What ends a screen pick: the sampler's result, or its worker vanished.
pub(super) enum ScreenPickOutcome {
    Sampled(PickResult),
    Closed,
}

pub(super) fn finish_screen_pick(
    main: &slint::Weak<AppWindow>,
    state: &SharedController,
    colors: &slint::Weak<ColorPickerWindow>,
    outcome: ScreenPickOutcome,
    text: &Localizer,
) {
    if let Some(picker) = colors.upgrade() {
        picker.set_screen_picking(false);
        let result = match outcome {
            ScreenPickOutcome::Sampled(result) => result,
            ScreenPickOutcome::Closed => {
                picker.set_error(text.text("screen_pick_error_closed").into());
                if let Some(ui) = main.upgrade() {
                    sync_in_window(&ui, &picker);
                }
                return;
            }
        };
        match result {
            Ok(Some(value)) => {
                update_colors(main, state, false, |colors| colors.set_selected(value));
                picker.set_error("".into());
            }
            Ok(None) => picker.set_error("".into()),
            Err(error) => {
                picker.set_error(crate::error_text::screen_pick(text, &error).into());
            }
        }
        if let Some(ui) = main.upgrade() {
            sync_in_window(&ui, &picker);
        }
    }
}
