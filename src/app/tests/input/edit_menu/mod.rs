//! The floating edit menu over a selection, in a terminal and in a note pane.
//!
//! - `terminal`: the menu over a terminal selection: what shows it, its items and where it
//!   sits. Start here.
//! - `note`: the menu in a note pane: what it offers and what its items do.
//! - `note_gestures`: presses and clicks in a note that open, keep or hide its menu.

mod note;
mod note_gestures;
mod terminal;

use egui::{Event, Key, Modifiers, OutputCommand, Pos2, Rect, TouchPhase, Vec2};

use crate::app::tests::{MENU_FADE_IN, TempDir, TestApp, quiet_shell};
use crate::pane::PaneId;
use crate::ui::overlays::edit_menu::MenuItem;

/// Frames for a held finger to become a long press.
pub(super) const HOLD: usize = 35;

impl TestApp {
    /// Hold a finger at `p` until it selects, lift it, and let the menu fade in.
    pub(super) fn long_press(&mut self, p: Pos2) {
        self.touch(0, TouchPhase::Start, p);
        self.frames(HOLD);
        self.touch(0, TouchPhase::End, p);
        self.frames(MENU_FADE_IN);
    }

    pub(super) fn menu(&self) -> Option<Vec<MenuItem>> {
        self.app.edit_menu_items().map(<[MenuItem]>::to_vec)
    }

    pub(super) fn menu_rect(&self) -> Rect {
        self.app.edit_menu_rect().expect("the menu takes no taps")
    }
}

/// The text a frame put on the clipboard.
pub(super) fn copies(out: &egui::FullOutput) -> Vec<String> {
    out.platform_output.commands.iter().filter_map(|c| if let OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).collect()
}

// ---- note panes

/// The note's words: the first line is "alpha beta gamma".
const NOTE: &str = "alpha beta gamma\nsecond line\n";

/// A window with a note pane (focused, loaded) holding [`NOTE`], and its folder.
pub(super) fn note_window() -> (TestApp, TempDir, PaneId) {
    let mut s = TestApp::new(quiet_shell(), Vec2::new(1400.0, 800.0));
    let agents = s.split_agents_beside_shell();
    let (dir, id) = s.open_new_note(agents, "edit-menu-notes", NOTE);
    s.frames(5);
    (s, dir, id)
}

impl TestApp {
    pub(super) fn note_card(&self, id: PaneId) -> Rect {
        self.app.frame.card_rects.iter().find(|(p, _)| *p == id).expect("the note is shown").1
    }

    pub(super) fn note_selection(&self, id: PaneId) -> Option<String> {
        self.app.panes.note(id).unwrap().selection_text()
    }

    /// A point on the word "alpha" of the note's first line (found by holding a finger at
    /// places until it takes that word), with the menu closed again.
    pub(super) fn on_alpha(&mut self, id: PaneId) -> Pos2 {
        let card = self.note_card(id);
        let column = card.center().x - 340.0;
        for x in [column + 8.0, card.left() + 36.0] {
            let mut y = card.top() + 14.0;
            while y < card.top() + 140.0 {
                let p = Pos2::new(x, y);
                self.long_press(p);
                let found = self.note_selection(id).as_deref() == Some("alpha");
                self.close_note_menu(id);
                if found {
                    return p;
                }
                y += 10.0;
            }
        }
        panic!("no place in the note holds its first word");
    }

    /// Escape: closes the menu and clears what it was over.
    pub(super) fn close_note_menu(&mut self, id: PaneId) {
        let key = |pressed| Event::Key { key: Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        self.frame(vec![key(true), key(false)]);
        self.frames(MENU_FADE_IN);
        assert_eq!(self.menu(), None);
        assert_eq!(self.note_selection(id), None);
    }
}
