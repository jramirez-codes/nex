//! Input: keyboard shortcuts and typing, the keymap tables, the mouse over terminals,
//! swiping between tabs, and zoom. Here, the input state `App` keeps between frames
//! ([`InputState`]); `press` holds the press and hold timings the touch controls share.

pub(super) mod edit_menu;
pub(super) mod keyboard;
pub(super) mod keymap;
pub(super) mod mouse;
pub(crate) mod press;
pub(super) mod swipe;
pub(super) mod zoom;

use egui::{Event, Pos2};

use crate::app::input::edit_menu::EditMenu;
use crate::app::input::mouse::MouseState;
use crate::app::input::swipe::TabSwipe;
use crate::app::workspace::panes::pane_drag::PaneDrag;
use crate::pane::PaneId;
use crate::terminal::search::{Link, LinkFinder, Search};

/// What the pointer, fingers and search are in the middle of, kept across frames. Kept by
/// `App` as `input`.
pub(in crate::app) struct InputState {
    pub(in crate::app) mouse: MouseState,
    /// A finger on a pane that may become a sideways swipe to the next or previous tab.
    pub(in crate::app) tab_swipe: Option<TabSwipe>,
    /// Pinch zoom of a terminal not yet applied (font sizes change in whole points).
    pub(in crate::app) pinch_accum: f32,
    /// The zoomed pane of the shown tab and its font size: scaled up from its own size so it
    /// keeps its grid while filling the tab.
    pub(in crate::app) zoom_font: Option<(PaneId, f32)>,
    /// Last known pointer position (touch releases report the pointer as gone).
    pub(in crate::app) last_pointer: Option<Pos2>,
    /// A pane being dragged by its header, if any (it can be carried to another tab).
    pub(in crate::app) pane_drag: Option<PaneDrag>,
    /// Link under the pointer while Ctrl is held.
    pub(in crate::app) hover_link: Option<(PaneId, Link)>,
    pub(in crate::app) links: LinkFinder,
    /// Opens a Ctrl+clicked or tapped link: the platform's browser (`platform::open_uri`),
    /// swapped for a recorder in tests.
    pub(in crate::app) open_link: fn(&std::ffi::OsStr),
    pub(in crate::app) search: Option<Search>,
    /// The floating edit menu over a touch selection, while it shows or fades out.
    pub(in crate::app) edit_menu: Option<EditMenu>,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            mouse: MouseState::default(),
            tab_swipe: None,
            pinch_accum: 1.0,
            zoom_font: None,
            last_pointer: None,
            pane_drag: None,
            hover_link: None,
            links: LinkFinder::new(),
            open_link: crate::platform::open_uri,
            search: None,
            edit_menu: None,
        }
    }
}

/// The frame's pointer events (presses, moves, the pointer leaving, wheel, touches), copied
/// out of egui's input for a handler that needs `&mut App` while it goes through them. Key,
/// text and paste events (which hold strings) aren't copied, and a frame with no pointer
/// event allocates nothing.
pub(in crate::app) fn pointer_events(i: &egui::InputState) -> Vec<Event> {
    i.events
        .iter()
        .filter(|e| {
            matches!(e, Event::PointerButton { .. } | Event::PointerMoved(_) | Event::PointerGone | Event::MouseWheel { .. } | Event::Touch { .. })
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers, PointerButton, Pos2, RawInput};

    fn pointer_events_of(events: Vec<Event>) -> Vec<Event> {
        let input = egui::InputState::default().begin_pass(RawInput { events, ..Default::default() }, false, 1.0, Default::default());
        pointer_events(&input)
    }

    #[test]
    fn pointer_events_copies_no_text_key_or_paste() {
        let events = vec![
            Event::Text("x".repeat(100_000)),
            Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
            Event::Paste("y".repeat(100_000)),
        ];
        let got = pointer_events_of(events);
        assert!(got.is_empty());
        assert_eq!(got.capacity(), 0, "a frame without pointer events allocates nothing");
    }

    #[test]
    fn pointer_events_keeps_the_pointer_ones_in_order() {
        let press = Event::PointerButton { pos: Pos2::new(1.0, 2.0), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE };
        let moved = Event::PointerMoved(Pos2::new(3.0, 4.0));
        let events = vec![Event::Text("a".into()), press.clone(), Event::Paste("p".into()), moved.clone(), Event::PointerGone];
        assert_eq!(pointer_events_of(events), vec![press, moved, Event::PointerGone]);
    }
}
