//! Floating panel layout and versioned settings storage.

use crate::snap::{self, Anchor, Edge};
use crate::{AppWindow, FloatRect, floating_hosts, panel_windows};
use serde_json::{Value, json};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const VERSION: u64 = 2;

/// A floating panel identified by its command rail entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Panel {
    Tools,
    History,
    Layers,
    Colors,
}

impl Panel {
    /// All panels in command rail order.
    pub(crate) const ALL: [Self; 4] = [Self::Tools, Self::History, Self::Layers, Self::Colors];

    /// Reads visibility independently of the panel host.
    pub(super) fn is_open(self, ui: &AppWindow) -> bool {
        match self {
            Self::Tools => ui.get_tools_visible(),
            Self::History => ui.get_history_visible(),
            Self::Layers => ui.get_layers_visible(),
            Self::Colors => ui.get_colors_visible(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::History => "history",
            Self::Layers => "layers",
            Self::Colors => "colors",
        }
    }
}

/// A panel's visibility and workspace-relative position.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PanelState {
    pub(crate) open: bool,
    pub(crate) rect: FloatRect,
    pub(crate) anchor: Anchor,
}

/// The complete floating panel layout.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub(crate) tools: PanelState,
    pub(crate) history: PanelState,
    pub(crate) layers: PanelState,
    pub(crate) colors: PanelState,
    pub(crate) colors_expanded: bool,
}

/// Each panel's preferred width and height in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PanelSizes {
    pub(crate) tools: (f32, f32),
    pub(crate) history: (f32, f32),
    pub(crate) layers: (f32, f32),
    pub(crate) colors: (f32, f32),
}

impl Layout {
    /// Opens all four panels flush against their assigned workspace corners.
    pub(crate) fn paintnet_default(workspace: FloatRect, sizes: PanelSizes) -> Self {
        let corner = |(width, height): (f32, f32), x, y| {
            let width = width.min(workspace.width);
            let height = height.min(workspace.height);
            let rect = FloatRect {
                x: workspace.x
                    + if x == Edge::End {
                        workspace.width - width
                    } else {
                        0.
                    },
                y: workspace.y
                    + if y == Edge::End {
                        workspace.height - height
                    } else {
                        0.
                    },
                width,
                height,
            };
            PanelState {
                open: true,
                rect,
                anchor: Anchor { x, y },
            }
        };
        use Edge::{End, Start};
        Self {
            tools: corner(sizes.tools, Start, Start),
            history: corner(sizes.history, End, Start),
            layers: corner(sizes.layers, End, End),
            colors: corner(sizes.colors, Start, End),
            colors_expanded: false,
        }
    }

    /// Applies visibility, Colors expansion and panel geometry to their hosts.
    pub(crate) fn apply(&self, ui: &AppWindow) {
        ui.invoke_set_colors_expanded(self.colors_expanded);
        for panel in Panel::ALL {
            apply_panel(ui, panel, self.get(panel));
        }
    }

    /// Preserves anchor offsets and clamps panels into the current workspace.
    pub(crate) fn fitted(mut self, saved: FloatRect, current: FloatRect) -> Self {
        for panel in Panel::ALL {
            let mut state = self.get(panel);
            state.rect = snap::follow(state.rect, state.anchor, saved.clone(), current.clone());
            self.set(panel, state);
        }
        self
    }

    /// Returns the requested panel's state.
    pub(crate) fn get(&self, panel: Panel) -> PanelState {
        match panel {
            Panel::Tools => self.tools.clone(),
            Panel::History => self.history.clone(),
            Panel::Layers => self.layers.clone(),
            Panel::Colors => self.colors.clone(),
        }
    }

    /// Replaces the requested panel's state.
    pub(crate) fn set(&mut self, panel: Panel, state: PanelState) {
        match panel {
            Panel::Tools => self.tools = state,
            Panel::History => self.history = state,
            Panel::Layers => self.layers = state,
            Panel::Colors => self.colors = state,
        }
    }
}

thread_local! {
    static STORES: RefCell<Vec<(slint::Weak<AppWindow>, LayoutStore)>> =
        const { RefCell::new(Vec::new()) };
}

/// Registers or removes the window’s layout store.
pub(super) fn enable(ui: &AppWindow, root: Option<PathBuf>) {
    STORES.with_borrow_mut(|stores| {
        stores.retain(|(owner, _)| {
            owner
                .upgrade()
                .is_some_and(|owner| !std::ptr::eq(owner.window(), ui.window()))
        });
        if let Some(root) = root {
            stores.push((ui.as_weak(), LayoutStore::new(Some(root))));
        }
    });
    // The in-window layout can already have a size before the first show.
    if ui.get_in_window_panels() {
        restore(ui);
    }
}

fn with_store<T>(ui: &AppWindow, use_store: impl FnOnce(&LayoutStore) -> T) -> Option<T> {
    STORES.with_borrow(|stores| {
        stores
            .iter()
            .find(|(owner, _)| {
                owner
                    .upgrade()
                    .is_some_and(|owner| std::ptr::eq(owner.window(), ui.window()))
            })
            .map(|(_, store)| use_store(store))
    })
}

fn workspace(ui: &AppWindow) -> Option<FloatRect> {
    let width = ui.get_workspace_width();
    let height = ui.get_workspace_height();
    (width > 0. && height > 0.).then_some(FloatRect {
        width,
        height,
        ..Default::default()
    })
}

fn restore(ui: &AppWindow) -> Option<()> {
    let current = workspace(ui)?;
    let (layout, saved) = with_store(ui, LayoutStore::load).flatten()?;
    layout.fitted(saved, current).apply(ui);
    Some(())
}

/// Applies the saved layout or the default corners at startup.
pub(crate) fn initial(ui: &AppWindow) {
    if restore(ui).is_none() {
        reset(ui, None);
    }
}

/// Captures visibility, geometry and anchors in logical workspace coordinates.
pub(crate) fn capture(ui: &AppWindow) -> Option<(Layout, FloatRect)> {
    let workspace = workspace(ui)?;
    let state = |panel| {
        if ui.get_in_window_panels() {
            Some(floating_hosts::state(ui, panel))
        } else {
            panel_windows::state(ui, panel)
        }
    };
    Some((
        Layout {
            tools: state(Panel::Tools)?,
            history: state(Panel::History)?,
            layers: state(Panel::Layers)?,
            colors: state(Panel::Colors)?,
            colors_expanded: ui.get_colors_expanded(),
        },
        workspace,
    ))
}

/// Saves a completed exit snapshot when the window has a registered store.
pub(super) fn save(ui: &AppWindow, captured: Option<(Layout, FloatRect)>) {
    if let Some((layout, workspace)) = captured {
        let _ = with_store(ui, |store| store.save(&layout, workspace));
    }
}

/// Restores the full default layout or just the selected panel.
pub(crate) fn reset(ui: &AppWindow, only: Option<Panel>) {
    let Some(workspace) = workspace(ui) else {
        return;
    };
    let size = |rect: FloatRect| (rect.width, rect.height);
    let layout = Layout::paintnet_default(
        workspace,
        PanelSizes {
            tools: size(ui.get_tools_float_preferred()),
            history: size(ui.get_history_float_preferred()),
            layers: size(ui.get_layers_float_preferred()),
            colors: size(ui.get_colors_float_compact()),
        },
    );
    if let Some(panel) = only {
        if panel == Panel::Colors {
            ui.invoke_set_colors_expanded(layout.colors_expanded);
        }
        apply_panel(ui, panel, layout.get(panel));
    } else {
        layout.apply(ui);
    }
}

fn apply_panel(ui: &AppWindow, panel: Panel, state: PanelState) {
    type PanelAction = fn(&AppWindow);
    let (show, close): (PanelAction, PanelAction) = match panel {
        Panel::Tools => (AppWindow::invoke_show_tools, AppWindow::invoke_close_tools),
        Panel::History => (
            AppWindow::invoke_show_history,
            AppWindow::invoke_close_history,
        ),
        Panel::Layers => (
            AppWindow::invoke_show_layers,
            AppWindow::invoke_close_layers,
        ),
        Panel::Colors => (AppWindow::invoke_show_colors, AppWindow::invoke_hide_colors),
    };
    if state.open != panel.is_open(ui) {
        if state.open {
            show(ui);
        } else {
            close(ui);
        }
    }
    if ui.get_in_window_panels() {
        floating_hosts::place(ui, panel, state.rect, state.anchor);
    } else {
        panel_windows::place(ui, panel, state.rect, state.anchor);
    }
}

/// Stores the layout as layout.json beneath the settings root, when configured.
pub(crate) struct LayoutStore {
    path: Option<PathBuf>,
}

/// A failure to write the layout settings.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LayoutError {
    #[error("layout settings could not be written")]
    Write(#[source] io::Error),
}

impl LayoutStore {
    /// Disables persistence if there is no settings root.
    pub(crate) fn new(root: Option<PathBuf>) -> Self {
        Self {
            path: root.map(|root| root.join("layout.json")),
        }
    }

    /// Loads a valid current-version layout and the workspace it was saved in.
    pub(crate) fn load(&self) -> Option<(Layout, FloatRect)> {
        let bytes = fs::read(self.path.as_ref()?).ok()?;
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        if value.get("version")?.as_u64()? != VERSION {
            return None;
        }
        let panels = value.get("panels")?;
        let panel = |kind: Panel| parse_panel(panels.get(kind.key())?);
        let layout = Layout {
            tools: panel(Panel::Tools)?,
            history: panel(Panel::History)?,
            layers: panel(Panel::Layers)?,
            colors: panel(Panel::Colors)?,
            colors_expanded: value.get("colors_expanded")?.as_bool()?,
        };
        Some((layout, parse_rect(value.get("workspace")?)?))
    }

    /// Atomically replaces the saved layout and workspace, if persistence is enabled.
    pub(crate) fn save(&self, layout: &Layout, workspace: FloatRect) -> Result<(), LayoutError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let panels: serde_json::Map<_, _> = Panel::ALL
            .into_iter()
            .map(|panel| (panel.key().into(), panel_json(layout.get(panel))))
            .collect();
        let value = json!({
            "version": VERSION,
            "workspace": rect_json(workspace),
            "colors_expanded": layout.colors_expanded,
            "panels": panels,
        });
        write_layout(path, &value.to_string()).map_err(LayoutError::Write)
    }
}

fn write_layout(path: &Path, json: &str) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(json.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn parse_panel(value: &Value) -> Option<PanelState> {
    let anchor = value.get("anchor")?;
    Some(PanelState {
        open: value.get("open")?.as_bool()?,
        rect: parse_rect(value.get("rect")?)?,
        anchor: Anchor {
            x: parse_edge(anchor.get("x")?)?,
            y: parse_edge(anchor.get("y")?)?,
        },
    })
}

fn parse_rect(value: &Value) -> Option<FloatRect> {
    let number = |key: &str| {
        let raw = value.get(key)?.as_f64()?;
        (raw.is_finite() && (0. ..=f64::from(f32::MAX)).contains(&raw))
            .then_some(hoshi_controller::convert::unit_f32(raw))
    };
    let rect = FloatRect {
        x: number("x")?,
        y: number("y")?,
        width: number("width")?,
        height: number("height")?,
    };
    // Following anchors requires representable workspace endpoints.
    ((rect.x + rect.width).is_finite() && (rect.y + rect.height).is_finite()).then_some(rect)
}

fn parse_edge(value: &Value) -> Option<Edge> {
    match value.as_str()? {
        "none" => Some(Edge::None),
        "start" => Some(Edge::Start),
        "end" => Some(Edge::End),
        _ => None,
    }
}

fn panel_json(state: PanelState) -> Value {
    json!({
        "open": state.open,
        "rect": rect_json(state.rect),
        "anchor": { "x": edge_key(state.anchor.x), "y": edge_key(state.anchor.y) },
    })
}

fn rect_json(rect: FloatRect) -> Value {
    json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
}

fn edge_key(edge: Edge) -> &'static str {
    match edge {
        Edge::None => "none",
        Edge::Start => "start",
        Edge::End => "end",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Edge::{End, Start};

    fn rect(x: f32, y: f32, width: f32, height: f32) -> FloatRect {
        FloatRect {
            x,
            y,
            width,
            height,
        }
    }

    fn workspace() -> FloatRect {
        rect(0., 0., 1200., 800.)
    }

    fn sizes() -> PanelSizes {
        PanelSizes {
            tools: (90., 250.),
            history: (240., 160.),
            layers: (220., 210.),
            colors: (300., 180.),
        }
    }

    fn defaults() -> Layout {
        Layout::paintnet_default(workspace(), sizes())
    }

    #[test]
    fn defaults_open_flush_in_the_corners() {
        let layout = defaults();
        assert!(!layout.colors_expanded);
        for (panel, expected, x, y) in [
            (Panel::Tools, rect(0., 0., 90., 250.), Start, Start),
            (Panel::History, rect(960., 0., 240., 160.), End, Start),
            (Panel::Layers, rect(980., 590., 220., 210.), End, End),
            (Panel::Colors, rect(0., 620., 300., 180.), Start, End),
        ] {
            assert_eq!(
                layout.get(panel),
                PanelState {
                    open: true,
                    rect: expected,
                    anchor: Anchor { x, y },
                }
            );
        }
    }

    #[test]
    fn tiny_workspace_contains_all_panels() {
        let workspace = rect(10., 20., 200., 150.);
        let layout = Layout::paintnet_default(workspace.clone(), sizes());
        for panel in Panel::ALL {
            let rect = layout.get(panel).rect;
            assert!(rect.x >= workspace.x && rect.y >= workspace.y);
            assert!(rect.x + rect.width <= workspace.x + workspace.width);
            assert!(rect.y + rect.height <= workspace.y + workspace.height);
        }
    }

    #[test]
    fn fitted_preserves_offsets_from_anchored_edges() {
        let mut layout = defaults();
        layout.layers.rect.x -= 15.;
        layout.layers.rect.y -= 20.;
        layout.layers.open = false;
        layout.colors_expanded = true;
        let fitted = layout
            .clone()
            .fitted(workspace(), rect(0., 0., 1600., 900.));
        assert_eq!(fitted.tools, layout.tools);
        assert_eq!(fitted.layers.rect, rect(1365., 670., 220., 210.));
        assert_eq!(fitted.layers.anchor, layout.layers.anchor);
        assert!(!fitted.layers.open);
        assert!(fitted.colors_expanded);
    }

    #[test]
    fn saves_version_two_and_round_trips_panel_state() {
        let root = tempfile::tempdir().unwrap();
        let store = LayoutStore::new(Some(root.path().join("settings")));
        let mut layout = defaults();
        layout.colors_expanded = true;
        layout.tools.open = false;
        layout.tools.anchor.x = Edge::None;
        store.save(&layout, workspace()).unwrap();
        let path = root.path().join("settings/layout.json");
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["version"], VERSION);
        value["extra"] = json!(true);
        fs::write(path, value.to_string()).unwrap();
        assert_eq!(store.load(), Some((layout, workspace())));
    }

    #[test]
    fn rejects_missing_and_invalid_layouts() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("layout.json");
        let store = LayoutStore::new(Some(root.path().to_path_buf()));
        assert!(store.load().is_none());
        fs::write(&path, "{").unwrap();
        assert!(store.load().is_none());

        store.save(&defaults(), workspace()).unwrap();
        let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for (pointer, replacement) in [
            ("/version", json!(1)),
            ("/panels/tools/anchor/x", json!("middle")),
            ("/workspace/width", json!(-1)),
            ("/panels/colors/rect/width", json!(f32::NAN)),
            ("/panels/colors/rect/width", json!(1e40)),
        ] {
            let mut invalid = original.clone();
            *invalid.pointer_mut(pointer).unwrap() = replacement;
            fs::write(&path, invalid.to_string()).unwrap();
            assert!(store.load().is_none(), "{pointer}");
        }
        let mut missing_panel = original;
        missing_panel["panels"]
            .as_object_mut()
            .unwrap()
            .remove("tools");
        fs::write(&path, missing_panel.to_string()).unwrap();
        assert!(store.load().is_none());
    }

    #[test]
    fn persistence_can_be_disabled() {
        let store = LayoutStore::new(None);
        store.save(&defaults(), workspace()).unwrap();
        assert!(store.load().is_none());
    }

    #[test]
    fn atomic_save_leaves_a_complete_layout() {
        let root = tempfile::tempdir().unwrap();
        let store = LayoutStore::new(Some(root.path().to_path_buf()));
        let original = defaults();
        store.save(&original, workspace()).unwrap();

        let mut replacement = original.clone();
        replacement.colors_expanded = true;
        let permissions = fs::metadata(root.path()).unwrap().permissions();
        let mut readonly = permissions.clone();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            readonly.set_mode(permissions.mode() & !0o222);
        }
        #[cfg(not(unix))]
        readonly.set_readonly(true);

        if fs::set_permissions(root.path(), readonly).is_ok() {
            let result = store.save(&replacement, workspace());
            fs::set_permissions(root.path(), permissions).unwrap();
            let expected = if result.is_ok() {
                replacement.clone()
            } else {
                original
            };
            assert_eq!(store.load(), Some((expected, workspace())));
        }
        store.save(&replacement, workspace()).unwrap();
        assert_eq!(store.load(), Some((replacement, workspace())));
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
