//! Rules that hold whatever is done to a note, checked over random edits, keys, clicks and touches:
//!
//! 1. every line that was in sight and still exists is still in sight;
//! 2. only a click on an arrow or dots, or putting the caret or changed text inside a fold, changes
//!    what is folded;
//! 3. what was typed is drawn;
//! 4. a release never acts on a line other than the one pressed.
//!
//! The same seeds run each time. `NOTE_RULE_SEEDS=2000` runs more of them, and
//! `NOTE_RULE_SEED=17` only that one, printing its steps.

use egui::text::CCursor;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::fold;
use crate::project_notes::editor::model::{self, LineKind, Pos};
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Hit;

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };
const ALT: Modifiers = Modifiers { alt: true, ..Modifiers::NONE };
const COMMAND: Modifiers = Modifiers { ctrl: !cfg!(target_os = "macos"), mac_cmd: cfg!(target_os = "macos"), command: true, ..Modifiers::NONE };
const COMMAND_SHIFT: Modifiers = Modifiers { shift: true, ..COMMAND };

const SEEDS: u64 = 160;
const STEPS: usize = 24;
const WIDTHS: [f32; 4] = [360.0, 360.0, 800.0, 1100.0];
const ZOOMS: [f32; 5] = [1.0, 1.0, 1.5, 2.0, 3.0];

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// `@` becomes a number, so most lines are told apart by their text.
const LINES: [&str; 28] = [
    "# H@",
    "# H@",
    "## H@",
    "## H@",
    "### H@ **b**",
    "# Same",
    "- i@",
    "- i@",
    "  - c@",
    "  - c@ `x`",
    "    - d@",
    "      - e@",
    "        - [ ] f@",
    "          - g@",
    "            1. h@",
    "- [ ] t@",
    "  - [x] t@",
    "1. n@",
    "  under@",
    "p@",
    "p@ **bold** -> [l](http://u.v/w) end",
    "same",
    "> q@",
    "",
    "",
    "---",
    "```",
    "long@ words that wrap over a narrow pane and then some",
];

fn line(r: &mut Rng, n: &mut usize) -> String {
    *n += 1;
    r.pick(&LINES).replace('@', &n.to_string())
}

/// What a line in the note is told by: its text, when no other line has the same.
fn only(lines: &[String], text: &str) -> Option<usize> {
    let mut at = lines.iter().enumerate().filter(|(_, l)| *l == text).map(|(i, _)| i);
    at.next().filter(|_| at.next().is_none() && !text.trim().is_empty())
}

/// The note as a frame showed it.
struct State {
    lines: Vec<String>,
    ids: Vec<u64>,
    kinds: Vec<LineKind>,
    hidden: Vec<bool>,
    fold: Vec<Option<bool>>,
    /// What was selected is in more than one line.
    lines_selected: bool,
}

impl State {
    fn of(e: &Editor) -> State {
        let lay = e.layout().expect("laid out");
        State {
            lines: e.lines.clone(),
            ids: e.ids.clone(),
            kinds: model::classify(&e.lines),
            hidden: lay.lines.iter().map(|v| v.hidden).collect(),
            fold: lay.lines.iter().map(|v| v.fold).collect(),
            lines_selected: e.selection().is_some_and(|(a, b)| a.line < b.line),
        }
    }
}

/// Which folds an action may change.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Allowed {
    /// None: it moves the caret, selects or scrolls.
    None,
    /// The one of the line clicked, and it must.
    Toggle(usize),
    /// Those the caret or changed text is in.
    Edit,
    /// More than one key without a frame between: only rule 1 is checked.
    Many,
}

fn check(e: &Editor, was: &State, allowed: Allowed) {
    let now = State::of(e);
    let selection = e.selection();
    if selection.is_none() {
        assert!(!now.hidden[e.caret.line], "the caret is out of sight");
    }
    for (i, text) in was.lines.iter().enumerate() {
        let (Some(_), Some(n)) = (only(&was.lines, text), only(&now.lines, text)) else { continue };
        // A fold whose own line was code until a fence above it was closed is back.
        let back = |f: usize| {
            let was_code = was.ids.iter().position(|id| *id == now.ids[f]).is_some_and(|o| was.kinds[o] == LineKind::Code);
            was_code && now.fold[f] == Some(true) && fold::fold_range(&now.lines, &now.kinds, f).is_some_and(|r| r.contains(&n))
        };
        // Rule 1.
        if !was.hidden[i] && !matches!(allowed, Allowed::Toggle(_)) {
            assert!(!now.hidden[n] || (0..n).any(back), "{text:?} went out of sight");
        }
        // Rule 2.
        let (Some(before), Some(after)) = (was.fold[i], now.fold[n]) else { continue };
        match allowed {
            Allowed::Toggle(l) => assert_eq!(after != before, l == i, "the fold of {text:?}"),
            Allowed::None => assert_eq!(after, before, "the fold of {text:?}"),
            Allowed::Many => {}
            Allowed::Edit if after == before => {}
            // Two lines made one, which only reads like the one that was folded.
            Allowed::Edit if was.lines_selected && n == e.caret.line => assert!(!after, "{text:?} was folded by an edit"),
            Allowed::Edit => {
                assert!(!after, "{text:?} was folded by an edit");
                let inside = fold::fold_range(&now.lines, &now.kinds, n).expect("it folds");
                let caret = inside.contains(&e.caret.line) || e.anchor.is_some_and(|a| inside.contains(&a.line));
                // The lines in it aren't those from before: one was put in, changed or taken out, or was
                // in sight then.
                let mut old: Vec<&String> = fold::fold_range(&was.lines, &was.kinds, i).map_or(Vec::new(), |r| was.lines[r].iter().collect());
                let new = now.lines[inside].iter().any(|l| old.iter().position(|o| *o == l).map(|k| old.swap_remove(k)).is_none());
                assert!(caret || new || !old.is_empty(), "{text:?} was opened for nothing in {:#?}", now.lines);
            }
        }
    }
    let lay = e.layout().expect("laid out");
    for (l, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden) {
        assert!(lay.width - v.x >= 0.25 * lay.width, "line {l} has no room: its text is from {} of {}", v.x, lay.width);
    }
    for (l, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden && v.fold.is_some()) {
        let hit = lay.hit(Vec2::new(v.x + 1.0, v.top + v.pitch / 2.0));
        assert!(!matches!(hit, Some(Hit::Fold(_))), "the arrow of line {l} is over its text");
    }
}

/// Rule 3, for `typed` just put in before the caret: it is painted there.
fn check_drawn(rig: &Rig, e: &Editor, typed: char) {
    let Pos { line, col } = e.caret;
    let lay = e.layout().expect("laid out");
    let v = &lay.lines[line];
    // Drawn as a checkbox or a quote's bar.
    if v.marker >= col && matches!(v.kind, LineKind::Task { .. } | LineKind::Quote) && v.lead.is_none() {
        return;
    }
    let caret = lay.caret_rect(line, col).translate(Vec2::new(lay.left, -e.scroll.pos));
    // At a row's start, what was typed ends the one before.
    let wrapped = caret.left() <= lay.left + v.x + 0.5 && col > v.marker;
    let drawn = rig.painted.iter().any(|(at, g)| {
        g.job.text.chars().enumerate().any(|(i, c)| {
            let left = *at + g.pos_from_cursor(CCursor { index: i, prefer_next_row: true }).min.to_vec2();
            let right = *at + g.pos_from_cursor(CCursor { index: i + 1, prefer_next_row: false }).min.to_vec2();
            let here = wrapped || (right.x - caret.left()).abs() < 1.5 && right.y < caret.bottom() && right.y > caret.top() - caret.height();
            c == typed && here && left.x >= -0.5 && right.x <= rig.width + 0.5
        })
    });
    assert!(drawn, "{typed:?} is not drawn at {caret:?}");
}

/// Every heading that is only its marker shows it, on screen.
fn check_markers(rig: &Rig, e: &Editor) {
    let lay = e.layout().expect("laid out");
    for (l, v) in lay.lines.iter().enumerate() {
        let on_screen = v.top - e.scroll.pos > 0.0 && v.top + v.height - e.scroll.pos < 600.0;
        if !v.hidden && on_screen && matches!(v.kind, LineKind::Heading(_)) && v.marker == v.len {
            assert!(rig.painted.iter().any(|(_, g)| g.job.text == e.lines[l]), "{:?} is not drawn", e.lines[l]);
        }
    }
}

/// Frames until nothing scrolls.
fn settle(rig: &mut Rig, e: &mut Editor) {
    for _ in 0..60 {
        let was = e.scroll.pos;
        rig.frame(e, vec![]);
        rig.frame(e, vec![]);
        if e.scroll.pos == was {
            return;
        }
    }
}

/// Where `line` is on screen, the pane's width and the zoom.
fn place(rig: &Rig, e: &Editor, line: usize) -> (f32, f32, f32) {
    (e.layout().expect("laid out").lines[line].top - e.scroll.pos, rig.width, rig.zoom)
}

fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
}

/// The note as something else saved it.
fn reloaded(r: &mut Rng, e: &Editor, n: &mut usize) -> String {
    let mut lines = e.lines.clone();
    for _ in 0..1 + r.below(2) {
        let at = r.below(lines.len());
        match r.below(3) {
            0 => lines.insert(at, line(r, n)),
            1 if lines.len() > 1 => drop(lines.remove(at)),
            _ => lines[at] = line(r, n),
        }
    }
    lines.join("\n")
}

/// Where a click goes: often on an arrow, dots, a box or a text's start; at times where the last was.
fn aim(r: &mut Rng, rig: &Rig, e: &Editor, last: Option<Pos2>) -> Pos2 {
    if let Some(at) = last.filter(|p| p.x < rig.width - 14.0 && r.below(3) == 0) {
        return at;
    }
    let lay = e.layout().expect("laid out");
    let end = lay.lines.iter().filter(|v| !v.hidden).map(|v| v.top + v.height).fold(0.0, f32::max) - e.scroll.pos;
    if end < 560.0 && r.below(6) == 0 {
        return Pos2::new(rig.width / 2.0, end + 30.0);
    }
    let mut spots = Vec::new();
    for (i, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden) {
        spots.extend(lay.fold_arrow(i).map(|a| a.center()));
        spots.extend(lay.fold_dots(i).map(|a| a.center()));
        spots.extend(v.checkbox().map(|a| a.center()));
        spots.push(Pos2::new(v.x + 1.0, v.top + v.pitch / 2.0));
    }
    let on_screen: Vec<Pos2> = spots
        .iter()
        .map(|p| *p + Vec2::new(lay.left, -e.scroll.pos))
        .filter(|p| p.y > 1.0 && p.y < 599.0 && p.x > 0.0 && p.x < rig.width - 14.0)
        .collect();
    if on_screen.is_empty() || r.below(4) == 0 {
        return Pos2::new(1.0 + r.below(rig.width as usize - 15) as f32, 1.0 + r.below(598) as f32);
    }
    r.pick(&on_screen)
}

/// The last click on an arrow: the same place is still that arrow's until something changes.
#[derive(Clone)]
struct Arrow {
    at: Pos2,
    line: usize,
    edits: u64,
    folds: u64,
    /// Where the line was on screen, in what pane, at what zoom.
    place: (f32, f32, f32),
}

struct Run {
    r: Rng,
    rig: Rig,
    e: Editor,
    /// Lines made so far.
    n: usize,
    last: Option<Pos2>,
    /// Where a run of clicks started, and on which line: a double click takes the word it first
    /// pressed, though the note scrolled between.
    first: Option<(Pos2, usize)>,
    arrow: Option<Arrow>,
    /// The next press is where the last one was.
    again: bool,
}

impl Run {
    fn new(seed: u64) -> Run {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut rig = Rig::new();
        rig.width = r.pick(&WIDTHS);
        rig.zoom = r.pick(&ZOOMS);
        rig.touch = rig.width == 360.0 || r.below(3) == 0;
        rig.focused = r.below(3) > 0;
        let mut n = 0;
        let mut lines: Vec<String> = (0..2 + r.below(12)).map(|_| line(&mut r, &mut n)).collect();
        if r.below(3) == 0 {
            // A list as deep as it goes.
            let marker = r.pick(&["- ", "- [ ] ", "1. "]);
            lines.extend((0..3 + r.below(5)).map(|k| format!("{}{marker}deep{k}", "  ".repeat(k))));
        }
        let mut e = Editor::new(&lines.join("\n"));
        for l in 0..lines.len() {
            if r.below(3) > 0 {
                e.toggle_fold(l);
            }
        }
        settle(&mut rig, &mut e);
        Run { r, rig, e, n, last: None, first: None, arrow: None, again: false }
    }

    /// One key; whether it can edit.
    fn key(&mut self) -> bool {
        const MOVES: [Key; 8] = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End, Key::PageUp, Key::PageDown];
        const EDITS: [(Key, Modifiers); 14] = [
            (Key::Backspace, NONE),
            (Key::Backspace, NONE),
            (Key::Backspace, NONE),
            (Key::Backspace, ALT),
            (Key::Delete, NONE),
            (Key::Delete, NONE),
            (Key::Delete, ALT),
            (Key::Enter, NONE),
            (Key::Enter, NONE),
            (Key::Tab, NONE),
            (Key::Tab, SHIFT),
            (Key::Z, COMMAND),
            (Key::Z, COMMAND),
            (Key::Z, COMMAND_SHIFT),
        ];
        if self.r.below(2) == 0 {
            let (key, mods) = if self.r.below(12) == 0 {
                (Key::A, COMMAND)
            } else {
                (self.r.pick(&MOVES), self.r.pick(&[NONE, NONE, SHIFT, ALT, COMMAND, COMMAND_SHIFT]))
            };
            self.say(&format!("{key:?} {mods:?}"));
            let caret = self.e.caret;
            self.e.key(key, mods);
            if mods.shift {
                let on = matches!(key, Key::ArrowRight | Key::ArrowDown | Key::End | Key::PageDown);
                assert!(if on { self.e.caret >= caret } else { self.e.caret <= caret }, "{key:?} took {caret:?} to {:?}", self.e.caret);
            }
            return false;
        }
        let (key, mods) = self.r.pick(&EDITS);
        self.say(&format!("{key:?} {mods:?}"));
        self.e.key(key, mods);
        true
    }

    fn say(&self, what: &str) {
        eprintln!("  {what}  (caret {:?}, anchor {:?})", self.e.caret, self.e.anchor);
    }

    /// Put the caret somewhere, often at a line's start or end.
    fn place(&mut self) {
        let l = self.r.below(self.e.lines.len());
        let len = model::line_len(&self.e.lines, l);
        let col = [0, len, len.min(2), self.r.below(len + 1)][self.r.below(4)];
        self.e.set_caret(l, col);
    }

    /// Another zoom or pane width.
    fn resize(&mut self, was: &State) {
        if self.r.below(2) == 0 {
            self.rig.zoom = self.r.pick(&ZOOMS);
        } else {
            self.rig.width = self.r.pick(&WIDTHS);
        }
        self.say(&format!("{} wide, zoom {}", self.rig.width, self.rig.zoom));
        self.rig.frame(&mut self.e, vec![]);
        check(&self.e, was, Allowed::None);
    }

    fn step(&mut self) {
        let was = State::of(&self.e);
        // After a click on an arrow, often one in the same place once the lines have moved.
        if self.arrow.is_some() && self.r.below(3) == 0 {
            if self.r.below(3) > 0 {
                self.resize(&was);
            } else {
                self.place();
                self.say("the caret is put somewhere");
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Edit);
            }
            settle(&mut self.rig, &mut self.e);
            self.again = true;
            let was = State::of(&self.e);
            self.gesture(&was);
            return settle(&mut self.rig, &mut self.e);
        }
        match self.r.below(22) {
            0..=4 => {
                self.rig.focused = true;
                let edits = self.key();
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, if edits { Allowed::Edit } else { Allowed::None });
            }
            5..=7 => self.type_text(&was),
            8 => {
                self.say("keys without a frame between");
                self.rig.focused = true;
                for _ in 0..2 + self.r.below(3) {
                    self.key();
                }
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Many);
            }
            9 => {
                self.place();
                self.say("the caret is put somewhere");
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Edit);
            }
            10 => {
                let what = self.r.below(5);
                self.say(&format!("menu action {what}"));
                match what {
                    0 => self.e.select_all(),
                    1 => self.e.clear_selection(),
                    2 => self.e.select_line(),
                    3 => drop(self.e.cut()),
                    _ => {
                        let text: Vec<String> = (0..1 + self.r.below(3)).map(|_| line(&mut self.r, &mut self.n)).collect();
                        // (Not a line the note can have: it would be taken for that one.)
                        let text: Vec<String> = text.into_iter().filter(|l| !l.to_lowercase().contains("same")).collect();
                        self.e.paste(&(text.join("\n") + self.r.pick(&["", "\n"])));
                    }
                }
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, if what < 3 { Allowed::None } else { Allowed::Edit });
            }
            11 => {
                let text = reloaded(&mut self.r, &self.e, &mut self.n);
                self.say(&format!("reloaded as {text:?}"));
                self.e.set_text(&text);
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Edit);
            }
            12 | 13 => self.resize(&was),
            _ => self.gesture(&was),
        }
        settle(&mut self.rig, &mut self.e);
        check_markers(&self.rig, &self.e);
    }

    /// Text typed a character at a time, often on a line of its own.
    fn type_text(&mut self, was: &State) {
        self.rig.focused = true;
        if self.r.below(3) == 0 {
            let empty: Vec<usize> = (0..was.lines.len()).filter(|l| was.lines[*l].is_empty() && !was.hidden[*l]).collect();
            if !empty.is_empty() {
                self.e.set_caret(self.r.pick(&empty), 0);
            }
        }
        let text =
            self.r.pick(&["#", "##", "# ", "# T", "- ", "- a", "```", "x", " ", "->", "**b**", "`c`", "\n", "k\nl", "1. ", "> q", "- [ ] ", "---"]);
        self.say(&format!("type {text:?}"));
        let whole = self.r.below(4) == 0;
        let parts: Vec<String> = if whole { vec![text.to_owned()] } else { text.chars().map(String::from).collect() };
        for part in parts {
            let was = State::of(&self.e);
            self.e.insert_text(&part);
            self.rig.frame(&mut self.e, vec![]);
            self.rig.frame(&mut self.e, vec![]);
            check(&self.e, &was, Allowed::Edit);
            settle(&mut self.rig, &mut self.e);
            if let Some(c) = part.chars().last().filter(|c| !c.is_whitespace()) {
                check_drawn(&self.rig, &self.e, c);
            }
        }
    }

    /// A press, perhaps a move, and the release; at times the pane gets the keyboard or the note is
    /// reloaded between.
    fn gesture(&mut self, was: &State) {
        let (finger, kind) = (self.rig.touch && self.r.below(4) > 0, self.r.below(8));
        let shift = !finger && self.r.below(8) == 0;
        let again = std::mem::take(&mut self.again);
        let at = match self.last.filter(|p| again && p.x < self.rig.width - 14.0) {
            Some(at) => at,
            None => aim(&mut self.r, &self.rig, &self.e, self.last),
        };
        let mods = if shift { SHIFT } else { NONE };
        if !finger {
            self.rig.frame(&mut self.e, vec![Event::PointerMoved(at)]);
        }
        let lay = self.e.layout().expect("laid out");
        let point = Vec2::new(at.x - lay.left, at.y + self.e.scroll.pos);
        let text = self.e.text();
        let same = self.arrow.take().filter(|a| {
            a.at.distance(at) <= 6.0 && a.edits == self.e.edits && a.folds == self.e.folds.rev() && {
                let now = place(&self.rig, &self.e, a.line);
                (now.0 - a.place.0).abs() < 0.5 && (now.1, now.2) == (a.place.1, a.place.2)
            }
        });
        let hit = same.as_ref().map(|a| Hit::Fold(a.line)).or(lay.hit(point));
        // The Copy button of a code block takes its own clicks.
        let copies = lay.block_code.iter().enumerate().any(|(b, c)| !c.is_empty() && lay.copy_button(b).expand(2.0).contains(point.to_pos2()));
        let first = self.first.filter(|(p, _)| p.distance(at) <= 6.0);
        self.first = first.or(match hit {
            Some(Hit::Text(p)) => Some((at, p.line)),
            _ => None,
        });
        let below = lay.lines.iter().all(|v| v.hidden || v.top + v.height < point.y);
        let last_shown = was.hidden.iter().rposition(|h| !h).unwrap_or(0);
        let (selected, menus) = (self.e.selection(), self.rig.menus);
        self.say(&format!("press {hit:?} at {at:?}, kind {kind}, finger {finger}, shift {shift}"));
        if finger {
            self.rig.touch(&mut self.e, TouchPhase::Start, at);
        } else {
            self.rig.frame(&mut self.e, vec![button(at, true, mods)]);
        }
        self.rig.focused |= self.r.below(4) > 0;
        self.rig.frame(&mut self.e, vec![]);
        let (mut to, mut reload, mut held) = (at, None, false);
        match kind {
            0 | 1 => {
                to = aim(&mut self.r, &self.rig, &self.e, None);
                // (This near, it is a click.)
                to = if to.distance(at) < 12.0 { at } else { to };
                for k in 1..=4 {
                    let p = at + (to - at) * (k as f32 / 4.0);
                    if finger {
                        self.rig.touch(&mut self.e, TouchPhase::Move, p);
                    } else {
                        self.rig.frame(&mut self.e, vec![Event::PointerMoved(p)]);
                    }
                }
            }
            2 if finger => {
                held = true;
                for _ in 0..20 {
                    self.rig.frame(&mut self.e, vec![]);
                }
            }
            3 => {
                let new = reloaded(&mut self.r, &self.e, &mut self.n);
                self.say(&format!("reloaded as {new:?}"));
                self.e.set_text(&new);
                if self.r.below(2) == 0 {
                    self.rig.frame(&mut self.e, vec![]);
                }
                reload = Some(self.e.text());
            }
            _ => {}
        }
        let caret = self.e.caret;
        let at_press = match hit {
            Some(Hit::Fold(l)) if reload.is_none() => place(&self.rig, &self.e, l),
            _ => (0.0, 0.0, 0.0),
        };
        if finger {
            self.rig.touch(&mut self.e, TouchPhase::End, to);
        } else {
            self.rig.frame(&mut self.e, vec![button(to, false, mods)]);
        }
        self.rig.frame(&mut self.e, vec![]);
        self.last = Some(to);
        // Rule 4.
        if let Some(new) = reload {
            assert_eq!(self.e.text(), new, "a release changed a reloaded note");
            if self.e.selection().is_none() {
                assert_eq!(self.e.caret.line, caret.line, "a release moved the caret in a reloaded note");
            }
            return check(&self.e, was, Allowed::Edit);
        }
        let click = to == at && !held && !copies;
        if click && matches!(hit, Some(Hit::Box(_) | Hit::Fold(_) | Hit::Dots(_))) {
            let now = self.e.selection();
            assert!(now.is_none() || now == selected, "a click on no text selected {now:?}");
            assert_eq!(self.rig.menus, menus, "a click on no text asked for the menu");
        }
        match hit {
            Some(Hit::Box(l)) if click => {
                let changed: Vec<usize> = (0..was.lines.len()).filter(|i| was.lines[*i] != self.e.lines[*i]).collect();
                assert_eq!(changed, [l], "the box pressed is ticked");
                check(&self.e, was, Allowed::None);
            }
            Some(Hit::Fold(l) | Hit::Dots(l)) if click => {
                assert_eq!(self.e.text(), text);
                check(&self.e, was, Allowed::Toggle(l));
                if matches!(hit, Some(Hit::Fold(_))) {
                    self.arrow = Some(Arrow { at, line: l, edits: self.e.edits, folds: self.e.folds.rev(), place: at_press });
                }
            }
            _ => {
                assert_eq!(self.e.text(), text, "it edits nothing");
                check(&self.e, was, Allowed::None);
                if let (Some(Hit::Text(p)), true) = (hit, click) {
                    let line = self.e.caret.line;
                    assert!(line == p.line || first.is_some_and(|(_, l)| l == line), "line {} was pressed, the caret is in {line}", p.line);
                }
                if held && below && !copies && matches!(hit, Some(Hit::Text(_))) {
                    let end = Pos::new(last_shown, model::line_len(&self.e.lines, last_shown));
                    assert_eq!(self.e.caret, end, "a long press below the text");
                }
            }
        }
    }
}

fn run(seed: u64) {
    // (Shown only when the seed fails.)
    let mut run = Run::new(seed);
    eprintln!(
        "seed {seed}: {} wide, zoom {}, touch {}, folded {:?}\n{}",
        run.rig.width,
        run.rig.zoom,
        run.rig.touch,
        State::of(&run.e).hidden,
        run.e.text()
    );
    for _ in 0..STEPS {
        run.step();
    }
}

/// A quarter of the seeds, so the quarters run beside each other.
fn quarter(q: u64) {
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    if let Some(seed) = number("NOTE_RULE_SEED") {
        if seed % 4 == q {
            run(seed);
        }
        return;
    }
    for seed in (0..number("NOTE_RULE_SEEDS").unwrap_or(SEEDS)).filter(|s| s % 4 == q) {
        run(seed);
    }
}

#[test]
fn the_rules_hold_1() {
    quarter(0);
}

#[test]
fn the_rules_hold_2() {
    quarter(1);
}

#[test]
fn the_rules_hold_3() {
    quarter(2);
}

#[test]
fn the_rules_hold_4() {
    quarter(3);
}
