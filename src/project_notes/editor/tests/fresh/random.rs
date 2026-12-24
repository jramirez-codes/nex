//! Random work on a note with highlights: whatever is done, just the agent's unread lines have one.

use std::collections::{HashMap, HashSet};

use egui::{Event, Pos2, Vec2};
use nex_host::notes::line_hash;

use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::tests::fresh::fresh;
use crate::project_notes::editor::{Editor, model::Pos};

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
    /// What was cut last, and the texts pasted while they were in the note already: which of
    /// those is the agent's can't be told for sure.
    clip: Option<String>,
    doubled: HashSet<String>,
    /// The lines whose own text the last step changed.
    changed: HashSet<String>,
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
            clip: None,
            doubled: HashSet::new(),
            changed: HashSet::new(),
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
        // One mark for each: of two equal lines the index marks only the agent's.
        let first = |i: usize| lines.iter().position(|l| *l == lines[i]) == Some(i);
        let at: Vec<usize> = (0..lines.len()).filter(|&i| self.unread.contains(&lines[i]) && first(i)).collect();
        self.e.set_fresh(&fresh(&self.e, &at));
    }

    fn check(&mut self, at: &str) {
        let (read, mine) = self.e.take_read_and_mine();
        for id in mine {
            let line = &self.texts[&id];
            assert!(self.unread.remove(line), "{at}: {line:?} wasn't the agent's unread line");
            assert!(self.changed.contains(line), "{at}: {line:?} was reported as the user's, who didn't change it");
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
        for line in self.e.lines.iter().filter(|l| self.unread.contains(*l) && !self.doubled.contains(*l)) {
            assert!(marks.contains(line), "{at}: {line:?} is the agent's and unread, and not marked");
        }
        for line in &marks {
            assert!(self.unread.contains(line), "{at}: {line:?} is marked and not the agent's unread line");
            self.watched.entry(line.clone()).or_insert(0.0);
        }
        self.watched.retain(|line, _| self.unread.contains(line));
        assert_eq!(self.e.text(), self.plain.text(), "{at}");
        assert_eq!(self.e.caret(), self.plain.caret(), "{at}");
    }

    fn step(&mut self, rng: &mut Rng) {
        let still = Pos2::new(200.0, 100.0);
        let before: Vec<(u64, String)> = self.e.ids.iter().copied().zip(self.e.lines.iter().cloned()).collect();
        // Whether the step edits lines for themselves: an undo, or what takes whole lines out,
        // doesn't.
        let mut edits = false;
        match rng.below(17) {
            0 => self.agent(rng),
            1 => {
                edits = true;
                let text = rng.pick(&["u", " ", "me"]);
                self.both(|e| e.insert_text(text));
            }
            2 => {
                edits = true;
                self.both(Editor::enter);
            }
            3 => {
                edits = true;
                self.both(|e| e.backspace(false));
            }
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
            10 => {
                // A slip: everything, or some lines, selected and typed over or cut.
                let (from, to) = (rng.below(self.e.lines.len()), rng.below(self.e.lines.len()));
                let all = rng.below(3) == 0;
                edits = !all && from == to;
                self.both(|e| {
                    if all {
                        e.select_all();
                    } else {
                        e.set_caret(from.min(to), 0);
                        e.move_to(Pos::new(from.max(to), 0), true);
                    }
                });
                if rng.below(2) == 0 {
                    self.both(|e| e.insert_text("x"));
                    if rng.below(2) == 0 {
                        self.both(Editor::undo);
                    }
                } else {
                    self.plain.cut();
                    self.clip = self.e.cut().or(self.clip.take());
                }
            }
            11 => {
                edits = true;
                if let Some(clip) = self.clip.clone() {
                    let there = clip.lines().filter(|l| self.e.lines.iter().any(|m| m == l));
                    self.doubled.extend(there.map(str::to_string));
                    self.both(|e| e.paste(&clip));
                }
            }
            13 => {
                let down = rng.below(2) == 0;
                self.both(|e| e.move_lines(down));
            }
            12 => {
                // Within one line, all of it or a part, typed over or cut, and maybe undone.
                let line = rng.below(self.e.lines.len());
                let len = self.e.lines[line].chars().count();
                let (from, to) = if rng.below(2) == 0 { (0, len) } else { (rng.below(len + 1), rng.below(len + 1)) };
                edits = from.min(to) > 0 || from.max(to) < len;
                self.both(|e| {
                    e.set_caret(line, from);
                    e.move_to(Pos::new(line, to), true);
                });
                if rng.below(2) == 0 {
                    self.both(|e| e.insert_text("x"));
                } else {
                    self.plain.cut();
                    self.clip = self.e.cut().or(self.clip.take());
                }
                if rng.below(2) == 0 && from != to {
                    self.both(Editor::undo);
                }
            }
            _ => {
                for _ in 0..1 + rng.below(8) {
                    let events = if rng.below(4) > 0 { vec![Event::PointerMoved(still)] } else { vec![] };
                    self.frame(0.9, events);
                }
            }
        }
        self.frame(0.0, vec![]);
        let touched = |(id, text): &(u64, String)| edits && self.selected_or_changed(*id, text);
        self.changed = before.iter().filter(|line| touched(line)).map(|(_, text)| text.clone()).collect();
    }

    /// Whether line `id`, which had `text`, was changed: also when an undo changed it back.
    fn selected_or_changed(&self, id: u64, text: &str) -> bool {
        self.e.ids.iter().position(|i| *i == id).is_none_or(|line| self.e.lines[line] != text)
            || self.e.caret.line < self.e.ids.len() && self.e.ids[self.e.caret.line] == id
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
