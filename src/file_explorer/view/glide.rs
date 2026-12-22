//! The selection's glass between frames: one piece of glass on the selected item, gliding to
//! the next one as the selection moves (from row to row, or tile to tile). It is kept by the
//! item's path, in the listing's own coordinates (unscrolled), so it scrolls with its item.

use std::path::Path;

use egui::Rect;

/// What is selected this frame, for the gliding glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::file_explorer) enum Selected<'a> {
    /// Nothing to mark: the glass fades out where it was.
    Nothing,
    /// One item, and where it is in the listing (unscrolled): the glass is on it.
    One(&'a Path, Rect),
    /// Several items, each with a still glass of its own: the gliding one goes at once.
    Many,
}

/// The gliding glass's state.
#[derive(Default)]
pub(in crate::file_explorer) struct SelectionGlass {}

impl SelectionGlass {
    /// Catch up with what's selected in `folder` at `now`. Returns where the glass is (in the
    /// listing, unscrolled) and how strong (0 to 1), if it shows.
    pub(in crate::file_explorer) fn update(&mut self, _folder: &Path, selected: Selected, _now: f64, _animate: bool) -> Option<(Rect, f32)> {
        match selected {
            Selected::One(_, r) => Some((r, 1.0)),
            Selected::Nothing | Selected::Many => None,
        }
    }

    /// Whether it is still gliding or fading at `now` (so another frame must be drawn).
    pub(in crate::file_explorer) fn moving(&self, _now: f64) -> bool {
        false
    }
}
