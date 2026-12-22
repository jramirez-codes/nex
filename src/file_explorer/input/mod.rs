//! Pointer and keyboard input: clicks, touch gestures (long press; scrolling with a finger is
//! the listing's `ScrollView`, which `pan_blocked` holds back), dragging files, navigation
//! keys, and the commands menus and buttons issue.
//!
//! Gestures and keys are here; `edit` has the text-field and dialog commands, `line_edit` the
//! one-line field, `typing` where the keyboard goes, and `zoom` the zooming.

pub(super) mod edit;
pub(super) mod line_edit;
mod typing;
pub(super) mod zoom;

use std::path::PathBuf;
use std::time::Duration;

use egui::{DragAndDrop, Key, Modifiers, Pos2, Rect, Ui, Vec2};

use crate::config::View;
use crate::file_explorer::fs::transfer::set_clipboard;
use crate::file_explorer::input::line_edit::EditKey;
use crate::file_explorer::view::action_bar::bar_covers;
use crate::file_explorer::view::items::{self, Layout};
use crate::file_explorer::{Entry, FileExplorer, Request};
use crate::remote::machine::MachineKey;
use crate::ui::nav::NavKey;

/// Holding a touch this long (without moving) starts selecting.
pub(super) use crate::app::press::LONG_PRESS;
pub(super) const DOUBLE_CLICK: f64 = 0.4;

/// Drag-and-drop payload for files dragged out of an explorer.
pub struct ExplorerDrag {
    pub paths: Vec<PathBuf>,
    /// The machine they're on (see `FileExplorer::origin`).
    pub origin: MachineKey,
    /// How the dragged files look under the pointer.
    pub(super) ghost: Ghost,
}

/// The icon that follows the pointer while files are dragged: the grabbed item's own icon, at
/// the size it has in the listing, held where it was grabbed (as in Thunar).
#[derive(Clone)]
pub(super) struct Ghost {
    /// The item that was grabbed (its icon stands for the whole drag).
    pub(super) lead: Entry,
    pub(super) count: usize,
    /// The icon's size, in points.
    pub(super) size: Vec2,
    /// Where the pointer holds the icon, from its top-left corner.
    pub(super) grab: Vec2,
    /// Grid tiles' icons (drawn as pages with glyphs or extensions).
    pub(super) large: bool,
    pub(super) in_home: bool,
    /// The listing's zoom level, for the badges.
    pub(super) scale: f32,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Gesture {
    /// Pressed, not yet moved: may become a click, a long press, a pan or a drag.
    Pending,
    /// A touch was held: the item is selected and a following move drags the selection.
    LongPressed,
    /// A touch drag scrolling the listing.
    Panning,
    /// Files are being dragged (the payload is in `egui::DragAndDrop`).
    Dragging,
    /// Nothing more to do for this press.
    Idle,
}

pub(super) struct Press {
    pub(super) item: Option<usize>,
    pub(super) origin: Pos2,
    pub(super) at: f64,
    pub(super) touch: bool,
    pub(super) gesture: Gesture,
    /// It landed while the listing was flinging: it stopped the fling, so lifting it is no tap.
    pub(super) stopped_fling: bool,
}

/// Things the right-click menu, the path bar or the action bar asked for (applied after
/// drawing).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Command {
    Open(usize),
    /// The `k`th app of the right-clicked file's "Open With" list.
    OpenWith(usize),
    /// A terminal in the folder at this index, or (`None`) in this folder.
    OpenTerminal(Option<usize>),
    Rename,
    /// Download the file at this index to this device (see `fs/download.rs`).
    Download(usize),
    NewFolder,
    NewFile,
    /// Properties of the targets (`false`) or of the folder being shown (`true`).
    Properties(bool),
    CancelJobs,
    Back,
    Forward,
    Up,
    EditLocation,
    Copy,
    Cut,
    Paste,
    PasteInto(usize),
    ClearClipboard,
    CopyPath,
    Delete,
    SelectMode,
    SelectAll,
    ClearSelection,
    ToggleView,
    ToggleHidden,
}

/// This frame's pointer state, read once.
pub(super) struct PointerInput {
    pub(super) pos: Option<Pos2>,
    pub(super) pressed: bool,
    pub(super) released: bool,
    pub(super) down: bool,
    pub(super) mods: Modifiers,
    pub(super) touches: bool,
    /// Two or more fingers are down (a pinch): the press is no longer a tap, pan or drag.
    pub(super) pinching: bool,
    pub(super) now: f64,
}

/// Where the primary button was released this frame: the event's own position. A touch
/// release can be followed in the same frame by a pointer move to wherever the (hidden) mouse
/// cursor sits (sway does this when the finger lifts), which `interact_pos` would report.
pub fn release_pos(i: &egui::InputState) -> Option<Pos2> {
    i.raw.events.iter().rev().find_map(|e| match e {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, .. } => Some(*pos),
        _ => None,
    })
}

impl PointerInput {
    /// Read the pointer. On release the position is where the button (or finger) came up;
    /// a touch release also reports the pointer as gone, so it falls back to `last_pos`
    /// (which this keeps up to date).
    pub(super) fn read(ui: &Ui, last_pos: &mut Option<Pos2>) -> Self {
        let mut input = ui.input(|i| PointerInput {
            pos: release_pos(i).or(i.pointer.interact_pos()),
            pressed: i.pointer.primary_pressed(),
            released: i.pointer.primary_released(),
            down: i.pointer.primary_down(),
            mods: i.modifiers,
            touches: i.any_touches(),
            pinching: i.multi_touch().is_some(),
            now: i.time,
        });
        if input.released {
            input.pos = input.pos.or(*last_pos);
        }
        if input.pos.is_some() {
            *last_pos = input.pos;
        }
        input
    }
}

impl FileExplorer {
    /// Whether a finger on the listing mustn't scroll it now: a finger dragging files, holding
    /// to select, pinching, in the rename field, or on a menu, dialog or anything else drawn
    /// over the listing doesn't scroll the listing.
    pub(in crate::file_explorer) fn pan_blocked(&self, ctx: &egui::Context) -> bool {
        egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer()).is_some()
            || self.modal_open()
            || self.press_refused
            || self.press.as_ref().is_some_and(|p| !p.touch || matches!(p.gesture, Gesture::Dragging | Gesture::LongPressed | Gesture::Idle))
    }

    /// Follow a press from start to finish: it may become a click, a long press (touch), a
    /// pan (touch) or a drag of files. A press starts inside the list; the rest of it is
    /// tracked even outside.
    pub(super) fn track_press(&mut self, ctx: &egui::Context, input: &PointerInput, layout: &Layout, list: Rect, layer: egui::LayerId) {
        // A dialog (delete confirmation, Properties) is on top: the listing doesn't take presses.
        if ctx.memory(|m| m.top_modal_layer()).is_some() || self.modal_open() {
            self.press = None;
            return;
        }
        if input.pressed {
            // A press in the listing that isn't one on it (on a menu or anything else drawn
            // over it, or in the rename field) doesn't scroll it either; see `pan_blocked`.
            self.press_refused = input.pos.is_some_and(|p| list.contains(p));
        }
        // A press on a menu, the floating action bar or anything else drawn over the listing
        // isn't a press on the item underneath; and while a menu is open, a press elsewhere
        // only closes it.
        let bar = self.bar_rect;
        let on_listing = |p: Pos2| list.contains(p) && !bar_covers(bar, p) && ctx.layer_id_at(p) == Some(layer) && !egui::Popup::is_any_open(ctx);
        if input.pressed && input.pos.is_some_and(on_listing) {
            let p = input.pos.unwrap_or_default();
            // Pressing in the listing closes the location field, and anywhere but the rename
            // field applies the rename; presses in that field only move its caret.
            self.location = None;
            self.find = None;
            if self.rename.is_some() {
                if self.rename_rect.is_some_and(|r| r.contains(p)) {
                    self.press = None;
                    return;
                }
                self.commit_rename();
            }
            self.press_refused = false;
            self.touch = input.touches;
            let item = layout.item_at(p, self.scroll.pos, self.entries.len());
            let stopped_fling = self.scroll.pan.flinging(ctx);
            self.press = Some(Press { item, origin: p, at: input.now, touch: input.touches, gesture: Gesture::Pending, stopped_fling });
        }
        if input.pinching {
            // The first finger of a pinch also arrives as a press; it must not pan, open,
            // start selecting or drag. `Idle` keeps it inert until it lifts.
            if let Some(press) = self.press.as_mut() {
                press.gesture = Gesture::Idle;
            }
        }
        if let (Some(p), true) = (input.pos, input.down) {
            self.advance_gesture(ctx, p, input);
        }
        if input.released
            && let Some(press) = self.press.take()
            && press.gesture == Gesture::Pending
            && !press.stopped_fling
        {
            self.click(press.item, press.touch, input.mods, input.now);
        }
    }

    /// While the button is held: decide what the press is, or keep doing it.
    fn advance_gesture(&mut self, ctx: &egui::Context, p: Pos2, input: &PointerInput) {
        // While selecting, a touch drag that starts on a selected item moves the selection
        // (instead of scrolling), so a long press isn't needed again.
        let on_marked = self.selecting && self.press.as_ref().and_then(|p| p.item).is_some_and(|i| self.is_marked(i));
        let Some(press) = self.press.as_mut() else { return };
        let moved = (p - press.origin).length();
        let slop = if press.touch { 10.0 } else { 6.0 };
        match press.gesture {
            Gesture::Pending if moved > slop => {
                if press.touch && on_marked {
                    press.gesture = Gesture::Dragging;
                    let i = press.item.unwrap_or_default();
                    self.start_drag(ctx, i);
                } else if press.touch {
                    press.gesture = Gesture::Panning;
                } else if let Some(i) = press.item {
                    press.gesture = Gesture::Dragging;
                    self.start_drag(ctx, i);
                } else {
                    press.gesture = Gesture::Idle;
                }
            }
            Gesture::Pending if press.touch && press.item.is_some() => {
                let left = LONG_PRESS - (input.now - press.at);
                if left > 0.0 {
                    ctx.request_repaint_after(Duration::from_secs_f64(left));
                    return;
                }
                press.gesture = Gesture::LongPressed;
                let i = press.item.unwrap_or_default();
                self.selecting = true;
                self.selected = i;
                if !self.is_marked(i) {
                    self.toggle_mark(i);
                }
            }
            Gesture::LongPressed if moved > slop => {
                press.gesture = Gesture::Dragging;
                let i = press.item.unwrap_or_default();
                self.start_drag(ctx, i);
            }
            _ => {}
        }
    }

    /// Right-clicking an unselected item selects just it; right-clicking empty space clears
    /// the selection (and the menu then offers what can be done in this folder).
    pub(super) fn right_click_select(&mut self, item: Option<usize>) {
        self.menu_on_item = item.is_some();
        self.location = None;
        if self.rename.is_some() {
            self.commit_rename();
        }
        match item {
            Some(i) if !self.is_marked(i) => {
                self.marked.clear();
                self.selected = i;
            }
            Some(_) => {}
            None => self.marked.clear(),
        }
    }

    /// Handle a key press while this pane is focused. Returns true if it was used.
    pub fn key(&mut self, key: Key, mods: Modifiers) -> bool {
        // A text field takes keys first; keys it doesn't use (letters) arrive as text.
        if let Some(field) = self.location.as_mut() {
            match field.key(key, mods) {
                EditKey::Commit => self.commit_location(),
                EditKey::Cancel => self.location = None,
                EditKey::Complete => self.complete_location(),
                EditKey::Used => {}
                EditKey::Ignored => return false,
            }
            return true;
        }
        if let Some(r) = self.rename.as_mut() {
            match r.field.key(key, mods) {
                EditKey::Commit => self.commit_rename(),
                EditKey::Cancel => self.rename = None,
                EditKey::Used | EditKey::Complete => {}
                EditKey::Ignored => return false,
            }
            return true;
        }
        // A shortcut (Ctrl+C, Alt+Left…) ends type-to-find, so the next letters start afresh.
        if mods.command || mods.alt || mods.ctrl {
            self.find = None;
        }
        if self.find.is_some() {
            match NavKey::arrows(key, mods) {
                Some(NavKey::Back) => {
                    self.find = None;
                    return true;
                }
                Some(NavKey::Up) => {
                    self.find_step(-1);
                    return true;
                }
                Some(NavKey::Down) => {
                    self.find_step(1);
                    return true;
                }
                _ => {}
            }
            if !mods.any() {
                match key {
                    Key::Backspace => return self.find_backspace(),
                    // A space can be part of the name being typed; letters arrive as text.
                    Key::Space => return false,
                    _ => {}
                }
            }
        }
        if let Some(nav) = NavKey::arrows(key, mods) {
            return self.nav(nav);
        }
        match key {
            Key::ArrowUp if mods.alt => self.up(),
            Key::ArrowLeft if mods.alt => self.go_back(),
            Key::ArrowRight if mods.alt => self.go_forward(),
            // Finder's Back / Forward.
            Key::OpenBracket if mods.command => self.go_back(),
            Key::CloseBracket if mods.command => self.go_forward(),
            // Properties: Alt+Enter (Thunar), Cmd+I (Finder).
            Key::Enter if mods.alt => self.show_properties(false),
            Key::I if mods.command => self.show_properties(false),
            // With a modifier these still navigate, as in other file managers (Ctrl+Home goes
            // to the first item); only the arrows with Ctrl are left to shortcuts.
            Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Enter | Key::Escape => {
                return NavKey::arrows(key, Modifiers::NONE).is_some_and(|nav| self.nav(nav));
            }
            Key::Backspace => self.up(),
            Key::Space => self.toggle_mark(self.selected),
            Key::Delete => self.request_delete(),
            Key::F2 => self.start_rename(),
            Key::L if mods.command => self.edit_location(),
            // Ctrl+N on Linux (Ctrl+Shift+N is New Window); Cmd+Shift+N on macOS (Cmd+N is).
            Key::N if mods.command => self.create_item(true),
            Key::A if mods.command => self.select_all(),
            Key::G if mods.command => self.toggle_view(),
            Key::H if mods.command => self.toggle_hidden(),
            _ => return false,
        }
        true
    }

    /// Move the keyboard cursor (or open, or clear the selection) for `nav`. Returns whether
    /// it was used: Left and Right move only in grid view.
    fn nav(&mut self, nav: NavKey) -> bool {
        let cols = self.cols.max(1) as isize;
        let page = self.page_items.max(1) as isize;
        match nav {
            NavKey::Up => self.move_selection(-cols),
            NavKey::Down => self.move_selection(cols),
            NavKey::Left if self.view == View::Grid => self.move_selection(-1),
            NavKey::Right if self.view == View::Grid => self.move_selection(1),
            NavKey::Left | NavKey::Right => return false,
            NavKey::PageUp => self.move_selection(-page),
            NavKey::PageDown => self.move_selection(page),
            NavKey::Home => self.move_selection(isize::MIN / 2),
            NavKey::End => self.move_selection(isize::MAX / 2),
            NavKey::Activate => self.activate(self.selected),
            NavKey::Back => {
                if !self.marked.is_empty() || self.selecting {
                    self.clear_selection();
                } else {
                    set_clipboard(None);
                }
            }
        }
        true
    }

    /// Start dragging item `i` (with the rest of the selection, if it's part of it).
    pub(super) fn start_drag(&mut self, ctx: &egui::Context, i: usize) {
        if !self.is_marked(i) {
            self.marked.clear();
            self.selected = i;
        }
        let paths = self.targets();
        let Some(ghost) = self.ghost(i, paths.len()) else { return };
        if !paths.is_empty() {
            crate::platform::dnd_log(format_args!("explorer drag started: {} path(s)", paths.len()));
            DragAndDrop::set_payload(ctx, ExplorerDrag { paths, ghost, origin: self.origin() });
        }
    }

    /// How a drag of `count` items grabbed by item `i` looks: `i`'s icon as it is drawn now.
    fn ghost(&self, i: usize, count: usize) -> Option<Ghost> {
        let lead = self.entries.get(i)?.clone();
        let s = items::sizes(self.touch, self.zoom);
        let item = self.layout?.item_rect(i, self.scroll.pos);
        let icon = match self.view {
            View::List => items::row_icon_rect(item, &s, self.selecting),
            View::Grid => items::tile_icon_rect(item, &s, lead.is_dir),
        };
        // Held where it was pressed; a press beside the icon (on the name) holds its edge.
        let origin = self.press.as_ref().map_or(icon.center(), |p| p.origin);
        let grab = icon.clamp(origin) - icon.min;
        let in_home = self.home().is_some_and(|h| h == self.dir);
        Some(Ghost { lead, count, size: icon.size(), grab, large: self.view == View::Grid, in_home, scale: s.scale })
    }

    /// A press released without moving: select, toggle or open.
    pub(super) fn click(&mut self, item: Option<usize>, touch: bool, mods: Modifiers, now: f64) {
        let Some(i) = item else {
            if !mods.command && !mods.shift {
                self.marked.clear();
            }
            return;
        };
        if self.selecting {
            self.toggle_mark(i);
            if self.marked.is_empty() {
                self.selecting = false;
            }
        } else if touch {
            self.selected = i;
            self.activate(i);
        } else if mods.command {
            if self.marked.is_empty() && i != self.selected {
                self.toggle_mark(self.selected);
            }
            self.toggle_mark(i);
        } else if mods.shift {
            let (a, b) = (self.selected.min(i), self.selected.max(i));
            self.marked = self.entries[a..=b].iter().map(|e| e.path.clone()).collect();
        } else {
            self.marked.clear();
            self.selected = i;
            match self.last_click {
                Some((last, at)) if last == i && now - at < DOUBLE_CLICK => {
                    self.last_click = None;
                    self.activate(i);
                }
                _ => self.last_click = Some((i, now)),
            }
        }
    }

    pub(super) fn apply(&mut self, ctx: &egui::Context, commands: Vec<Command>) {
        for cmd in commands {
            match cmd {
                Command::Open(i) => self.activate(i),
                Command::OpenWith(k) => self.open_with_app(k),
                Command::OpenTerminal(i) => {
                    let dir = i.and_then(|i| self.entries.get(i)).filter(|e| e.is_dir).map(|e| e.path.clone());
                    self.requests.push(Request::OpenTerminal(dir.unwrap_or_else(|| self.dir.clone())));
                    ctx.request_repaint();
                }
                Command::Rename => self.start_rename(),
                Command::Download(i) => self.download(ctx, i),
                Command::NewFolder => self.create_item(true),
                Command::NewFile => self.create_item(false),
                Command::Properties(folder) => self.show_properties(folder),
                Command::CancelJobs => self.cancel_jobs(),
                Command::Back => self.go_back(),
                Command::Forward => self.go_forward(),
                Command::Up => self.up(),
                Command::EditLocation => self.edit_location(),
                Command::Copy => self.copy(ctx, false),
                Command::Cut => self.copy(ctx, true),
                Command::Paste => self.paste(ctx, None, None),
                Command::PasteInto(i) => {
                    let dest = self.entries.get(i).map(|e| e.path.clone());
                    self.paste(ctx, dest, None);
                }
                Command::ClearClipboard => set_clipboard(None),
                Command::CopyPath => {
                    let text = self.targets().iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
                    ctx.copy_text(text);
                }
                Command::Delete => self.request_delete(),
                Command::SelectMode => {
                    self.selecting = true;
                    if self.marked.is_empty() && self.targets().len() == 1 && !self.touch {
                        self.toggle_mark(self.selected);
                    }
                }
                Command::SelectAll => {
                    self.selecting = true;
                    self.select_all();
                }
                Command::ClearSelection => self.clear_selection(),
                Command::ToggleView => self.toggle_view(),
                Command::ToggleHidden => self.toggle_hidden(),
            }
        }
    }
}
