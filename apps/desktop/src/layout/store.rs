//! JSON file store for the panel layout.

use super::{Layout, Panel, PanelState};
use crate::FloatRect;
use crate::snap::{Anchor, Edge};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub(super) const VERSION: u64 = 2;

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
