//! Every integration test of this crate, built as one test binary.
//!
//! Each `tests/*.rs` file used to be its own executable, statically linked
//! against every dependency. One binary links once. Add a new test file here
//! as a module; `cargo test -p xtask` fails if a file is left out.

mod blend_reference;
mod canvas;
mod color_profile;
mod composite_tile;
mod disk_history;
mod editing;
mod effect_edit;
mod effects;
mod failure_paths;
mod floating;
mod geometry;
mod gradient;
mod gradient_edit;
mod history;
mod line_curve;
mod line_edit;
mod paint_bucket;
mod project_format;
mod rendering;
mod selection;
mod selection_clip;
mod selection_drag;
mod selection_edit;
mod strokes;
