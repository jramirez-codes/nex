//! The lines an agent changed: highlighted until they have been read.

use std::collections::{HashMap, HashSet};

use egui::{Color32, Event, Pos2, Vec2};
use nex_host::notes::{FreshLine, line_hash};

use super::{Rig, layout_of};
use crate::project_notes::editor::Editor;

/// Random numbers (xorshift), the same for the same seed.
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

/// What the index would say of lines `at` of the editor's text.
fn fresh(e: &Editor, at: &[usize]) -> Vec<FreshLine> {
    let hash = |line: usize| line_hash(&e.lines[line]);
    at.iter().map(|&line| FreshLine { line, hash: hash(line), id: hash(line) }).collect()
}

/// The ids [`fresh`] gives lines `at`.
fn ids(e: &Editor, at: &[usize]) -> Vec<u64> {
    fresh(e, at).iter().map(|f| f.id).collect()
}

/// An editor on `text` with lines `at` marked, after two frames.
fn marked(rig: &mut Rig, text: &str, at: &[usize]) -> Editor {
    let mut e = Editor::new(text);
    e.set_fresh(&fresh(&e, at));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    e
}

/// The user is there for `seconds`: frames with the pointer stirring.
fn watch(rig: &mut Rig, e: &mut Editor, seconds: f64) {
    for i in 0..(seconds / 0.05).round() as usize {
        rig.frame(e, vec![Event::PointerMoved(Pos2::new(2.0 + (i % 2) as f32, 590.0))]);
    }
}

/// The last frame's fills as wide as the text column.
fn fills(rig: &Rig, e: &Editor) -> Vec<(egui::Rect, Color32)> {
    let width = layout_of(e).width;
    rig.filled.iter().copied().filter(|(r, c)| (r.width() - width).abs() < 0.1 && *c != Color32::TRANSPARENT).collect()
}

/// The lines the last frame highlighted in full.
fn highlighted(rig: &Rig, e: &Editor) -> Vec<usize> {
    let full = rig.theme.green.gamma_multiply(0.12);
    let fills = fills(rig, e);
    let lines = layout_of(e).lines.iter().enumerate().filter(|(_, l)| !l.hidden);
    lines
        .filter(|(_, l)| {
            let y = l.top + l.height / 2.0 - e.scroll.pos;
            fills.iter().any(|(r, c)| *c == full && r.y_range().contains(y))
        })
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn marked_lines_are_highlighted_and_the_text_is_left_alone() {
    let mut rig = Rig::new();
    let text = "# Title\n\none\ntwo\nthree";
    let mut e = Editor::new(text);
    e.set_caret(3, 1);
    let mut lines = fresh(&e, &[2, 4]);
    lines.push(FreshLine { line: 3, hash: line_hash("something else"), id: 1 });
    lines.push(FreshLine { line: 99, hash: line_hash("two"), id: 2 });
    e.set_fresh(&lines);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    assert_eq!(highlighted(&rig, &e), [2, 4]);
    assert_eq!(e.text(), text);
    assert!(!e.take_changed());
    assert_eq!(e.caret(), (3, 1));
}

#[test]
fn neighbouring_marked_lines_make_one_block_over_blank_lines() {
    let mut rig = Rig::new();
    let e = marked(&mut rig, "one\ntwo\n\nfour\nfive\nsix", &[0, 1, 3, 5]);
    assert_eq!(fills(&rig, &e).len(), 2);
    assert_eq!(highlighted(&rig, &e), [0, 1, 2, 3, 5]);
}

#[test]
fn a_line_read_in_a_focused_pane_goes_and_is_reported_once() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "# Title\none two", &[1]);
    watch(&mut rig, &mut e, 3.0);
    assert_eq!(highlighted(&rig, &e), [1]);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    watch(&mut rig, &mut e, 1.0);
    assert_eq!(highlighted(&rig, &e), [] as [usize; 0]);
    assert_eq!(e.take_read(), ids(&e, &[1]));
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
}

#[test]
fn nothing_is_read_in_an_unfocused_pane() {
    let mut rig = Rig::new();
    rig.focused = false;
    let mut e = marked(&mut rig, "one", &[0]);
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    assert_eq!(highlighted(&rig, &e), [0]);
}

#[test]
fn a_line_scrolled_out_of_view_is_read_once_scrolled_to() {
    let mut rig = Rig::new();
    let text: Vec<String> = (0..80).map(|i| format!("line {i}")).collect();
    let mut e = marked(&mut rig, &text.join("\n"), &[70]);
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    e.set_caret(70, 0);
    watch(&mut rig, &mut e, 6.0);
    assert_eq!(e.take_read(), ids(&e, &[70]));
}

#[test]
fn a_folded_away_line_is_not_read() {
    let mut rig = Rig::new();
    let mut e = Editor::new("# One\nhidden\n# Two");
    e.toggle_fold(0);
    e.set_fresh(&fresh(&e, &[1]));
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    e.toggle_fold(0);
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), ids(&e, &[1]));
}

#[test]
fn someone_who_walked_away_reads_nothing_until_they_are_back() {
    let mut rig = Rig::new();
    let mut e = Editor::new("one");
    rig.frame(&mut e, vec![]);
    rig.time += 61.0;
    e.set_fresh(&fresh(&e, &[0]));
    for _ in 0..200 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.take_read(), [] as [u64; 0]);
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), ids(&e, &[0]));
}

#[test]
fn typing_on_a_marked_line_makes_it_the_users_even_after_undo() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo", &[1]);
    let was = ids(&e, &[1]);
    e.set_caret(1, 3);
    e.insert_text("!");
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "one\ntwo");
    assert_eq!(highlighted(&rig, &e), [] as [usize; 0]);
    watch(&mut rig, &mut e, 10.0);
    // With nothing left to save, only this tells the index.
    assert_eq!(e.take_read_and_mine(), (vec![], was));
}

#[test]
fn ticking_a_marked_task_ends_its_highlight() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\n- [ ] task", &[1]);
    let lay = layout_of(&e);
    let at = lay.lines[1].checkbox().expect("a checkbox").center() + Vec2::new(lay.left, -e.scroll.pos);
    let was = ids(&e, &[1]);
    rig.click(&mut e, at);
    assert_eq!(e.text(), "one\n- [x] task");
    assert_eq!(highlighted(&rig, &e), [] as [usize; 0]);
    watch(&mut rig, &mut e, 1.0);
    rig.click(&mut e, at);
    assert_eq!(e.text(), "one\n- [ ] task");
    watch(&mut rig, &mut e, 10.0);
    assert_eq!(e.take_read_and_mine(), (vec![], was));
}

#[test]
fn edits_elsewhere_leave_the_highlight_on_its_line() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo", &[1]);
    e.set_caret(0, 3);
    e.insert_text("!");
    e.enter();
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "one!\n\ntwo");
    assert_eq!(highlighted(&rig, &e), [2]);
}

#[test]
fn a_re_read_keeps_the_time_already_read() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one two", &[0]);
    watch(&mut rig, &mut e, 2.5);
    e.set_text("above\none two");
    e.set_fresh(&fresh(&e, &[1]));
    watch(&mut rig, &mut e, 1.2);
    assert_eq!(e.take_read(), ids(&e, &[1]));
}

#[test]
fn a_long_block_takes_longer_but_thirty_seconds_at_most() {
    for (words, before, after) in [(40, 12.5, 1.0), (500, 29.5, 1.0)] {
        let mut rig = Rig::new();
        let mut e = marked(&mut rig, &vec!["a"; words].join(" "), &[0]);
        watch(&mut rig, &mut e, before);
        assert_eq!(e.take_read(), [] as [u64; 0], "{words} words");
        watch(&mut rig, &mut e, after);
        assert_eq!(e.take_read().len(), 1, "{words} words");
    }
}

#[test]
fn a_read_line_fades_with_animations_on() {
    let mut rig = Rig::new();
    rig.animate = true;
    let mut e = marked(&mut rig, "one", &[0]);
    let full = rig.theme.green.gamma_multiply(0.12);
    let mut read = Vec::new();
    while read.is_empty() {
        watch(&mut rig, &mut e, 0.05);
        read = e.take_read();
        assert!(rig.time < 10.0);
    }
    watch(&mut rig, &mut e, 0.2);
    let fading = fills(&rig, &e);
    assert_eq!(fading.len(), 1);
    assert!(fading[0].1.a() < full.a());
    watch(&mut rig, &mut e, 0.4);
    assert_eq!(fills(&rig, &e), []);
}

#[test]
fn a_reload_that_drops_a_line_says_nothing_of_it() {
    let mut rig = Rig::new();
    let mut e = marked(&mut rig, "one\ntwo", &[1]);
    e.set_text("one");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.take_read_and_mine(), (vec![], vec![]));
}

#[test]
fn a_line_taller_than_the_pane_is_read_once_all_of_it_was_on_screen() {
    let mut rig = Rig::new();
    rig.width = 400.0;
    let mut e = marked(&mut rig, &"word ".repeat(1500), &[0]);
    let height = layout_of(&e).lines[0].height;
    assert!(height > 1800.0, "{height}");
    watch(&mut rig, &mut e, 40.0);
    assert_eq!(e.take_read(), [] as [u64; 0], "its first screen");
    // Its end, with the middle passed over.
    e.scroll.set(height);
    watch(&mut rig, &mut e, 5.0);
    assert_eq!(e.take_read(), [] as [u64; 0]);
    assert_eq!(fills(&rig, &e).len(), 1, "still highlighted");
    for i in 1.. {
        let at = i as f32 * 500.0;
        if at > height {
            break;
        }
        e.scroll.set(at);
        watch(&mut rig, &mut e, 0.2);
    }
    assert_eq!(e.take_read(), ids(&e, &[0]));
}

#[test]
fn typing_without_input_events_is_attention() {
    let mut rig = Rig::new();
    let mut e = Editor::new("mine\ntwo");
    rig.frame(&mut e, vec![]);
    rig.time += 61.0;
    e.set_fresh(&fresh(&e, &[1]));
    e.set_caret(0, 4);
    e.insert_text("x");
    for _ in 0..100 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.take_read(), ids(&e, &[1]));
}

#[test]
fn a_reload_is_not_attention() {
    let mut rig = Rig::new();
    let mut e = Editor::new("mine\ntwo");
    rig.frame(&mut e, vec![]);
    rig.time += 61.0;
    e.set_text("mine\ntwo\nthree");
    e.set_fresh(&fresh(&e, &[2]));
    for _ in 0..200 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.take_read(), [] as [u64; 0]);
}

#[test]
fn following_the_reading_aid_is_attention() {
    let mut rig = Rig::new();
    let line = "several longer words about nothing worth remembering afterwards anyway";
    let mut e = Editor::new(&vec![line; 150].join("\n"));
    rig.frame(&mut e, vec![]);
    e.select_all();
    assert!(e.start_reading());
    let hands_off = |rig: &mut Rig, e: &mut Editor, frames: usize| {
        for _ in 0..frames {
            rig.time += 0.2;
            rig.frame(e, vec![]);
        }
    };
    hands_off(&mut rig, &mut e, 300);
    assert!(e.reading().is_some_and(|r| r.playing), "75 seconds on");
    e.set_fresh(&fresh(&e, &(0..150).collect::<Vec<_>>()));
    hands_off(&mut rig, &mut e, 160);
    assert!(!e.take_read().is_empty());
}

#[test]
fn the_bar_keeps_clear_of_the_text_the_fold_arrows_and_the_markers() {
    for (width, zoom) in [(800.0, 1.0), (360.0, 1.0), (360.0, 2.0)] {
        let mut rig = Rig::new();
        (rig.width, rig.zoom, rig.touch) = (width, zoom, true);
        let mut e = Editor::new("# One\ntext\n- a\n  - b");
        e.set_caret(1, 0);
        e.set_fresh(&fresh(&e, &[0, 1, 2, 3]));
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let color = rig.theme.green.gamma_multiply(0.7);
        let bars: Vec<egui::Rect> = rig.filled.iter().filter(|(_, c)| *c == color).map(|(r, _)| *r).collect();
        assert_eq!(bars.len(), 1);
        let lay = layout_of(&e);
        assert!(lay.fold_arrow(0).is_some());
        assert!(bars[0].left() >= lay.left + lay.width && bars[0].right() <= width, "{bars:?} at {width}, zoom {zoom}");
    }
}

/// One editor with marks beside one without, given the same steps.
struct Twin {
    rig: Rig,
    e: Editor,
    plain_rig: Rig,
    plain: Editor,
    /// The agent's lines that are still its own and unread.
    unread: HashSet<String>,
    /// Every text the agent wrote, by the id its line has in the index.
    texts: HashMap<u64, String>,
    /// How long each marked text has had the pane focused under it.
    watched: HashMap<String, f64>,
    returned: HashSet<String>,
    written: usize,
    last_time: f64,
    was_focused: bool,
}

impl Twin {
    /// A new note in the two windows, which are kept: making them is what costs.
    fn new(mut rig: Rig, mut plain_rig: Rig) -> Twin {
        let text = "# Mine\nmy own line";
        rig.focused = true;
        plain_rig.focused = true;
        Twin {
            last_time: rig.time,
            rig,
            e: Editor::new(text),
            plain_rig,
            plain: Editor::new(text),
            unread: HashSet::new(),
            texts: HashMap::new(),
            watched: HashMap::new(),
            returned: HashSet::new(),
            written: 0,
            was_focused: false,
        }
    }

    fn both(&mut self, f: impl Fn(&mut Editor)) {
        f(&mut self.e);
        f(&mut self.plain);
    }

    /// A frame of each, `later` seconds on.
    fn frame(&mut self, later: f64, events: Vec<Event>) {
        self.rig.time += later;
        self.plain_rig.time += later;
        self.plain_rig.focused = self.rig.focused;
        self.rig.frame(&mut self.e, events.clone());
        self.plain_rig.frame(&mut self.plain, events);
        let step = (self.rig.time - self.last_time).min(1.0);
        self.last_time = self.rig.time;
        if self.was_focused {
            for seconds in self.watched.values_mut() {
                *seconds += step;
            }
        }
        self.was_focused = self.rig.focused;
    }

    /// The agent puts in and rewrites some lines, and the note is read again.
    fn agent(&mut self, rng: &mut Rng) {
        let mut lines = self.e.lines.clone();
        for _ in 0..1 + rng.below(4) {
            self.written += 1;
            let n = self.written;
            let marker = rng.pick(&["", "# ", "## ", "- ", "  - ", "- [ ] "]);
            let line = format!("{marker}[{n}] some words {} [{n}]", "more ".repeat(rng.below(6)));
            self.unread.insert(line.clone());
            self.texts.insert(line_hash(&line), line.clone());
            let at = rng.below(lines.len() + 1);
            if at < lines.len() && rng.below(3) == 0 {
                lines[at] = line;
            } else {
                lines.insert(at, line);
            }
        }
        let text = lines.join("\n");
        self.both(|e| e.set_text(&text));
        self.unread.retain(|u| lines.contains(u));
        let at: Vec<usize> = (0..lines.len()).filter(|&i| self.unread.contains(&lines[i])).collect();
        self.e.set_fresh(&fresh(&self.e, &at));
    }

    fn check(&mut self, at: &str) {
        let (read, mine) = self.e.take_read_and_mine();
        for id in mine {
            let line = &self.texts[&id];
            assert!(self.unread.remove(line), "{at}: {line:?} wasn't the agent's unread line");
            self.watched.remove(line);
        }
        for id in read {
            let line = self.texts[&id].clone();
            assert!(self.e.lines.contains(&line), "{at}: {line:?} is gone");
            let seconds = self.watched.remove(&line).unwrap_or_else(|| panic!("{at}: {line:?} was not marked"));
            assert!(seconds >= 3.0 - 1e-6, "{at}: {line:?} read in {seconds}");
            assert!(self.returned.insert(line.clone()), "{at}: {line:?} returned twice");
            self.unread.remove(&line);
        }
        let marks: Vec<String> = self.e.fresh_marks();
        for line in &marks {
            assert!(self.unread.contains(line), "{at}: {line:?} is marked and not the agent's unread line");
            self.watched.entry(line.clone()).or_insert(0.0);
        }
        self.watched.retain(|line, _| marks.contains(line));
        self.unread.retain(|u| self.e.lines.contains(u));
        assert_eq!(self.e.text(), self.plain.text(), "{at}");
        assert_eq!(self.e.caret(), self.plain.caret(), "{at}");
    }

    fn step(&mut self, rng: &mut Rng) {
        let still = Pos2::new(200.0, 100.0);
        match rng.below(12) {
            0 => self.agent(rng),
            1 => {
                let text = rng.pick(&["u", " ", "me"]);
                self.both(|e| e.insert_text(text));
            }
            2 => self.both(Editor::enter),
            3 => self.both(|e| e.backspace(false)),
            4 => self.both(Editor::undo),
            5 => self.both(Editor::redo),
            6 => {
                let (line, col) = (rng.below(self.e.lines.len()), rng.pick(&[0, 3, 99]));
                self.both(|e| e.set_caret(line, col));
            }
            7 => {
                self.frame(0.0, vec![Event::PointerMoved(still)]);
                let delta = Vec2::new(0.0, rng.pick(&[-300.0, -60.0, 60.0, 300.0]));
                let wheel = Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, modifiers: Default::default() };
                self.frame(0.0, vec![wheel]);
            }
            8 => {
                let line = rng.below(self.e.lines.len());
                self.both(|e| e.toggle_fold(line));
            }
            9 => self.rig.focused = rng.below(3) > 0,
            _ => {
                for _ in 0..1 + rng.below(8) {
                    let events = if rng.below(4) > 0 { vec![Event::PointerMoved(still)] } else { vec![] };
                    self.frame(0.9, events);
                }
            }
        }
        self.frame(0.0, vec![]);
    }
}

/// Random work on 25 notes, those of quarter `n` (from 0) of the 100 seeds: whatever is done, only
/// the agent's unread lines are marked.
fn quarter(n: u64) {
    let mut read = 0;
    let mut rigs = (Rig::new(), Rig::new());
    for seed in n * 25 + 1..=(n + 1) * 25 {
        let mut rng = Rng(u64::wrapping_mul(seed, 0x9E37_79B9_7F4A_7C15));
        let mut twin = Twin::new(rigs.0, rigs.1);
        twin.agent(&mut rng);
        twin.frame(0.0, vec![]);
        twin.check("start");
        for step in 0..120 {
            twin.step(&mut rng);
            twin.check(&format!("seed {seed}, step {step}"));
        }
        read += twin.returned.len();
        rigs = (twin.rig, twin.plain_rig);
    }
    assert!(read > 25, "only {read} lines were read: the steps don't reach that");
}

#[test]
fn random_work_marks_only_the_agents_unread_lines_1() {
    quarter(0);
}

#[test]
fn random_work_marks_only_the_agents_unread_lines_2() {
    quarter(1);
}

#[test]
fn random_work_marks_only_the_agents_unread_lines_3() {
    quarter(2);
}

#[test]
fn random_work_marks_only_the_agents_unread_lines_4() {
    quarter(3);
}
