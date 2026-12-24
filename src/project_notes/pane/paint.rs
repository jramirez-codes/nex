//! Drawing a note pane: the notice row and the editor in its column, and the repaints they
//! still need.

use crate::project_notes::pane::notice::{Choice, NOTICE_FOR};
use std::time::{Duration, Instant};

use egui::{Id, Painter, Pos2, Rect, Sense, Ui};

use crate::pane::PaneId;
use crate::project_notes::editor::{EditorArgs, reading};
use crate::project_notes::pane::NotePane;
use crate::ui::search_bar::{SEARCH_ROOM, search_bar};
use crate::ui::theme::Theme;

/// How often the pane repaints for its caret to blink.
const BLINK_EVERY: Duration = Duration::from_millis(500);
/// The widest the page's column gets.
const COLUMN_MAX: f32 = 680.0;

/// What the column leaves free at the sides of a wide pane.
const COLUMN_MARGIN: f32 = 56.0;

/// The least free space at a side of the page.
const COLUMN_MIN_SIDE: f32 = 18.0;

/// The notice row's distance from the top of the page, and its height (when it shows).
const NOTICE_TOP: f32 = 10.0;

const NOTICE_HEIGHT: f32 = 22.0;

/// The space between the notice row and the editor.
const NOTICE_GAP: f32 = 6.0;

/// What a note pane's paint needs besides where.
pub struct NotePaint<'a> {
    pub pane: PaneId,
    pub focused: bool,
    pub theme: &'a Theme,
    /// A back chevron at the top left (the phone layout, where the note has a tab of its own).
    pub back: bool,
    /// How big the text is drawn: 1.0 is the normal size (the pane's own zoom).
    pub zoom: f32,
    /// Where the phone's round button is, when it plays and pauses a reading here: the
    /// reading's bar leaves that to it and keeps clear of it.
    pub round: Option<Rect>,
    /// Ctrl is armed on the phone's keyboard button (see [`EditorArgs::ctrl`]).
    pub ctrl: bool,
}

/// What painting a note pane asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteAction {
    /// The back chevron was tapped.
    Back,
    /// Selecting ended: show the edit menu over the selection, in this style.
    Menu(crate::ui::overlays::edit_menu::MenuStyle),
    /// A code block's Run button was pressed: run these commands in the note's folder.
    Run(String),
    /// A link was clicked or tapped: open its address.
    Open(String),
}

impl NotePane {
    /// Draw the editor in `rect`, from the top, with the notice row above it only while there
    /// is something to say or a back chevron (see [`notice`](Self::notice)); `Some` when the
    /// back chevron was tapped, a Run button pressed, a link opened or the edit menu is asked for.
    /// The pane's card is already drawn, and nothing goes under the editor.
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: NotePaint) -> Option<NoteAction> {
        if !self.loaded && self.error.is_none() {
            return None;
        }
        let NotePaint { pane, focused, theme, back, zoom, round, ctrl } = args;
        let (left, right) = column(rect);
        let row = Rect::from_min_max(Pos2::new(left, rect.top() + NOTICE_TOP), Pos2::new(right, rect.top() + NOTICE_TOP + NOTICE_HEIGHT));
        if !self.loaded {
            // The first read failed: only the notice row, saying why.
            return self.paint_notice(ui, painter, row, theme, back, pane).0;
        }
        // No header: the editor starts at the top, unless there's a notice or a back chevron.
        let body =
            if back || self.notice().is_some() { Rect::from_min_max(Pos2::new(rect.left(), row.bottom() + NOTICE_GAP), rect.max) } else { rect };
        let (action, choice) = self.paint_notice(ui, painter, row, theme, back, pane);
        let animate = crate::ui::motion::glide::animations(ui.ctx());
        self.editor.set_can_run(self.folder.can_run_code());
        // The search field has a strip of its own above the text: it covers none of it, and a
        // press there isn't the text's.
        let mut text = body;
        if self.editor.finding() {
            text.min.y += SEARCH_ROOM;
            let strip = Rect::from_min_max(body.min, Pos2::new(body.right(), text.top()));
            ui.interact(strip, Id::new(("note-find", pane)), Sense::click_and_drag());
        }
        let out =
            self.editor.show(ui, painter, text, EditorArgs { id: Id::new(("note-editor", pane)), theme, focused, animate, zoom, touch: back, ctrl });
        self.note_changes();
        self.note_read(ui.ctx());
        if let Some(field) = self.editor.find_field() {
            // Steady, like the note's own caret.
            search_bar(painter, body, body.top(), field, theme, focused);
        }
        if let Some(state) = self.editor.reading()
            && let Some(cmd) = reading::bar::show(ui, painter, body, Id::new(("note-reading", pane)), state, round)
        {
            self.editor.reading_command(cmd);
            ui.ctx().request_repaint();
        }
        if out.blinks {
            ui.ctx().request_repaint_after(BLINK_EVERY);
        }
        // A save that's due once the running one is done: its end wakes the pane (a job's
        // end repaints), so no repaint every frame meanwhile.
        if let Some(due) = self.due_at.filter(|_| self.conflict.is_none() && !self.save.running()) {
            ui.ctx().request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        // The "made again" notice shows for a while, then goes: one repaint when it's over.
        if self.recreated_at.is_some_and(|at| at.elapsed() >= NOTICE_FOR) {
            self.recreated_at = None;
        }
        if let Some(at) = self.recreated_at {
            ui.ctx().request_repaint_after(NOTICE_FOR.saturating_sub(at.elapsed()));
        }
        if let Some(choice) = choice {
            match choice {
                Choice::Theirs => self.use_theirs(),
                Choice::Mine => self.keep_mine(ui.ctx()),
            }
        }
        action.or(out.run.map(NoteAction::Run)).or(out.open.map(NoteAction::Open)).or(out.menu.map(NoteAction::Menu))
    }
}

/// The page's column in `rect`: as wide as the editor's, centred.
pub(super) fn column(rect: Rect) -> (f32, f32) {
    let width = (rect.width() - COLUMN_MARGIN).clamp(0.0, COLUMN_MAX);
    let left = (rect.center().x - width / 2.0).max(rect.left() + COLUMN_MIN_SIDE.min(rect.width() / 2.0));
    (left, (left + width).min(rect.right() - COLUMN_MIN_SIDE.min(rect.width() / 2.0)))
}
