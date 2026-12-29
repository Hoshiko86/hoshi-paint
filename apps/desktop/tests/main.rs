//! Every integration test of this crate, built as one test binary.
//!
//! Each `tests/*.rs` file used to be its own executable, statically linked
//! against every dependency. One binary links once. Add a new test file here
//! as a module; `cargo test -p xtask` fails if a file is left out.

mod acceptance;
mod aspect_ratio;
mod clipboard;
mod clone_stamp;
mod close_prompts;
mod color_comparison;
mod color_library;
mod color_slots;
mod colors;
mod curves_dialog;
mod disk_history;
mod dock_positions;
mod docking;
mod documents;
mod drawing_tools;
mod effect_dialog;
mod ellipse_select;
mod flood_tools;
mod gradient_tool;
mod handles;
mod history_panel;
mod hostile_png;
mod icon_buttons;
mod image_settings;
mod in_window_panels;
mod interaction;
mod large_canvas;
mod large_codecs;
mod lasso_select;
mod layer_properties;
mod layers_panel;
mod move_pixels;
mod move_selection;
mod navigation;
mod palette_store;
mod panel_chrome;
mod panel_lifecycle;
mod panel_rail;
mod prompt_focus;
mod rectangle_editing;
mod rectangle_select;
mod resampling;
mod save_failures;
mod shape_rendering;
mod shape_styles;
mod shortcuts;
mod support;
mod tool_options_bar;
mod tools_panel;
mod tooltips;
