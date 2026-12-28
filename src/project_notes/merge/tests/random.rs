//! Notes changed at random on both sides, told by a seed. The words an edit writes are new:
//! `b…` of the base, `m…` added by mine, `t…` by theirs, so where each went can be followed.

use super::super::{Clash, Line, merge, place};
use super::lines;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const SEEDS: u64 = 3000;

pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub(super) fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// Writes lines, each word it makes new.
struct Writer {
    side: char,
    next: usize,
    /// No blanks, fences or lines that repeat, and nothing is taken out or moved.
    distinct: bool,
}

impl Writer {
    fn new(side: char, distinct: bool) -> Writer {
        Writer { side, next: 0, distinct }
    }

    fn word(&mut self) -> String {
        self.next += 1;
        format!("{}{}", self.side, self.next)
    }

    fn line(&mut self, rng: &mut Rng) -> String {
        if !self.distinct && rng.below(5) == 0 {
            return rng.pick(&["", "", "```", "- [ ] todo", "# Notes"]).to_string();
        }
        let start = rng.pick(&["# ", "- ", "- [ ] ", "  - ", ""]);
        let words: Vec<String> = (0..1 + rng.below(4)).map(|_| self.word()).collect();
        format!("{start}{}", words.join(" "))
    }

    fn note(&mut self, rng: &mut Rng) -> Vec<String> {
        let mut note: Vec<String> = (0..1 + rng.below(14)).map(|_| self.line(rng)).collect();
        if rng.below(2) == 0 {
            note.push(String::new());
        }
        note
    }

    /// Put a line in, take one out, change its words, tick, duplicate, move or append.
    fn edit(&mut self, rng: &mut Rng, note: &mut Vec<String>) {
        let at = rng.below(note.len());
        match rng.below(8) {
            1 if !self.distinct && note.len() > 1 => drop(note.remove(at)),
            2 => {
                let mut words: Vec<String> = note[at].split(' ').map(str::to_string).collect();
                let w = rng.below(words.len());
                match if self.distinct { 1 } else { rng.below(3) } {
                    0 => words[w] = self.word(),
                    1 => words.push(self.word()),
                    _ if words.len() > 1 => drop(words.remove(w)),
                    _ => words.insert(w, self.word()),
                }
                note[at] = words.join(" ");
            }
            3 => note[at] = note[at].replacen("[ ]", "[x]", 1),
            4 if !self.distinct => note.insert(at, note[at].clone()),
            5 if !self.distinct => {
                let line = note.remove(at);
                note.insert(rng.below(note.len() + 1), line);
            }
            6 => note.push(self.line(rng)),
            _ => note.insert(at, self.line(rng)),
        }
    }

    fn side(&mut self, rng: &mut Rng, base: &[String]) -> Vec<String> {
        let mut note = base.to_vec();
        for _ in 0..rng.below(6) {
            self.edit(rng, &mut note);
        }
        note
    }
}

struct Case {
    seed: u64,
    base: Vec<String>,
    mine: Vec<String>,
    theirs: Vec<String>,
}

impl Case {
    fn new(seed: u64, distinct: bool) -> Case {
        let mut rng = Rng::new(seed);
        let base = Writer::new('b', distinct).note(&mut rng);
        let mine = Writer::new('m', distinct).side(&mut rng, &base);
        let theirs = Writer::new('t', distinct).side(&mut rng, &base);
        Case { seed, base, mine, theirs }
    }

    fn merge(&self, clash: Clash) -> Vec<Line> {
        merge(&self.base, &self.mine, &self.theirs, clash)
    }

    fn told(&self) -> String {
        format!("seed {}\nbase {:?}\nmine {:?}\ntheirs {:?}", self.seed, self.base, self.mine, self.theirs)
    }
}

fn texts(lines: &[Line]) -> Vec<String> {
    lines.iter().map(|l| l.text.clone()).collect()
}

fn both(base: &[String], mine: &[String], theirs: &[String]) -> Vec<String> {
    texts(&merge(base, mine, theirs, Clash::Both))
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Whether `word` is one a [`Writer`] of `side` made.
fn is_of(word: &str, side: char) -> bool {
    word.strip_prefix(side).is_some_and(|n| n.parse::<u32>().is_ok())
}

/// How often each word of `side` is in `note`.
fn count(note: &[String], side: char) -> HashMap<&str, usize> {
    let mut out = HashMap::new();
    for word in note.iter().flat_map(|l| words(l)).filter(|w| is_of(w, side)) {
        *out.entry(word).or_insert(0) += 1;
    }
    out
}

#[test]
fn a_side_that_changed_nothing_leaves_the_other() {
    for c in (0..SEEDS).map(|seed| Case::new(seed, false)) {
        assert_eq!(both(&c.base, &c.mine, &c.base), c.mine, "{}", c.told());
        assert_eq!(both(&c.base, &c.base, &c.theirs), c.theirs, "{}", c.told());
        assert_eq!(both(&c.base, &c.mine, &c.mine), c.mine, "{}", c.told());
    }
}

/// The result merged once more with either side is itself only where no side took out or moved
/// anything: after that, the diff can't always tell which line of the result is which.
#[test]
fn merging_again_changes_nothing() {
    for seed in 0..SEEDS {
        for distinct in [false, true] {
            let c = Case::new(seed, distinct);
            let r = both(&c.base, &c.mine, &c.theirs);
            assert_eq!(both(&c.theirs, &r, &c.theirs), r, "{}", c.told());
            assert_eq!(both(&r, &r, &r), r, "{}", c.told());
            if distinct {
                assert_eq!(both(&c.base, &r, &c.theirs), r, "theirs again, {r:?}\n{}", c.told());
                assert_eq!(both(&c.base, &c.mine, &r), r, "mine again, {r:?}\n{}", c.told());
            }
        }
    }
}

#[test]
fn nothing_either_side_added_is_lost_or_doubled() {
    for c in (0..SEEDS).map(|seed| Case::new(seed, false)) {
        let r = both(&c.base, &c.mine, &c.theirs);
        for (side, own) in [('m', &c.mine), ('t', &c.theirs)] {
            let (got, was) = (count(&r, side), count(own, side));
            for (word, n) in &was {
                assert!(got.get(word).is_some_and(|g| g <= n), "{word} lost or doubled, {r:?}\n{}", c.told());
            }
            assert!(got.keys().all(|w| was.contains_key(w)), "{r:?}\n{}", c.told());
        }
    }
}

/// A line made only of words new to its side is there whole.
#[test]
fn a_line_a_side_added_is_there_whole() {
    for c in (0..SEEDS).map(|seed| Case::new(seed, false)) {
        let r = c.merge(Clash::Both);
        let merged = texts(&r);
        for (side, own) in [('m', &c.mine), ('t', &c.theirs)] {
            for line in own.iter().filter(|l| words(l).next().is_some() && words(l).all(|w| is_of(w, side))) {
                assert!(merged.contains(line), "{line:?} not in {merged:?}\n{}", c.told());
            }
        }
    }
}

#[test]
fn each_line_of_a_side_is_used_once_and_in_order() {
    for c in (0..SEEDS).map(|seed| Case::new(seed, false)) {
        for clash in [Clash::Both, Clash::Theirs] {
            let r = c.merge(clash);
            let mine: Vec<usize> = r.iter().filter_map(|l| l.mine).collect();
            let theirs: Vec<usize> = r.iter().filter_map(|l| l.theirs).collect();
            for (used, side) in [(mine, &c.mine), (theirs, &c.theirs)] {
                assert!(used.windows(2).all(|w| w[0] < w[1]) && used.iter().all(|&i| i < side.len()), "{used:?}\n{}", c.told());
            }
            for line in &r {
                match (line.mine, line.theirs) {
                    (Some(i), None) => assert_eq!(line.text, c.mine[i], "{}", c.told()),
                    (None, Some(j)) => assert_eq!(line.text, c.theirs[j], "{}", c.told()),
                    _ => {}
                }
            }
        }
    }
}

/// Notes of few words, so both sides often write the same ones.
fn alike(rng: &mut Rng, base: &[String]) -> Vec<String> {
    const WORDS: [&str; 10] = ["at", "5", "30", "4:30", "4:45", "5:30", "due", "Monday", "not", "now"];
    let line = |rng: &mut Rng| {
        let start = rng.pick(&["- ", "- [ ] ", "", "- "]);
        let words: Vec<&str> = (0..rng.below(4)).map(|_| rng.pick(&WORDS)).collect();
        format!("{start}{}", words.join(" "))
    };
    let mut note = base.to_vec();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(note.len() + 1);
        match rng.below(4) {
            _ if at == note.len() => note.push(line(rng)),
            0 => note.insert(at, line(rng)),
            1 => drop(note.remove(at)),
            2 => note[at] = format!("{} {}", note[at], rng.pick(&WORDS)),
            _ => {
                let mut words: Vec<&str> = note[at].split(' ').collect();
                let w = rng.below(words.len());
                words[w] = rng.pick(&WORDS);
                note[at] = words.join(" ");
            }
        }
    }
    note
}

/// Each line a side has and the base hasn't is in the result, whole or with what the other side
/// did to it: the words it lacks are all of one line of the base. And no word (between blanks)
/// is there that nobody wrote.
#[test]
fn no_change_is_dropped_where_both_write_the_same_words() {
    for seed in 0..5 * SEEDS {
        let mut rng = Rng::new(seed);
        let base = alike(&mut rng, &[]);
        let (mine, theirs) = (alike(&mut rng, &base), alike(&mut rng, &base));
        let r = merge(&base, &mine, &theirs, Clash::Both);
        let written: HashSet<&str> = mine.iter().chain(&theirs).flat_map(|l| l.split(' ')).collect();
        let strange = r.iter().flat_map(|l| l.text.split(' ')).find(|w| !w.is_empty() && !written.contains(w));
        assert_eq!(strange, None, "seed {seed}: base {base:?}\nmine {mine:?}\ntheirs {theirs:?}\n{r:?}");
        for (own, at) in [(&mine, (|l| l.mine) as fn(&Line) -> Option<usize>), (&theirs, |l| l.theirs)] {
            for (i, line) in own.iter().enumerate().filter(|(_, l)| words(l).next().is_some() && !base.iter().any(|b| b.trim_end() == l.trim_end())) {
                let told = || format!("seed {seed}: {line:?}\nbase {base:?}\nmine {mine:?}\ntheirs {theirs:?}\n{r:?}");
                let has = |text: &str| {
                    let there: HashSet<&str> = words(text).collect();
                    let gone: Vec<&str> = words(line).filter(|w| !there.contains(w)).collect();
                    gone.is_empty() || base.iter().any(|l| gone.iter().all(|g| words(l).any(|w| w == *g)))
                };
                let found = r.iter().any(|l| (at(l) == Some(i) && has(&l.text)) || l.text == *line);
                assert!(found, "{}", told());
            }
        }
    }
}

/// Lines both put in at one place, in the same order, are there once, whatever else each put
/// beside them.
#[test]
fn lines_both_add_are_there_once() {
    for seed in 0..SEEDS {
        let mut rng = Rng::new(seed);
        let shared: Vec<String> = (0..1 + rng.below(4)).map(|n| format!("- s{n}")).collect();
        let side = |rng: &mut Rng, of: char| {
            let mut run = shared.clone();
            for n in 0..rng.below(4) {
                run.insert(rng.below(run.len() + 1), format!("- {of}{n}"));
            }
            run
        };
        let (mine, theirs) = (side(&mut rng, 'm'), side(&mut rng, 't'));
        let whole = |run: &[String]| [lines("top"), run.to_vec(), lines("end")].concat();
        let r = both(&lines("top\nend"), &whole(&mine), &whole(&theirs));
        let all: HashSet<&String> = mine.iter().chain(&theirs).collect();
        assert_eq!(r.len(), all.len() + 2, "seed {seed}: {mine:?} {theirs:?} {r:?}");
        assert!(all.iter().all(|l| r.contains(l)), "seed {seed}: {mine:?} {theirs:?} {r:?}");
    }
}

/// Not asked: a word that theirs moved to where the diff takes it for another line of mine, or
/// moved and changed as well.
#[test]
fn a_caret_on_a_word_stays_on_it() {
    for c in (0..SEEDS).map(|seed| Case::new(seed, false)) {
        let r = c.merge(Clash::Both);
        let merged = texts(&r);
        // Words in one place on both, so there's no telling which was meant.
        let once: HashSet<&str> = ['b', 'm']
            .into_iter()
            .flat_map(|side| {
                let there = count(&merged, side);
                count(&c.mine, side).into_iter().filter(move |(w, n)| *n == 1 && there.get(w) == Some(&1)).map(|(w, _)| w)
            })
            .collect();
        for (i, line) in c.mine.iter().enumerate() {
            for word in words(line).filter(|w| once.contains(w)) {
                let elsewhere = |l: &Line| l.mine != Some(i) && (l.mine.is_some() || l.text != *line);
                if r.iter().any(|l| elsewhere(l) && words(&l.text).any(|w| w == word)) {
                    continue;
                }
                let col = line.find(word).unwrap();
                for into in 1..=word.len() {
                    let (l, at) = place(&c.mine, &r, i, col + into);
                    let on = at >= into && merged[l].get(at - into..at - into + word.len()) == Some(word);
                    assert!(on, "{word}+{into} at {l}:{at} of {merged:?}\n{}", c.told());
                }
            }
        }
    }
}

#[test]
fn theirs_wins_a_clash() {
    for c in (0..SEEDS).map(|seed| Case::new(seed, false)) {
        let r = texts(&c.merge(Clash::Theirs));
        let got = count(&r, 't');
        for word in count(&c.theirs, 't').keys() {
            assert!(got.contains_key(word), "{word} lost, {r:?}\n{}", c.told());
        }
    }
}

/// A window on the file: what it last read or wrote, and what it holds now.
struct Window {
    base: Vec<String>,
    text: Vec<String>,
    words: Writer,
}

impl Window {
    /// Write when the file is what was last seen of it, else take in what it has.
    fn sync(&mut self, file: &mut Vec<String>) {
        if *file == self.base {
            file.clone_from(&self.text);
        } else {
            self.text = both(&self.base, &self.text, file);
        }
        self.base.clone_from(file);
    }

    /// Some typing. What it takes out goes in `deleted`.
    fn type_some(&mut self, rng: &mut Rng, deleted: &mut HashSet<String>) {
        let before: HashSet<String> = self.text.iter().flat_map(|l| words(l)).map(str::to_string).collect();
        self.words.edit(rng, &mut self.text);
        let after: HashSet<&str> = self.text.iter().flat_map(|l| words(l)).collect();
        deleted.extend(before.into_iter().filter(|w| !after.contains(w.as_str())));
    }
}

#[test]
fn windows_on_one_file_come_to_the_same_text() {
    for seed in 0..500 {
        let mut rng = Rng::new(seed);
        let mut file = Writer::new('b', false).note(&mut rng);
        let count = 2 + rng.below(2);
        let mut windows: Vec<Window> =
            ['m', 't', 'u'][..count].iter().map(|&side| Window { base: file.clone(), text: file.clone(), words: Writer::new(side, false) }).collect();
        let mut deleted = HashSet::new();
        for _ in 0..30 {
            let w = rng.below(windows.len());
            if rng.below(3) == 0 {
                windows[w].sync(&mut file);
            } else {
                windows[w].type_some(&mut rng, &mut deleted);
            }
        }
        let mut rounds = 0;
        while !windows.iter().all(|w| w.text == file && w.base == file) {
            rounds += 1;
            assert!(rounds <= 2 * count, "seed {seed}: {file:?} {:?}", windows.iter().map(|w| &w.text).collect::<Vec<_>>());
            windows.iter_mut().for_each(|w| w.sync(&mut file));
        }
        let got: HashSet<&str> = file.iter().flat_map(|l| words(l)).collect();
        for window in &windows {
            for n in 1..=window.words.next {
                let word = format!("{}{n}", window.words.side);
                assert!(deleted.contains(&word) || got.contains(word.as_str()), "seed {seed}: {word} lost from {file:?}");
            }
        }
    }
}

/// `work` takes less than `most` in the test build, about four times what it does on a desktop.
/// Another program can slow one run down, so the best of three counts.
fn timed(what: &str, most: u64, work: impl Fn() -> usize) {
    let most = Duration::from_millis(most);
    let mut best = Duration::MAX;
    for _ in 0..3 {
        let start = Instant::now();
        let lines = work();
        best = best.min(start.elapsed());
        println!("{what}: {best:?}, {lines} lines");
        if best < most {
            return;
        }
    }
    panic!("{what}: {best:?}, over {most:?}");
}

#[test]
fn large_notes_merge_quickly() {
    let base: Vec<String> = (0..20_000).map(|i| format!("- [ ] item b{i} of the list")).collect();
    let scattered = |side: char, from: usize| {
        let mut note = base.clone();
        for n in 0..300 {
            let at = (from + n * 66) % note.len();
            match n % 3 {
                0 => note[at] = format!("{} {side}{n}", note[at]),
                1 => note.insert(at, format!("- {side}{n}")),
                _ => drop(note.remove(at)),
            }
        }
        note
    };
    let (mine, theirs) = (scattered('m', 7), scattered('t', 31));
    timed("300 edits a side", 800, || merge(&base, &mine, &theirs, Clash::Both).len());
    let rewritten: Vec<String> = (0..20_000).map(|i| format!("new t{i}")).collect();
    timed("theirs rewritten", 4500, || merge(&base, &mine, &rewritten, Clash::Both).len());
    // Every other hundred lines written anew, sharing a word or two.
    let blocks: Vec<String> = (0..20_000).map(|i| if i / 50 % 2 == 0 { base[i].clone() } else { format!("t{i} list of other things") }).collect();
    timed("200 blocks rewritten", 1200, || merge(&base, &mine, &blocks, Clash::Both).len());
    let same = vec!["- [ ] todo".to_string(); 20_000];
    let grown = |side: char| {
        let mut note = same.clone();
        (0..50).for_each(|n| note.insert(n * 397 + 3, format!("- {side}{n}")));
        note
    };
    let indented: Vec<String> = base.iter().map(|l| format!("  {l}")).collect();
    timed("mine deleted, theirs indented", 1500, || merge(&base, &[], &indented, Clash::Both).len());
    timed("mine replaced, theirs indented", 2200, || merge(&base, &rewritten, &indented, Clash::Both).len());
    timed("both replaced, sharing lines", 1500, || merge(&base, &rewritten, &[rewritten.clone(), base.clone()].concat(), Clash::Both).len());
    timed("identical lines", 300, || merge(&same, &grown('m'), &grown('t'), Clash::Both).len());
    let tried: Vec<String> = (0..4).map(|n| format!("{}\n- tried {n}", mine.join("\n"))).collect();
    let (from, now) = (base.join("\n"), theirs.join("\n"));
    timed("began_from", 1200, || {
        assert_eq!(super::super::began_from(&from, &tried, &now), from);
        0
    });
    let long: Vec<String> = (0..20_000).map(|i| format!("b{i}")).collect();
    let edited = |side: char, from: usize| {
        let mut words = long.clone();
        (0..100).for_each(|n| words[from + n * 199] = format!("{side}{n}"));
        lines(&words.join(" "))
    };
    timed("one long line", 1000, || merge(&lines(&long.join(" ")), &edited('m', 3), &edited('t', 90), Clash::Both).len());
}
