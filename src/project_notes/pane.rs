//! The note pane: one note of one folder, a byline at the top of the page (who last edited
//! it and when, who started it), and the live-preview editor below it, saving to the file as
//! you type.
//!
//! The file work all runs in background jobs: reading the note when the pane opens, making
//! a new one, saving 600 ms after the last change, and looking again every 2 s for a change
//! made outside nex (an agent writing to the note). The one disk write on the frame loop is
//! the save when a pane with unsaved changes is closed.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Id, Key, Modifiers, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use nex_host::notes::{self, UNTITLED};
use nex_host::util::now_ms;

use crate::jobs::Job;
use crate::pane::PaneId;
use crate::project_notes::editor::{Editor, EditorArgs};
use crate::project_notes::{Author, Note};
use crate::ui::icons;
use crate::ui::paint::bold;
use crate::ui::theme::Theme;

/// How long after the last change the note is saved.
const SAVE_AFTER: Duration = Duration::from_millis(600);
/// How often the file is looked at for changes made outside nex.
const REREAD_EVERY: Duration = Duration::from_secs(2);
/// The widest the page's column gets.
const COLUMN_MAX: f32 = 680.0;
/// What the column leaves free at the sides of a wide pane.
const COLUMN_MARGIN: f32 = 56.0;
/// The least free space at a side of the page.
const COLUMN_MIN_SIDE: f32 = 18.0;
/// The byline's distance from the top of the page, and its height.
const BYLINE_TOP: f32 = 18.0;
const BYLINE_HEIGHT: f32 = 22.0;
/// The space between the byline and the editor.
const BYLINE_GAP: f32 = 12.0;
/// The editor's icon (its tile) and the space after it and between the byline's words.
const ICON: f32 = 18.0;
const WORD_GAP: f32 = 8.0;
/// The back button's width on a phone.
const BACK_WIDTH: f32 = 44.0;

/// What a note pane's paint needs besides where.
pub struct NotePaint<'a> {
    pub pane: PaneId,
    pub focused: bool,
    pub theme: &'a Theme,
    /// A back chevron leads the byline (the phone layout, where the note has a tab of its own).
    pub back: bool,
}

/// What painting a note pane asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteAction {
    /// The back chevron was tapped.
    Back,
}

/// A note pane (see the module docs).
pub struct NotePane {
    ctx: egui::Context,
    dir: PathBuf,
    /// The note's file in its folder; empty while a new note is being made.
    file: String,
    /// Its metadata as last listed or saved.
    note: Option<Note>,
    editor: Editor,
    /// The text is in (the pane shows nothing before).
    loaded: bool,
    /// A new note's file is still to be made, and its title selected when it lands.
    creating: bool,
    /// The text as last read from or written to the file.
    saved_text: String,
    /// What the running save writes, which becomes `saved_text` when it lands.
    saving_text: String,
    /// When the text last changed without being saved since.
    edited_at: Option<Instant>,
    /// When the file was last looked at.
    read_at: Instant,
    /// The pane this one was opened from.
    pub origin: Option<PaneId>,
    load: Job<io::Result<(String, Option<Note>)>>,
    save: Job<io::Result<Note>>,
    reread: Job<io::Result<(String, Option<Note>)>>,
}

impl NotePane {
    fn blank(ctx: &egui::Context, dir: PathBuf, file: String) -> NotePane {
        NotePane {
            ctx: ctx.clone(),
            dir,
            file,
            note: None,
            editor: Editor::new(""),
            loaded: false,
            creating: false,
            saved_text: String::new(),
            saving_text: String::new(),
            edited_at: None,
            read_at: Instant::now(),
            origin: None,
            load: Job::new(),
            save: Job::new(),
            reread: Job::new(),
        }
    }

    /// Open note `file` of folder `dir`: its text is read in the background.
    pub fn open(ctx: &egui::Context, dir: PathBuf, file: String) -> NotePane {
        let mut pane = NotePane::blank(ctx, dir.clone(), file.clone());
        pane.load.start("nex-note-open", ctx.clone(), move || read_note(&dir, &file));
        pane
    }

    /// Make a note `Untitled` in folder `dir` and open it: its file is made in the background,
    /// and the caret goes to its title once it's there.
    pub fn create(ctx: &egui::Context, dir: PathBuf) -> NotePane {
        let mut pane = NotePane::blank(ctx, dir.clone(), String::new());
        pane.creating = true;
        pane.load.start("nex-note-new", ctx.clone(), move || {
            let note = notes::create(&dir, UNTITLED, "", &Author::You, now_ms())?;
            let text = notes::read(&dir, &note.file)?;
            Ok((text, Some(note)))
        });
        pane
    }

    /// The folder whose note this is.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The note's file in its folder (empty while a new note is being made).
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The note's title; `Untitled` while it loads.
    pub fn title(&self) -> String {
        match &self.note {
            Some(n) if !n.title.is_empty() => n.title.clone(),
            _ => UNTITLED.to_string(),
        }
    }

    /// The note's folder, with `~` for home: what the header shows after the title.
    pub fn subtitle(&self) -> String {
        crate::uri::tilde(&self.dir)
    }

    /// Whether the text has changes not yet in the file.
    pub fn unsaved(&self) -> bool {
        self.edited_at.is_some() || self.save.running()
    }

    /// Take the jobs that finished and start the save once the last change is 600 ms old. A
    /// finished save (or a new note's file, once made) returns `(old file, note)` for the
    /// library, the file's name now being the note's.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<(String, Note)> {
        let mut put = None;
        if let Some(result) = self.load.poll() {
            put = self.loaded_from(result);
        }
        if let Some(result) = self.save.poll() {
            match result {
                Ok(note) => {
                    let old = std::mem::replace(&mut self.file, note.file.clone());
                    self.saved_text = std::mem::take(&mut self.saving_text);
                    self.note = Some(note.clone());
                    put = Some((old, note));
                }
                // Tried again after the next change, or at once if the text moved on.
                Err(_) => self.edited_at = Some(Instant::now()),
            }
        }
        if let Some(Ok((text, note))) = self.reread.poll() {
            // Text typed since the read began wins over the file's.
            if self.loaded && self.edited_at.is_none() && !self.save.running() {
                if text != self.saved_text {
                    self.editor.set_text(&text);
                    self.saved_text = text;
                }
                if note.is_some() {
                    self.note = note;
                }
            }
        }
        self.note_changes();
        if self.loaded
            && let Some(at) = self.edited_at
        {
            match SAVE_AFTER.checked_sub(at.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None if !self.save.running() => self.start_save(ctx),
                None => {}
            }
        }
        put
    }

    /// Look at the file again if it's due (every 2 s while nothing is unsaved): a change made
    /// outside nex replaces the text.
    pub fn refresh_if_stale(&mut self) {
        if !self.loaded || self.unsaved() || self.load.running() || self.reread.running() || self.read_at.elapsed() < REREAD_EVERY {
            return;
        }
        self.read_at = Instant::now();
        let (dir, file) = (self.dir.clone(), self.file.clone());
        self.reread.start("nex-note-read", self.ctx.clone(), move || read_note(&dir, &file));
    }

    /// The first read or the new note's file is in.
    fn loaded_from(&mut self, result: io::Result<(String, Option<Note>)>) -> Option<(String, Note)> {
        let creating = std::mem::take(&mut self.creating);
        self.loaded = true;
        self.read_at = Instant::now();
        // A note that can't be read shows empty; typing in it writes the file.
        let Ok((text, note)) = result else { return None };
        self.editor.set_text(&text);
        self.saved_text = text;
        if creating {
            self.editor.caret_to_title();
        }
        let old = std::mem::take(&mut self.file);
        if let Some(note) = &note {
            self.file = note.file.clone();
        } else if !creating {
            self.file = old.clone();
        }
        self.note = note;
        self.note.clone().filter(|_| creating).map(|n| (old, n))
    }

    fn start_save(&mut self, ctx: &egui::Context) {
        self.edited_at = None;
        let text = self.editor.text();
        if text == self.saved_text {
            return;
        }
        self.saving_text = text.clone();
        let (dir, file) = (self.dir.clone(), self.file.clone());
        let started = self.save.start("nex-note-save", ctx.clone(), move || notes::save(&dir, &file, &text, &Author::You, now_ms()));
        if !started {
            self.edited_at = Some(Instant::now());
        }
    }

    /// Note a change the editor made (typing, a key, a click on a checkbox).
    fn note_changes(&mut self) {
        if self.editor.take_changed() {
            self.edited_at = Some(Instant::now());
        }
    }

    /// A key for the editor; whether it used it. Escape is not used.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if key == Key::Escape {
            return false;
        }
        let used = self.editor.key(key, modifiers);
        self.note_changes();
        used
    }

    /// Typed text, at the caret.
    pub fn insert_text(&mut self, text: &str) {
        self.editor.insert_text(text);
        self.note_changes();
    }

    /// Pasted text, at the caret.
    pub fn paste(&mut self, text: &str) {
        self.editor.paste(text);
        self.note_changes();
    }

    /// The selected text, if any.
    pub fn copy(&self) -> Option<String> {
        self.editor.copy()
    }

    /// The selected text, taken out.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.editor.cut();
        self.note_changes();
        text
    }

    /// Draw the byline and the editor in `rect`; `Some` when the back chevron was tapped. The
    /// pane's card is already drawn, and nothing goes under the editor.
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: NotePaint) -> Option<NoteAction> {
        if !self.loaded {
            return None;
        }
        let NotePaint { pane, focused, theme, back } = args;
        let (left, right) = column(rect);
        let row = Rect::from_min_max(Pos2::new(left, rect.top() + BYLINE_TOP), Pos2::new(right, rect.top() + BYLINE_TOP + BYLINE_HEIGHT));
        let action = self.paint_byline(ui, painter, row, theme, back, pane);
        let body = Rect::from_min_max(Pos2::new(rect.left(), row.bottom() + BYLINE_GAP), rect.max);
        let animate = crate::ui::glide::animations(ui.ctx());
        let out = self.editor.show(ui, painter, body, EditorArgs { id: Id::new(("note-editor", pane)), theme, focused, animate });
        self.note_changes();
        if out.blinks {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if let Some(left) = self.edited_at.and_then(|at| SAVE_AFTER.checked_sub(at.elapsed())) {
            ui.ctx().request_repaint_after(left);
        }
        action
    }

    /// The byline row: who edited last and when, and on the right who started the note.
    fn paint_byline(&self, ui: &Ui, painter: &Painter, row: Rect, theme: &Theme, back: bool, pane: PaneId) -> Option<NoteAction> {
        let mut action = None;
        let mut x = row.left();
        if back {
            let hit = Rect::from_center_size(Pos2::new(x + BACK_WIDTH / 2.0, row.center().y), Vec2::new(BACK_WIDTH, BACK_WIDTH));
            let resp = ui.interact(hit, Id::new(("note-back", pane)), Sense::click());
            let color = if resp.hovered() { theme.text_bright } else { theme.text_dim };
            icons::icon_chevron_left(painter, Rect::from_center_size(hit.center(), Vec2::splat(16.0)), color);
            if resp.clicked() {
                action = Some(NoteAction::Back);
            }
            x += BACK_WIDTH;
        }
        let Some(note) = &self.note else { return action };
        let words = byline_words(note, now_ms());
        let icon = Rect::from_min_size(Pos2::new(x, row.center().y - ICON / 2.0), Vec2::splat(ICON));
        match note.edited_by.as_ref().and_then(agent_process) {
            Some(process) => icons::app_tile(painter, icon, &process, None, None),
            None => person_tile(painter, icon, theme.text_dim),
        }
        x += ICON + WORD_GAP;
        let at = |x: f32| Pos2::new(x, row.center().y);
        let name = painter.text(at(x), Align2::LEFT_CENTER, &words.name, bold(13.0), theme.text_bright);
        x = name.right() + WORD_GAP;
        let edited = painter.text(at(x), Align2::LEFT_CENTER, &words.edited, FontId::proportional(12.5), theme.text_dim);
        if let Some(started) = &words.started {
            let color = theme.text_dim.gamma_multiply(0.75);
            let font = FontId::proportional(12.5);
            let width = painter.layout_no_wrap(started.clone(), font.clone(), color).size().x;
            if edited.right() + 16.0 + width <= row.right() {
                painter.text(Pos2::new(row.right(), row.center().y), Align2::RIGHT_CENTER, started, font, color);
            }
        }
        action
    }
}

impl Drop for NotePane {
    /// Closing a pane with unsaved changes writes them now: a small local write, and the
    /// only one a frame waits for.
    fn drop(&mut self) {
        if self.loaded && self.editor.take_changed() | self.edited_at.is_some() {
            let text = self.editor.text();
            if text != self.saved_text {
                let _ = notes::save(&self.dir, &self.file, &text, &Author::You, now_ms());
            }
        }
    }
}

/// The note's text and its metadata, as the file has them now.
fn read_note(dir: &Path, file: &str) -> io::Result<(String, Option<Note>)> {
    let text = notes::read(dir, file)?;
    Ok((text, notes::find(dir, file)?))
}

/// The page's column in `rect`: as wide as the editor's, centred.
fn column(rect: Rect) -> (f32, f32) {
    let width = (rect.width() - COLUMN_MARGIN).clamp(0.0, COLUMN_MAX);
    let left = (rect.center().x - width / 2.0).max(rect.left() + COLUMN_MIN_SIDE.min(rect.width() / 2.0));
    (left, (left + width).min(rect.right() - COLUMN_MIN_SIDE.min(rect.width() / 2.0)))
}

/// The process name whose tile stands for an agent: its CLI, else its name.
fn agent_process(author: &Author) -> Option<String> {
    match author {
        Author::You => None,
        Author::Agent { name, cli } => Some(cli.clone().unwrap_or_else(|| name.clone())),
    }
}

/// A person: a head and shoulders on a grey tile, for you or nobody.
fn person_tile(painter: &Painter, r: Rect, color: Color32) {
    painter.rect_filled(r, 5, Color32::from_rgb(0x3a, 0x3a, 0x40));
    painter.circle_filled(r.center() + Vec2::new(0.0, -r.height() * 0.14), r.width() * 0.17, color);
    let shoulders = Rect::from_center_size(r.center() + Vec2::new(0.0, r.height() * 0.27), Vec2::new(r.width() * 0.56, r.height() * 0.3));
    painter.rect_filled(shoulders, egui::CornerRadius { nw: 5, ne: 5, sw: 1, se: 1 }, color);
    painter.rect_stroke(r, 5, Stroke::new(1.0_f32, Color32::from_white_alpha(20)), egui::StrokeKind::Inside);
}

/// The words of a note's byline.
#[derive(Debug, PartialEq, Eq)]
struct Byline {
    /// Who edited last: `You`, an agent's name, `Someone` when nothing recorded it.
    name: String,
    /// `edited 4 min ago`.
    edited: String,
    /// `Started by you · Dec 18`; `None` when nothing says when or by whom.
    started: Option<String>,
}

fn byline_words(note: &Note, now: u64) -> Byline {
    let name = note.edited_by.as_ref().map_or("Someone", Author::label).to_string();
    let edited = format!("edited {}", long_age(note.edited_at, now));
    let by = note.started_by.as_ref().map(|a| match a {
        Author::You => "you".to_string(),
        Author::Agent { name, .. } => name.clone(),
    });
    let started = match (by, note.started_at) {
        (Some(by), 0) => Some(format!("Started by {by}")),
        (Some(by), at) => Some(format!("Started by {by} \u{b7} {}", date_label(at, now))),
        (None, 0) => None,
        (None, at) => Some(format!("Started {}", date_label(at, now))),
    };
    Byline { name, edited, started }
}

/// How long ago `at` (unix ms) was, in words: `just now`, `3 min ago`, `2 h ago`,
/// `yesterday`, then the date.
fn long_age(at: u64, now: u64) -> String {
    const MIN: u64 = 60_000;
    const HOUR: u64 = 60 * MIN;
    const DAY: u64 = 24 * HOUR;
    let ago = now.saturating_sub(at);
    match ago {
        a if a < MIN => "just now".to_string(),
        a if a < HOUR => format!("{} min ago", a / MIN),
        a if a < DAY => format!("{} h ago", a / HOUR),
        a if a < 2 * DAY => "yesterday".to_string(),
        _ => date_label(at, now),
    }
}

/// `at` (unix ms) as a UTC date: `Dec 18`, with the year when it isn't `now`'s.
fn date_label(at: u64, now: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (year, month, day) = civil_date(at);
    let month = MONTHS[(month as usize).saturating_sub(1).min(11)];
    if year == civil_date(now).0 { format!("{month} {day}") } else { format!("{month} {day}, {year}") }
}

/// The UTC `(year, month, day)` of `ms` since the epoch (Howard Hinnant's days-to-civil).
fn civil_date(ms: u64) -> (i64, u32, u32) {
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-18T10:00:00Z in unix ms.
    const DEC_18: u64 = 1_797_588_000_000;
    const MIN: u64 = 60_000;
    const HOUR: u64 = 60 * MIN;
    const DAY: u64 = 24 * HOUR;

    fn note(started_by: Option<Author>, edited_by: Option<Author>, started_at: u64, edited_at: u64) -> Note {
        Note { file: "plan.md".into(), title: "Plan".into(), started_by, started_at, edited_by, edited_at, checked: 0, boxes: 0 }
    }

    fn builder() -> Author {
        Author::Agent { name: "builder".into(), cli: Some("claude".into()) }
    }

    #[test]
    fn dates_are_utc_from_unix_ms() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(DEC_18), (2026, 12, 18));
        // A leap day, and the day after.
        assert_eq!(civil_date(1_709_164_800_000), (2024, 2, 29));
        assert_eq!(civil_date(1_709_164_800_000 + DAY), (2024, 3, 1));
        assert_eq!(date_label(DEC_18, DEC_18), "Dec 18");
        assert_eq!(date_label(DEC_18 - 365 * DAY, DEC_18), "Dec 18, 2025");
    }

    #[test]
    fn ages_are_in_words() {
        let now = DEC_18;
        assert_eq!(long_age(now, now), "just now");
        assert_eq!(long_age(now - 59_000, now), "just now");
        assert_eq!(long_age(now - 3 * MIN, now), "3 min ago");
        assert_eq!(long_age(now - 2 * HOUR - 5 * MIN, now), "2 h ago");
        assert_eq!(long_age(now - 30 * HOUR, now), "yesterday");
        assert_eq!(long_age(now - 5 * DAY, now), "Dec 13");
        assert_eq!(long_age(now - 400 * DAY, now), "Nov 13, 2025");
        // A clock a little ahead of ours.
        assert_eq!(long_age(now + MIN, now), "just now");
    }

    #[test]
    fn the_byline_says_who_and_when() {
        let now = DEC_18 + 4 * MIN;
        let by_agent = byline_words(&note(Some(Author::You), Some(builder()), DEC_18 - 3 * DAY, DEC_18), now);
        assert_eq!(by_agent.name, "builder");
        assert_eq!(by_agent.edited, "edited 4 min ago");
        assert_eq!(by_agent.started.as_deref(), Some("Started by you \u{b7} Dec 15"));

        let by_you = byline_words(&note(Some(builder()), Some(Author::You), DEC_18 - 2 * DAY, DEC_18), now);
        assert_eq!(by_you.name, "You");
        assert_eq!(by_you.started.as_deref(), Some("Started by builder \u{b7} Dec 16"));

        let nobody = byline_words(&note(None, None, DEC_18 - 3 * DAY, DEC_18), now);
        assert_eq!(nobody.name, "Someone");
        assert_eq!(nobody.started.as_deref(), Some("Started Dec 15"));

        let unrecorded = byline_words(&note(None, None, 0, DEC_18), now);
        assert_eq!(unrecorded.started, None);
    }

    #[test]
    fn an_agent_is_shown_by_its_cli() {
        assert_eq!(agent_process(&builder()).as_deref(), Some("claude"));
        assert_eq!(agent_process(&Author::Agent { name: "builder".into(), cli: None }).as_deref(), Some("builder"));
        assert_eq!(agent_process(&Author::You), None);
    }

    #[test]
    fn the_column_is_centred_and_never_wider_than_the_page() {
        let wide = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0)));
        assert_eq!(wide, (160.0, 840.0));
        let narrow = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 600.0)));
        assert_eq!(narrow, (28.0, 272.0));
    }

    /// Poll `pane` until `done` holds, sleeping a little between polls.
    fn wait(ctx: &egui::Context, pane: &mut NotePane, done: impl Fn(&NotePane) -> bool) -> Vec<(String, Note)> {
        let mut puts = Vec::new();
        for _ in 0..500 {
            puts.extend(pane.poll(ctx));
            if done(pane) {
                return puts;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the note pane never got there");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nex-note-pane-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temp folder");
        dir
    }

    #[test]
    fn opens_a_note_and_saves_what_is_typed() {
        let ctx = egui::Context::default();
        let dir = temp_dir("open");
        let made = notes::create(&dir, "Plan", "first words\n", &Author::You, now_ms()).expect("the note is made");
        let mut pane = NotePane::open(&ctx, dir.clone(), made.file.clone());
        assert!(!pane.loaded);
        assert_eq!(pane.title(), "Untitled");
        wait(&ctx, &mut pane, |p| p.loaded);
        assert_eq!(pane.title(), "Plan");
        assert_eq!(pane.editor.text(), notes::read(&dir, &made.file).expect("the file"));

        pane.insert_text("more ");
        assert!(pane.unsaved());
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        let puts = wait(&ctx, &mut pane, |p| !p.unsaved());
        assert_eq!(puts.len(), 1);
        let text = notes::read(&dir, &puts[0].1.file).expect("the saved file");
        assert!(text.contains("more "), "{text}");
        assert_eq!(pane.saved_text, text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_saves_unsaved_text() {
        let ctx = egui::Context::default();
        let dir = temp_dir("close");
        let made = notes::create(&dir, "Plan", "", &Author::You, now_ms()).expect("the note is made");
        let mut pane = NotePane::open(&ctx, dir.clone(), made.file.clone());
        wait(&ctx, &mut pane, |p| p.loaded);
        pane.insert_text("written at the end");
        drop(pane);
        let text = notes::read(&dir, &made.file).expect("the file");
        assert!(text.contains("written at the end"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_note_is_made_in_the_folder() {
        let ctx = egui::Context::default();
        let dir = temp_dir("new");
        let mut pane = NotePane::create(&ctx, dir.clone());
        let puts = wait(&ctx, &mut pane, |p| p.loaded);
        assert_eq!(pane.file(), "untitled.md");
        assert_eq!(puts.len(), 1);
        assert_eq!(puts[0].0, "");
        assert!(notes::notes_dir(&dir).join("untitled.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
