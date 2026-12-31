//! Tests of the saved session, by feature, and the pane trees they're built from.
//!
//! Start at `round_trip`: what is written comes back the same.
//!
//! - `round_trip`: saving and reading back, and how numbers are written
//! - `normalize`: what loading drops, clamps or rejects
//! - `notes`: note leaves, here and on a host
//! - `golden`: what the file looks like on disk, and old or messy files
//! - `store`: the file itself: its lock, saving, clearing

mod golden;
mod normalize;
mod notes;
mod round_trip;
mod store;

use super::*;
use serde_json::json;

fn term(cwd: &str) -> PaneNode {
    PaneNode::Leaf(PaneState {
        kind: PaneKind::Terminal,
        cwd: Some(cwd.into()),
        font_size: None,
        command: None,
        sticky: None,
        place: None,
        note: None,
        note_host: None,
    })
}

fn split(axis: Axis, ratio: f32, a: PaneNode, b: PaneNode) -> PaneNode {
    PaneNode::Split { axis, ratio, a: Box::new(a), b: Box::new(b) }
}

fn tab(root: PaneNode) -> TabState {
    TabState { root, focused: 0, zoomed: false }
}

fn one_tab(root: Value) -> String {
    json!({ "version": 1, "tabs": [{ "root": root }] }).to_string()
}
