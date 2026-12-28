//! The Reading aid: the words that matter in the selected text light up one after another, in
//! place, and guide the eye through it. Silent, and it changes nothing in the note: while it
//! runs the editor takes no edit, and the note is laid out as with no caret in it, so all its
//! markdown is rendered (the selection stays, undrawn, until the reading is over).
//!
//! `words` (the selection as words and sentences: which are filler, which markdown is
//! skipped, how long each is held), `speed` (the reading speeds and the remembered one),
//! `bar` (the floating glass control bar). This file is the player: the clock, the keys, the
//! scrolling that follows, and painting the marks.

pub mod bar;
mod speed;
mod words;

#[cfg(test)]
mod tests;

use egui::epaint::TextShape;
use egui::{Color32, CursorIcon, Key, Modifiers, Painter, Pos2, Rect, Ui, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::input::mouse::Drag;
use crate::project_notes::editor::model::{self, LineKind, Pos};
use crate::project_notes::editor::reading::words::{Script, Word};
use crate::project_notes::editor::view::{Hit, Layout};
use crate::ui::motion::scroll::ScrollView;
use crate::ui::theme::Theme;

pub use speed::RATES;

/// How long after the user scrolled the view stays where they put it (seconds).
const LEAVE_SCROLL: f64 = 3.0;
/// The current word is left where it is while it's inside this part of the view: this far
/// below the top (points), and above this share of the height.
const CALM_TOP: f32 = 40.0;
const CALM_BOTTOM: f32 = 0.65;
/// Room to scroll below the text while reading, so its end comes clear of the bar
/// (also where the bar sits above the phone's round button).
const ROOM: f32 = 120.0;
/// A word's mark: its corner radius and how far it reaches past the letters at the sides.
const MARK_RADIUS: f32 = 4.0;
const MARK_PAD: f32 = 2.0;
/// How far a heading's mark reaches past its row, above and below.
const HEADING_PAD: f32 = 4.0;
/// The next word's tint, as a share of the accent.
const NEXT_ALPHA: f32 = 0.28;

/// What the keys, the bar and the phone's round button ask of the reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadCommand {
    PlayPause,
    /// The start of this sentence, or of the one before when already near it.
    Previous,
    /// The start of the next sentence.
    Next,
    Faster,
    Slower,
    /// Close it.
    Stop,
}

/// What a control shows of the reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadingState {
    pub playing: bool,
    /// Words per minute, one of [`RATES`].
    pub wpm: u32,
}

/// Whether the view has to go to the current word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    No,
    /// The reading moved on by itself: not right after the user scrolled.
    Follow,
    /// The user went there (a key, a click, Play): at once.
    Go,
}

/// A reading under way.
pub struct Reading {
    script: Script,
    /// The word lit up now.
    current: usize,
    playing: bool,
    /// It ran to the end: Play starts over.
    finished: bool,
    wpm: u32,
    /// When the next word comes; `None` until a frame says what time it is.
    due: Option<f64>,
    /// The text's edit count it was made for.
    edits: u64,
    look: Look,
    /// Where the scroll was left, to notice the user moving it, and when they last did.
    scroll: Option<f32>,
    scrolled_at: f64,
}

impl Reading {
    /// It is going on by itself.
    pub(super) fn playing(&self) -> bool {
        self.playing
    }

    fn command(&mut self, cmd: ReadCommand) {
        match cmd {
            ReadCommand::PlayPause => {
                if !self.playing && self.finished {
                    self.current = self.script.key_from(0).unwrap_or(0);
                    self.finished = false;
                }
                self.playing = !self.playing;
                self.look = if self.playing { Look::Go } else { Look::No };
            }
            ReadCommand::Next => {
                let sentence = self.script.words[self.current].sentence;
                if let Some(next) = self.script.sentences.get(sentence + 1) {
                    self.jump(next.start);
                }
            }
            ReadCommand::Previous => {
                let sentence = self.script.words[self.current].sentence;
                let start = self.script.sentences[sentence].start;
                let near = self.current <= self.script.key_from(start).unwrap_or(start) + 2;
                self.jump(self.script.sentences[if near { sentence.saturating_sub(1) } else { sentence }].start);
            }
            ReadCommand::Faster => self.set_speed(speed::faster(self.wpm)),
            ReadCommand::Slower => self.set_speed(speed::slower(self.wpm)),
            ReadCommand::Stop => {}
        }
        self.due = None;
    }

    fn set_speed(&mut self, wpm: u32) {
        if wpm != self.wpm {
            self.wpm = wpm;
            speed::remember(wpm);
        }
    }

    /// Light up the first word that matters from word `from` on.
    fn jump(&mut self, from: usize) {
        self.current = self.script.key_from(from).unwrap_or(from);
        self.finished = false;
        self.look = Look::Go;
    }

    /// Move on when the current word's time is up; how long until the next one is due.
    fn tick(&mut self, now: f64) -> Option<f64> {
        if !self.playing {
            return None;
        }
        let due = *self.due.get_or_insert(now + self.script.hold(self.current, self.wpm));
        if now < due {
            return Some(due - now);
        }
        let Some(next) = self.script.key_from(self.current + 1) else {
            (self.playing, self.finished, self.due) = (false, true, None);
            return None;
        };
        self.current = next;
        self.look = Look::Follow;
        // On time, the frame's lateness isn't added up; after a gap (the tab was hidden) it
        // goes on from here.
        let from = if now - due < 0.1 { due } else { now };
        let due = from + self.script.hold(next, self.wpm);
        self.due = Some(due);
        Some((due - now).max(0.0))
    }
}

impl Editor {
    /// Start reading the selection. False when it has no word to read (nothing selected,
    /// only code).
    pub fn start_reading(&mut self) -> bool {
        let Some((from, to)) = self.selection() else { return false };
        let kinds = model::classify(&self.lines);
        // What is folded away stays folded, and isn't read.
        let folded = self.hidden_lines();
        let Some(script) = Script::of(&self.lines, &kinds, from, to, |line| folded[line]) else { return false };
        let current = script.key_from(0).unwrap_or(0);
        self.drag = Drag::None;
        self.reveal_caret = false;
        self.reading = Some(Reading {
            script,
            current,
            playing: true,
            finished: false,
            wpm: speed::remembered(),
            due: None,
            edits: self.edits,
            look: Look::Go,
            scroll: None,
            scrolled_at: f64::NEG_INFINITY,
        });
        true
    }

    /// The reading under way, if any.
    pub fn reading(&self) -> Option<ReadingState> {
        self.reading.as_ref().map(|r| ReadingState { playing: r.playing, wpm: r.wpm })
    }

    /// Do `cmd` in the reading under way (nothing without one).
    pub fn reading_command(&mut self, cmd: ReadCommand) {
        let Some(r) = self.reading.as_mut() else { return };
        if cmd == ReadCommand::Stop {
            self.end_reading();
        } else {
            r.command(cmd);
        }
    }

    /// The reading is over, whatever ended it. What was read is no longer selected: typing
    /// right after (a Space meant as pause, too) must not replace it.
    fn end_reading(&mut self) {
        self.reading = None;
        self.clear_selection();
    }

    /// A key while reading: whether it was used. `None` when nothing is being read. The
    /// editor's own keys are swallowed, so none of them edits the note.
    pub fn reading_key(&mut self, key: Key, modifiers: Modifiers) -> Option<bool> {
        self.reading.as_ref()?;
        let cmd = match key {
            _ if modifiers.any() => None,
            Key::Space => Some(ReadCommand::PlayPause),
            Key::ArrowLeft => Some(ReadCommand::Previous),
            Key::ArrowRight => Some(ReadCommand::Next),
            Key::ArrowUp => Some(ReadCommand::Faster),
            Key::ArrowDown => Some(ReadCommand::Slower),
            Key::Escape => Some(ReadCommand::Stop),
            _ => None,
        };
        if let Some(cmd) = cmd {
            self.reading_command(cmd);
            return Some(true);
        }
        Some(Editor::wants(key, modifiers))
    }

    /// While reading, the pointer selects, ticks and folds nothing: a click on a word of the
    /// reading goes on from there. Whether a reading took the pointer.
    pub(super) fn reading_mouse(&mut self, ui: &Ui, rect: Rect, resp: &egui::Response) -> bool {
        let Some(r) = &self.reading else { return false };
        (self.drag, self.hover_line, self.pressed, self.fold_click) = (Drag::None, None, None, None);
        let Some((_, lay)) = &self.view else { return true };
        let origin = Pos2::new(rect.left() + lay.left, rect.top() - self.scroll.pos);
        let pointer = resp.interact_pointer_pos().or_else(|| resp.hover_pos());
        let word = pointer.map(|p| p - origin).and_then(|at| {
            let Some(Hit::Text(pos)) = lay.hit(at) else { return None };
            r.script.words.iter().position(|w| w.line == pos.line && lay.selection_rects(w.start(), w.end()).iter().any(|r| r.contains(at.to_pos2())))
        });
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if word.is_some() { CursorIcon::PointingHand } else { CursorIcon::Default });
        }
        if let (Some(word), Some(r)) = (word.filter(|_| resp.clicked()), self.reading.as_mut()) {
            r.jump(word);
            r.due = None;
        }
        true
    }

    /// This frame of the reading: move on when it's time and scroll to follow, unless the
    /// user has just scrolled (where they go themselves is shown at once). Returns the room to
    /// scroll below the text.
    pub(super) fn follow_reading(&mut self, ui: &Ui, rect: Rect) -> f32 {
        if self.reading.as_ref().is_some_and(|r| r.edits != self.edits) {
            // The text changed under it (on disk).
            self.end_reading();
            ui.ctx().request_repaint();
        }
        let (Some(r), Some((_, lay))) = (self.reading.as_mut(), &self.view) else { return 0.0 };
        let now = ui.input(|i| i.time);
        let max = ScrollView::max_offset(lay.height + ROOM, rect.height());
        if r.scroll.is_some_and(|at| (at.min(max) - self.scroll.target).abs() > 0.5) {
            r.scrolled_at = now;
        }
        if let Some(wait) = r.tick(now) {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        let look = std::mem::replace(&mut r.look, Look::No);
        if look == Look::Go {
            // They're done looking elsewhere: the words after this one are followed too.
            r.scrolled_at = f64::NEG_INFINITY;
        }
        if look != Look::No && now - r.scrolled_at > LEAVE_SCROLL {
            let word = &r.script.words[r.current];
            let at = lay.caret_rect(word.line, word.cols.start);
            let view = self.scroll.target;
            if at.top() < view + CALM_TOP || at.bottom() > view + rect.height() * CALM_BOTTOM {
                self.scroll.ease_to((at.center().y - rect.height() / 2.0).clamp(0.0, max));
            }
        }
        r.scroll = Some(self.scroll.target);
        ROOM
    }

    /// The current word's mark and the next one's tint, to go under the text.
    pub(super) fn paint_reading_marks(&self, p: &Painter, origin: Pos2, t: &Theme) {
        let (Some(r), Some((_, lay))) = (&self.reading, &self.view) else { return };
        let next = r.script.key_from(r.current + 1).map(|w| (w, t.accent.gamma_multiply(NEXT_ALPHA)));
        for (word, fill) in std::iter::once((r.current, t.accent)).chain(next) {
            for rect in marks(lay, &r.script.words[word], origin) {
                p.rect_filled(rect, MARK_RADIUS * lay.zoom, fill);
            }
        }
    }

    /// The current word again, over the text, in a colour that reads on its mark.
    pub(super) fn paint_reading_word(&self, p: &Painter, origin: Pos2, t: &Theme) {
        let (Some(r), Some((_, lay))) = (&self.reading, &self.view) else { return };
        let w = &r.script.words[r.current];
        let Some(v) = lay.lines.get(w.line) else { return };
        let color = ink_on(t.accent);
        for rect in marks(lay, w, origin) {
            let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
            let line_at = origin + Vec2::new(v.x, v.top);
            let cells = v.table.iter().flat_map(|t| &t.cells).map(|c| (line_at + c.at + Vec2::new(0.0, c.drop), &c.galley));
            let text_at = v.text_at(origin, p.pixels_per_point());
            for (at, galley) in v.galley.iter().map(|g| (text_at, g)).chain(cells) {
                if Rect::from_min_size(at, galley.size()).intersects(rect) {
                    p.add(TextShape::new(at, galley.clone(), color).with_override_text_color(color));
                }
            }
        }
    }
}

/// Where word `w` is marked on screen, a rect for each row it is on.
fn marks(lay: &Layout, w: &Word, origin: Pos2) -> Vec<Rect> {
    // A heading's rows are tighter than its letters: the tail of a `p` reaches out of them.
    let heading = lay.lines.get(w.line).is_some_and(|v| matches!(v.kind, LineKind::Heading(_)));
    let grow = Vec2::new(MARK_PAD, if heading { HEADING_PAD } else { -1.0 }) * lay.zoom;
    lay.selection_rects(w.start(), w.end()).into_iter().map(|r| r.translate(origin.to_vec2()).expand2(grow)).collect()
}

/// Near black or white, whichever reads better on `fill`.
fn ink_on(fill: Color32) -> Color32 {
    let light = 0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if light > 128.0 { Color32::from_rgb(20, 16, 14) } else { Color32::WHITE }
}

impl Word {
    fn start(&self) -> Pos {
        Pos::new(self.line, self.cols.start)
    }

    fn end(&self) -> Pos {
        Pos::new(self.line, self.cols.end)
    }
}
