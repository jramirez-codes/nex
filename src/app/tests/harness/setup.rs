//! Set-up that tests of several areas share: configs that keep a window quiet, text printed
//! in a terminal, an Agents pane beside the shell, and a note opened from it.

use std::path::Path;
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use egui::{Event, FullOutput, Rect};
use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use crate::agents::Request;
use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::{Axis, PaneId};
use crate::project_notes::Folder;
use crate::session::PaneKind;

/// Frames for the edit menu to fade in (its fade is 0.2s; a frame is 16ms).
pub(in crate::app) const MENU_FADE_IN: usize = 20;

/// How long a note is given to load from disk before a test goes on without it.
const NOTE_LOAD_TIMEOUT: Duration = Duration::from_secs(10);

/// A config whose terminals run a program that prints nothing, in place of the shell. A
/// real shell's prompt comes whenever the shell is ready: on a slow machine (macOS CI) it
/// lands after a test has filled the screen and selected, and the output that scrolls or
/// overwrites the selected rows clears the selection under the test.
pub(in crate::app) fn quiet_shell() -> Config {
    Config { command: Some("sleep 3600".into()), ..Config::default() }
}

/// A config whose cursor doesn't blink, so a window with nothing to do asks for no repaint.
pub(in crate::app) fn no_blink() -> Config {
    Config { cursor_blink: false, ..Default::default() }
}

/// How long a frame said the window can sleep before it paints again.
pub(in crate::app) fn repaint_delay(out: &FullOutput) -> Duration {
    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

impl TestApp {
    /// One frame with `events`; whether it asked for the on-screen keyboard.
    pub(in crate::app) fn frame_wants_keyboard(&mut self, events: Vec<Event>) -> bool {
        self.frame(events).platform_output.ime.is_some()
    }

    /// The shown terminal and its content rect.
    pub(in crate::app) fn terminal(&self) -> (PaneId, Rect) {
        *self.app.frame.term_rects.first().expect("no terminal shown")
    }

    /// Feed `bytes` to terminal `id` as its program's output.
    pub(in crate::app) fn print(&self, id: PaneId, bytes: &str) {
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut *self.app.panes.terminal(id).unwrap().term.lock(), bytes.as_bytes());
    }

    /// Clear terminal `id` and print `text` from its top left corner.
    pub(in crate::app) fn print_on_clear_screen(&self, id: PaneId, text: &str) {
        self.print(id, &format!("\x1b[2J\x1b[H{text}"));
    }

    /// The first frame, then an Agents pane split beside the shell it opened: the Agents pane.
    pub(in crate::app) fn split_agents_beside_shell(&mut self) -> PaneId {
        self.frames(1);
        let shell = self.app.focused_pane().unwrap();
        self.app.split_agents(&self.ctx, shell, Axis::Horizontal);
        self.app.panes.ids(PaneKind::Agents).next().unwrap()
    }

    /// Ask, as Agents pane `agents` does, to open note `file` of the local folder `dir`, and
    /// run the 2 frames that open it: the note pane.
    pub(in crate::app) fn open_note(&mut self, agents: PaneId, dir: &Path, file: String) -> PaneId {
        let request = Request::OpenNote { folder: Folder::local(dir.to_path_buf()), file };
        self.app.pane_requests.push((agents, PaneRequest::Agents(request)));
        self.frames(2);
        self.app.panes.ids(PaneKind::Note).next().expect("a note pane")
    }

    /// A new folder (a [`TempDir`] tagged `tag`) with one note, "Plan", holding `text`, opened
    /// from Agents pane `agents` and read: the folder and the note pane.
    pub(in crate::app) fn open_new_note(&mut self, agents: PaneId, tag: &str, text: &str) -> (TempDir, PaneId) {
        let dir = TempDir::new(tag);
        let file = notes::create(dir.path(), "Plan", text, &Author::You, now_ms()).map(|n| n.file).expect("a note");
        let id = self.open_note(agents, dir.path(), file);
        self.wait_for_note_text(id);
        (dir, id)
    }

    /// Frames (10 ms apart) until note pane `id` has read its text, or [`NOTE_LOAD_TIMEOUT`]
    /// is up. Typing before the note is read would be overwritten by it.
    pub(in crate::app) fn wait_for_note_text(&mut self, id: PaneId) {
        let deadline = Instant::now() + NOTE_LOAD_TIMEOUT;
        while self.app.panes.note(id).unwrap().text().is_empty() && Instant::now() < deadline {
            self.frames(1);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
