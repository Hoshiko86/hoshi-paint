//! Every integration test of this crate, built as one test binary.
//!
//! Each `tests/*.rs` file used to be its own executable, statically linked
//! against every dependency. One binary links once. Add a new test file here
//! as a module; `cargo test -p xtask` fails if a file is left out.

mod bounds;
mod canvas;
mod color;
mod effects;
mod eyedropper;
mod gradient;
mod history;
mod input;
mod large_preview;
mod layers;
mod line_curve;
mod live_preview;
mod move_pixels;
mod move_selection;
mod named_colors;
mod painting;
mod palette;
mod pencil;
mod preview_minify;
mod rendering;
mod selection;
mod settings;
mod shape_editing;
mod styles;
mod support;
mod work_budgets;
