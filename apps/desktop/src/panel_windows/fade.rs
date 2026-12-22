use super::super::{DesktopTheme, FloatRect};
use super::{
    AppWindow, Window,
    owned::{OwnedPanels, Panel, outer_rect, screen_rect},
    panel_alpha, set_panel_alpha,
};
use slint::{
    ComponentHandle, Timer, TimerMode,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::event::{ElementState, MouseButton, WindowEvent},
    },
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default)]
struct Interaction {
    hovered: bool,
    pressed: bool,
    focused: bool,
}

impl Interaction {
    fn set_focus(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.pressed = false;
        }
    }

    fn active(self) -> bool {
        self.pressed || self.focused
    }
}

const FADE_DURATION: Duration = Duration::from_millis(150);
const FADE_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Default)]
struct Animation {
    timer: Timer,
    target: Cell<f32>,
}

impl Animation {
    fn fade_to<C: ComponentHandle>(self: &Rc<Self>, panel: &C, target: f32, reduce_motion: bool)
    where
        slint::Weak<C>: 'static,
    {
        let previous_target = self.target.replace(target);
        if !reduce_motion && previous_target == target && self.timer.running() {
            return;
        }
        let current = panel_alpha(panel.window()).unwrap_or(1.0);
        if (current - target).abs() <= 0.5 / 255.0 {
            self.timer.stop();
            return;
        }
        if reduce_motion {
            self.timer.stop();
            set_panel_alpha(panel.window(), target);
            return;
        }
        let start = Instant::now();
        let animation = Rc::downgrade(self);
        let panel = panel.as_weak();
        self.timer
            .start(TimerMode::Repeated, FADE_INTERVAL, move || {
                let (Some(animation), Some(panel)) = (animation.upgrade(), panel.upgrade()) else {
                    return;
                };
                if !panel.window().is_visible() {
                    animation.timer.stop();
                    return;
                }
                let fraction =
                    (start.elapsed().as_secs_f32() / FADE_DURATION.as_secs_f32()).min(1.0);
                if fraction >= 1.0 {
                    animation.timer.stop();
                }
                set_panel_alpha(panel.window(), current + (target - current) * fraction);
            });
    }
}

pub(super) fn track<C: ComponentHandle>(
    ui: &AppWindow,
    panel: &C,
    geometry: &Rc<OwnedPanels>,
    placement: &Rc<Panel>,
) -> impl Fn() + use<C>
where
    slint::Weak<C>: 'static,
{
    let interaction = Rc::new(Cell::new(Interaction::default()));
    let (main, weak_panel) = (ui.as_weak(), panel.as_weak());
    let state = interaction.clone();
    let geometry = Rc::downgrade(geometry);
    let placement = placement.clone();
    let animation = Rc::new(Animation::default());
    let refresh = Rc::new(move || {
        if let (Some(ui), Some(panel)) = (main.upgrade(), weak_panel.upgrade()) {
            if let Some(geometry) = geometry.upgrade() {
                geometry.observe(&placement, panel.window());
            }
            if panel.window().is_visible() {
                if let Some(alpha) = target_alpha(&ui, panel.window(), state.get()) {
                    animation.fade_to(&panel, alpha, ui.get_reduce_motion());
                }
            } else {
                state.set(Interaction::default());
                animation.timer.stop();
            }
        }
    });
    let update = refresh.clone();
    let main = ui.as_weak();
    // Slint keeps one event filter per window, so a later
    // on_winit_window_event call on the same window replaces this one.
    panel.window().on_winit_window_event(move |_, event| {
        crate::key_position::capture(event);
        let mut state = interaction.get();
        match event {
            WindowEvent::CursorEntered { .. } => state.hovered = true,
            WindowEvent::CursorLeft { .. } => state.hovered = false,
            WindowEvent::Focused(focused) => {
                state.set_focus(*focused);
                if *focused && let Some(ui) = main.upgrade() {
                    crate::motion::MotionPolicy::refresh(&ui);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: button,
                ..
            } => state.pressed = *button == ElementState::Pressed,
            WindowEvent::Moved(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {}
            _ => return EventResult::Propagate,
        }
        interaction.set(state);
        update();
        EventResult::Propagate
    });
    move || refresh()
}

fn target_alpha(ui: &AppWindow, panel: &Window, state: Interaction) -> Option<f32> {
    let image = ui.get_image_rect();
    let image = screen_rect(
        ui.window(),
        FloatRect {
            x: ui.get_canvas_left() - ui.get_canvas_layout_x() + image.x,
            y: ui.get_canvas_top() - ui.get_canvas_layout_y() + image.y,
            ..image
        },
    )?;
    let overlap = ui.invoke_floating_overlaps(outer_rect(panel)?, image);
    let faded = ui.invoke_floating_faded(overlap, state.hovered, state.active());
    Some(if faded {
        ui.global::<DesktopTheme>().get_floating_panel_opacity()
    } else {
        1.0
    })
}

#[test]
fn focused_panel_stays_opaque_until_focus_leaves() {
    let mut state = Interaction::default();
    let faded =
        |state: Interaction| crate::floating_hosts::faded(true, state.hovered, state.active());
    assert!(faded(state));
    state.set_focus(true);
    assert!(!faded(state));
    state.pressed = true;
    state.set_focus(false);
    assert!(faded(state));
}
