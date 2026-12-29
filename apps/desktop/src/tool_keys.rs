//! Stable tool-key mappings for the desktop adapter.

use hoshi_controller::{Tool, ToolId};

/// Maps implemented tool IDs to their controller tools.
pub(crate) fn tool_for(id: ToolId) -> Option<Tool> {
    match id {
        ToolId::MovePixels => Some(Tool::MovePixels),
        ToolId::MoveSelection => Some(Tool::MoveSelection),
        ToolId::RectangleSelect => Some(Tool::RectangleSelect),
        ToolId::LassoSelect => Some(Tool::LassoSelect),
        ToolId::EllipseSelect => Some(Tool::EllipseSelect),
        ToolId::MagicWand => Some(Tool::MagicWand),
        ToolId::PaintBucket => Some(Tool::PaintBucket),
        ToolId::Gradient => Some(Tool::Gradient),
        ToolId::LineCurve => Some(Tool::LineCurve),
        ToolId::Shapes => Some(Tool::Rectangle),
        ToolId::Pan => Some(Tool::Pan),
        ToolId::ColorPicker => Some(Tool::Eyedropper),
        ToolId::Paintbrush => Some(Tool::Brush),
        ToolId::Eraser => Some(Tool::Eraser),
        ToolId::Pencil => Some(Tool::Pencil),
        ToolId::CloneStamp => Some(Tool::CloneStamp),
        _ => None,
    }
}

/// Returns the stable UI key.
pub(crate) fn tool_key(tool: Tool) -> &'static str {
    match tool {
        Tool::Rectangle => ToolId::Shapes,
        Tool::LineCurve => ToolId::LineCurve,
        Tool::Gradient => ToolId::Gradient,
        Tool::Pan => ToolId::Pan,
        Tool::Eyedropper => ToolId::ColorPicker,
        Tool::Brush => ToolId::Paintbrush,
        Tool::CloneStamp => ToolId::CloneStamp,
        Tool::Pencil => ToolId::Pencil,
        Tool::Eraser => ToolId::Eraser,
        Tool::MovePixels => ToolId::MovePixels,
        Tool::MoveSelection => ToolId::MoveSelection,
        Tool::RectangleSelect => ToolId::RectangleSelect,
        Tool::EllipseSelect => ToolId::EllipseSelect,
        Tool::LassoSelect => ToolId::LassoSelect,
        Tool::MagicWand => ToolId::MagicWand,
        Tool::PaintBucket => ToolId::PaintBucket,
    }
    .key()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rail_tool_id_parses_and_maps_to_an_implemented_tool() {
        let rail = include_str!("../ui/drawing-tools.slint");
        let mut tools = Vec::new();
        for line in rail.lines() {
            if let Some(entry) = line.trim().strip_prefix("{ id: \"") {
                let key = entry.split('"').next().unwrap();
                let id = ToolId::from_key(key).expect("rail tool has a stable tool id");
                assert!(tool_for(id).is_some());
                tools.push(id);
            }
        }
        assert_eq!(
            tools,
            [
                ToolId::PaintBucket,
                ToolId::Gradient,
                ToolId::Paintbrush,
                ToolId::Eraser,
                ToolId::Pencil,
                ToolId::ColorPicker,
                ToolId::CloneStamp,
            ]
        );
        assert!(rail.contains("root.choose-tool(\"move-pixels\")"));
        assert_eq!(tool_for(ToolId::MovePixels), Some(Tool::MovePixels));
        assert!(rail.contains("root.choose-tool(\"rectangle-select\")"));
        assert_eq!(
            tool_for(ToolId::RectangleSelect),
            Some(Tool::RectangleSelect)
        );
        assert!(rail.contains("root.choose-tool(\"lasso-select\")"));
        assert!(rail.contains("root.choose-tool(\"ellipse-select\")"));
        assert_eq!(tool_for(ToolId::LassoSelect), Some(Tool::LassoSelect));
        assert_eq!(tool_for(ToolId::EllipseSelect), Some(Tool::EllipseSelect));
        assert!(rail.contains("root.choose-tool(\"magic-wand\")"));
        assert_eq!(tool_for(ToolId::LineCurve), Some(Tool::LineCurve));
        let main = include_str!("../ui/main-window.slint");
        assert!(main.contains("root.choose-tool(\"shapes\")"));
        assert_eq!(tool_for(ToolId::Shapes), Some(Tool::Rectangle));
    }

    #[test]
    fn flood_tools_have_stable_keys_and_are_enabled() {
        assert_eq!(tool_key(Tool::MagicWand), ToolId::MagicWand.key());
        assert_eq!(tool_for(ToolId::MagicWand), Some(Tool::MagicWand));
        assert_eq!(tool_key(Tool::PaintBucket), ToolId::PaintBucket.key());
        assert_eq!(tool_for(ToolId::PaintBucket), Some(Tool::PaintBucket));
    }

    #[test]
    fn lasso_has_a_stable_key_and_is_enabled() {
        assert_eq!(tool_key(Tool::LassoSelect), ToolId::LassoSelect.key());
        assert_eq!(tool_for(ToolId::LassoSelect), Some(Tool::LassoSelect));
    }

    #[test]
    fn move_selection_round_trips() {
        assert_eq!(tool_key(Tool::MoveSelection), ToolId::MoveSelection.key());
        assert_eq!(
            ToolId::from_key(tool_key(Tool::MoveSelection)).and_then(tool_for),
            Some(Tool::MoveSelection)
        );
    }

    #[test]
    fn supported_tools_round_trip() {
        for tool in [
            Tool::MovePixels,
            Tool::RectangleSelect,
            Tool::LassoSelect,
            Tool::EllipseSelect,
            Tool::MagicWand,
            Tool::PaintBucket,
            Tool::Gradient,
            Tool::LineCurve,
            Tool::Rectangle,
            Tool::Pan,
            Tool::Eyedropper,
            Tool::Brush,
            Tool::Eraser,
            Tool::Pencil,
            Tool::CloneStamp,
        ] {
            assert_eq!(
                ToolId::from_key(tool_key(tool)).and_then(tool_for),
                Some(tool)
            );
        }
        for id in ToolId::ALL {
            if !matches!(
                id,
                ToolId::MovePixels
                    | ToolId::MoveSelection
                    | ToolId::RectangleSelect
                    | ToolId::LassoSelect
                    | ToolId::EllipseSelect
                    | ToolId::MagicWand
                    | ToolId::PaintBucket
                    | ToolId::Gradient
                    | ToolId::LineCurve
                    | ToolId::Shapes
                    | ToolId::Pan
                    | ToolId::ColorPicker
                    | ToolId::Paintbrush
                    | ToolId::Eraser
                    | ToolId::Pencil
                    | ToolId::CloneStamp
            ) {
                assert_eq!(tool_for(id), None);
            }
        }
    }
}
