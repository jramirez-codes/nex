//! What fingers, the mouse and the keys do to the window.
//!
//! - `touch_scroll`: swipes, flings, taps and long presses on panes. Start here.
//! - `tab_scroll`: the tab strip under a finger: scroll, switch, reorder, close.
//! - `title_hold`: holding a long pane title to scroll it.
//! - `keyboard_button`: the round button that toggles the on-screen keyboard, sends arrows
//!   and arms Ctrl.
//! - `keyboard_talk`: holding that button to talk, and tapping it to stop.
//! - `edit_menu/`: the floating edit menu over a selection, in a terminal and in a note.
//! - `drop`: dragging files and pane headers onto panes, edges and tabs.
//! - `sticky`: pinned panes, which join every tab.
//! - `pins`: a pinned pane's one side and size, shared by every tab.
//! - `pins_beside`: what pinned panes do to each other and to panes coming from other tabs.
//! - `back`: the system Back key.

mod back;
mod drop;
mod edit_menu;
mod keyboard_button;
mod keyboard_talk;
mod pins;
mod sticky;
mod tab_scroll;
mod title_hold;
mod touch_scroll;
