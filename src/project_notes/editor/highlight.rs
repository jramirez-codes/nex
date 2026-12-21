//! Syntax colours for a note's fenced code blocks, from the Changes pane's highlighter
//! (`crate::git_diff::syntax`: syntect with two-face's syntaxes, coloured from the terminal
//! palette as the diff is). Each block's colours are kept with the parser's state at every
//! line, so an edit is re-read from the edited line only until the state is what it was
//! before. All reading is done on a `nex-note-colors` thread, as a grammar's first use can
//! take hundreds of milliseconds: a layout shows what has arrived ([`Highlights::colors`]),
//! and [`Highlights::poll`] says when more has.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use egui::{Color32, Context};
use syntect::parsing::SyntaxReference;

use crate::git_diff::syntax::{Stream, Token, syntax_for_lang};
use crate::git_diff::view::diff::token_color;
use crate::ui::theme::Theme;

/// One line's coloured stretches: char ranges of the line, each with its colour. Chars in no
/// range keep the code's plain colour.
pub type LineColors = Vec<(Range<usize>, Color32)>;

/// Every kind of token, to read off the colours a theme gives them.
const TOKENS: [Token; 10] = [
    Token::Keyword,
    Token::String,
    Token::Comment,
    Token::Number,
    Token::Constant,
    Token::Function,
    Token::Type,
    Token::Attribute,
    Token::Operator,
    Token::Punct,
];

/// The colour of each of [`TOKENS`] in a theme.
type Palette = [Color32; TOKENS.len()];

/// How many lines at the start and at the end `old` and `new` share.
fn shared<T: AsRef<str>>(old: &[T], new: &[String]) -> (usize, usize) {
    let same = |(a, b): &(&T, &String)| a.as_ref() == b.as_str();
    let head = old.iter().zip(new).take_while(same).count();
    let most = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev()).take(most).take_while(same).count();
    (head, tail)
}

/// How many chars at the start and at the end the lines `old` and `new` share.
fn common(old: &str, new: &str) -> (usize, usize) {
    let head = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
    let most = old.chars().count().min(new.chars().count()) - head;
    let tail = old.chars().rev().zip(new.chars().rev()).take(most).take_while(|(a, b)| a == b).count();
    (head, tail)
}

/// The colours to show on the changed line `new` until it is read: those of the start it
/// shares with the old line `first`, and of the end it shares with the old line `last`,
/// moved to where that end is now. A line edited in place has one old line for both.
fn carried(first: Option<(&str, &LineColors)>, last: Option<(&str, &LineColors)>, new: &str) -> LineColors {
    let len = new.chars().count();
    let head = first.map_or(0, |(old, _)| common(old, new).0);
    let tail = last.map_or(0, |(old, _)| common(old, new).1).min(len - head);
    let mut out = LineColors::new();
    if let Some((_, colors)) = first {
        out.extend(colors.iter().filter(|(r, _)| r.start < head).map(|(r, c)| (r.start..r.end.min(head), *c)));
    }
    if let Some((old, colors)) = last {
        let from = old.chars().count() - tail;
        let to = len - tail;
        for (r, c) in colors.iter().filter(|(r, _)| r.end > from) {
            let moved = r.start.max(from) - from + to..r.end - from + to;
            match out.last_mut() {
                // One stretch around the change (typing in a string) covers what was typed.
                Some((kept, color)) if *color == *c && kept.end == head && moved.start == to => kept.end = moved.end,
                _ => out.push((moved, *c)),
            }
        }
    }
    out
}

/// Make `old` (and its lines' `colors`) hold the text `new`. Unchanged lines keep what they
/// have; changed ones are made by `line`, with what [`carried`] over from the lines they
/// replace (none for a line that replaces none). Returns whether anything changed.
fn retext<T: AsRef<str>>(old: &mut Vec<T>, colors: &mut Arc<Vec<LineColors>>, new: &[String], line: impl Fn(&String) -> T) -> bool {
    let (head, tail) = shared(old, new);
    let (gone, come) = (head..old.len() - tail, head..new.len() - tail);
    if gone.is_empty() && come.is_empty() {
        return false;
    }
    let was = |i: usize| (old[i].as_ref(), &colors[i]);
    let moved: Vec<LineColors> = come
        .clone()
        .map(|i| {
            let (at, left) = (i - head, come.end - i);
            let first = (at < gone.len()).then(|| was(gone.start + at));
            let last = (left <= gone.len()).then(|| was(gone.end - left));
            carried(first, last, &new[i])
        })
        .collect();
    Arc::make_mut(colors).splice(gone.clone(), moved);
    old.splice(gone, new[come].iter().map(line));
    true
}

/// A code block as the layout knows it.
#[derive(Default)]
struct Block {
    /// What the worker knows the block by.
    id: u64,
    /// The language as written.
    lang: String,
    /// The theme's token colours.
    palette: Palette,
    lines: Vec<String>,
    /// The latest colours to arrive, moved along with the edits made since.
    colors: Arc<Vec<LineColors>>,
    /// Counts the block's texts, and says which one `colors` were made from.
    version: u64,
    colored: u64,
}

/// A block's text, for the worker to colour.
struct Job {
    id: u64,
    version: u64,
    syntax: &'static SyntaxReference,
    palette: Palette,
    lines: Vec<String>,
}

/// What the layout tells the worker.
enum Request {
    Color(Job),
    /// The block with this id is gone.
    Forget(u64),
}

/// A block's colours, made from the text of `version`.
struct Colored {
    id: u64,
    version: u64,
    colors: Arc<Vec<LineColors>>,
}

/// One line of a block, as the worker keeps it.
struct Line {
    text: String,
    /// The parser's state before and after the line when it was last read.
    read: Option<(Arc<Stream>, Arc<Stream>)>,
}

impl AsRef<str> for Line {
    fn as_ref(&self) -> &str {
        &self.text
    }
}

/// What the worker keeps of a block, to bring it up to date after an edit.
#[derive(Default)]
struct Read {
    lines: Vec<Line>,
    colors: Arc<Vec<LineColors>>,
}

/// The worker's side of the channels, and what the tests watch it by.
struct Worker {
    requests: Receiver<Request>,
    done: Sender<Colored>,
    /// How many lines were ever highlighted.
    #[cfg(test)]
    highlighted: Arc<AtomicUsize>,
    /// Held by a test to keep the worker from reading.
    #[cfg(test)]
    gate: Arc<Mutex<()>>,
}

impl Worker {
    /// Colour what is asked for, the latest text of each block, until the editor is gone.
    fn run(self, ctx: Context) {
        let mut reads: HashMap<u64, Read> = HashMap::new();
        while let Ok(first) = self.requests.recv() {
            #[cfg(test)]
            let _open = self.gate.lock();
            let mut jobs = BTreeMap::new();
            for request in std::iter::once(first).chain(self.requests.try_iter()) {
                match request {
                    Request::Color(job) => {
                        jobs.insert(job.id, job);
                    }
                    Request::Forget(id) => {
                        jobs.remove(&id);
                        reads.remove(&id);
                    }
                }
            }
            for job in jobs.into_values() {
                let colors = self.color(reads.entry(job.id).or_default(), &job);
                if self.done.send(Colored { id: job.id, version: job.version, colors }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    }

    /// Bring `read` up to date with `job`'s text.
    fn color(&self, read: &mut Read, job: &Job) -> Arc<Vec<LineColors>> {
        retext(&mut read.lines, &mut read.colors, &job.lines, |text| Line { text: text.clone(), read: None });
        let mut state = Arc::new(Stream::new(job.syntax));
        for (i, line) in read.lines.iter_mut().enumerate() {
            if let Some((before, after)) = &line.read
                && *before == state
            {
                state = Arc::clone(after);
                continue;
            }
            let mut stream = (*state).clone();
            let tokens = stream.line(&line.text);
            Arc::make_mut(&mut read.colors)[i] = tokens
                .into_iter()
                .filter_map(|(range, token)| {
                    let color = job.palette[TOKENS.iter().position(|&k| k == token)?];
                    Some((char_range(&line.text, &range), color))
                })
                .collect();
            let after = Arc::new(stream);
            line.read = Some((state, Arc::clone(&after)));
            state = after;
            #[cfg(test)]
            self.highlighted.fetch_add(1, Ordering::Relaxed);
        }
        Arc::clone(&read.colors)
    }
}

/// The colours of the code blocks of one note, kept per block.
#[derive(Default)]
pub struct Highlights {
    /// The blocks of the last layout not yet asked for in this one.
    kept: Vec<Block>,
    /// The blocks asked for since the last `end_layout`.
    asked: Vec<Block>,
    /// The last id given to a block.
    ids: u64,
    /// The channels to the worker, started for the first block in a known language.
    worker: Option<(Sender<Request>, Receiver<Colored>)>,
    /// How many lines were ever highlighted, for the tests.
    #[cfg(test)]
    pub highlighted: Arc<AtomicUsize>,
    /// Held by a test to keep the worker from reading.
    #[cfg(test)]
    pub gate: Arc<Mutex<()>>,
}

impl Highlights {
    /// The colours of a code block in language `lang` (the word after its opening fence, as
    /// written: `rust`, `py`, `RS`), whose code lines are `lines` (fences left out): one
    /// entry per line. `None` when `lang` is empty or no grammar knows it: the block is plain
    /// monospace. Never waits: a changed text is sent to the worker, and until its colours
    /// arrive unchanged lines keep theirs, edited ones keep what still fits and new ones have
    /// none. `ctx` is repainted then.
    pub fn colors(&mut self, ctx: &Context, lang: &str, lines: &[String], t: &Theme) -> Option<Arc<Vec<LineColors>>> {
        let syntax = syntax_for_lang(lang)?;
        let palette = TOKENS.map(|k| token_color(k, t));

        // The kept block this one was: the one sharing the most lines, if at least half, or
        // else (a short block, being typed in) most of the first line that differs.
        let mut best: Option<(usize, (usize, usize))> = None;
        for (i, b) in self.kept.iter().enumerate().filter(|(_, b)| b.lang == lang && b.palette == palette) {
            let (head, tail) = shared(&b.lines, lines);
            let same = head + tail;
            let (chars, most_kept) = match (b.lines.get(head), lines.get(head)) {
                (Some(old), Some(new)) => {
                    let (start, end) = common(old, new);
                    (start + end, (start + end) * 2 >= old.chars().count())
                }
                _ => (0, false),
            };
            let was_this = (same > 0 && same * 2 >= b.lines.len()) || most_kept;
            if was_this && best.is_none_or(|(_, most)| (same, chars) > most) {
                best = Some((i, (same, chars)));
            }
            if same == lines.len() && same == b.lines.len() {
                best = Some((i, (same, chars)));
                break;
            }
        }
        let mut block = match best {
            // In order, so that of two alike the first is taken first.
            Some((i, _)) => self.kept.remove(i),
            None => {
                self.ids += 1;
                Block { id: self.ids, lang: lang.to_string(), palette, ..Block::default() }
            }
        };
        if retext(&mut block.lines, &mut block.colors, lines, String::clone) {
            block.version += 1;
            let job = Job { id: block.id, version: block.version, syntax, palette, lines: block.lines.clone() };
            if let Some((requests, _)) = self.worker(ctx) {
                // A worker that is gone leaves the code plain.
                let _ = requests.send(Request::Color(job));
            }
        }
        let colors = Arc::clone(&block.colors);
        self.asked.push(block);
        Some(colors)
    }

    /// The worker's channels, starting it if need be. `None` when no thread can be had.
    fn worker(&mut self, ctx: &Context) -> Option<&(Sender<Request>, Receiver<Colored>)> {
        if self.worker.is_none() {
            let (requests, to_read) = mpsc::channel();
            let (done, colored) = mpsc::channel();
            let worker = Worker {
                requests: to_read,
                done,
                #[cfg(test)]
                highlighted: Arc::clone(&self.highlighted),
                #[cfg(test)]
                gate: Arc::clone(&self.gate),
            };
            let ctx = ctx.clone();
            std::thread::Builder::new().name("nex-note-colors".into()).spawn(move || worker.run(ctx)).ok()?;
            self.worker = Some((requests, colored));
        }
        self.worker.as_ref()
    }

    /// Take in the colours that have arrived. Whether any did that a layout should show.
    pub fn poll(&mut self) -> bool {
        let Some((_, colored)) = &self.worker else { return false };
        let mut fresh = false;
        for done in colored.try_iter() {
            // Colours of a text edited since would be on the wrong lines: newer ones follow.
            if let Some(block) = self.kept.iter_mut().find(|b| b.id == done.id && b.version == done.version) {
                block.colors = done.colors;
                block.colored = done.version;
                fresh = true;
            }
        }
        fresh
    }

    /// Whether colours are still to come.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.kept.iter().any(|b| b.colored != b.version)
    }

    /// A layout is done: forget the blocks it didn't ask for (gone), so what is kept never
    /// outgrows the note.
    pub fn end_layout(&mut self) {
        let gone = std::mem::replace(&mut self.kept, std::mem::take(&mut self.asked));
        if let Some((requests, _)) = &self.worker {
            for block in gone {
                let _ = requests.send(Request::Forget(block.id));
            }
        }
    }
}

/// The char range of `line` that the byte range `bytes` covers.
fn char_range(line: &str, bytes: &Range<usize>) -> Range<usize> {
    let chars = |upto: usize| line.char_indices().take_while(|(i, _)| *i < upto).count();
    chars(bytes.start)..chars(bytes.end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_diff::syntax::syntax_for;

    /// Each line's spans as the diff pane reads them, from the start of the block.
    fn fresh(code: &[String], t: &Theme) -> Vec<LineColors> {
        let mut stream = Stream::new(syntax_for("x.rs", None).unwrap());
        code.iter()
            .map(|line| {
                stream
                    .line(line)
                    .into_iter()
                    .map(|(r, k)| {
                        let start = line[..r.start].chars().count();
                        (start..start + line[r.start..r.end].chars().count(), token_color(k, t))
                    })
                    .collect()
            })
            .collect()
    }

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|s| s.to_string()).collect()
    }

    fn theme() -> Theme {
        Theme::from_config(&crate::config::Config::default())
    }

    /// One layout of one block in `lang`: what it shows at once.
    fn show(h: &mut Highlights, lang: &str, code: &[String], t: &Theme) -> Option<Arc<Vec<LineColors>>> {
        let colors = h.colors(&Context::default(), lang, code, t);
        h.end_layout();
        colors
    }

    /// Lay one rust block out until its colours are in.
    fn lay(h: &mut Highlights, code: &[String], t: &Theme) -> Arc<Vec<LineColors>> {
        show(h, "rust", code, t).unwrap();
        while h.busy() {
            h.poll();
            std::thread::yield_now();
        }
        show(h, "rust", code, t).unwrap()
    }

    fn highlighted(h: &Highlights) -> usize {
        h.highlighted.load(Ordering::Relaxed)
    }

    #[test]
    fn rust_block_matches_the_diff_panes_spans() {
        let code = lines(&["fn main() {", "    let é = \"hi\"; // c", "}"]);
        let t = theme();
        let got = lay(&mut Highlights::default(), &code, &t);
        assert_eq!(*got, fresh(&code, &t));
        assert!(got.iter().any(|l| !l.is_empty()));
    }

    #[test]
    fn a_layout_does_not_wait_for_the_colours() {
        let t = theme();
        let code = lines(&["let a = 1;"]);
        let mut h = Highlights::default();
        let gate = Arc::clone(&h.gate);
        let held = gate.lock().unwrap();
        let first = show(&mut h, "rust", &code, &t).unwrap();
        assert_eq!(*first, vec![LineColors::new()], "plain until the colours are ready");
        assert!(!h.poll() && h.busy());
        drop(held);
        assert_eq!(*lay(&mut h, &code, &t), fresh(&code, &t));
    }

    #[test]
    fn unchanged_lines_keep_their_colours_while_an_edit_is_read() {
        let t = theme();
        let mut h = Highlights::default();
        let old = lay(&mut h, &lines(&["let a = 1;", "let b = 2;"]), &t);
        let gate = Arc::clone(&h.gate);
        let _held = gate.lock().unwrap();
        let now = show(&mut h, "rust", &lines(&["let a = 1;", "let b = 20;"]), &t).unwrap();
        assert_eq!(now[0], old[0]);
        // `let b = 20;`: what was before the typed `0` stays, what was after moves along.
        let moved: LineColors = old[1].iter().map(|(r, c)| if r.start < 9 { (r.clone(), *c) } else { (r.start + 1..r.end + 1, *c) }).collect();
        assert!(!moved.is_empty());
        assert_eq!(now[1], moved);
    }

    #[test]
    fn a_changed_line_carries_the_colours_that_still_fit() {
        let (a, b) = (Color32::RED, Color32::BLUE);
        let edit = |old: &str, spans: &[(Range<usize>, Color32)], new: &str| {
            let spans = spans.to_vec();
            carried(Some((old, &spans)), Some((old, &spans)), new)
        };
        // Typed inside a stretch, after a multi-byte char: it covers what was typed.
        assert_eq!(edit("é \"😀\" x", &[(2..5, a), (6..7, b)], "é \"😀y\" x"), vec![(2..6, a), (7..8, b)]);
        // Typed between stretches: the new char is plain.
        assert_eq!(edit("é=1", &[(0..1, a), (2..3, b)], "é =1"), vec![(0..1, a), (3..4, b)]);
        // Deleted: clamped to the new length.
        assert_eq!(edit("é😀é", &[(0..3, a)], "é"), vec![(0..1, a)]);
        // A line split in two, and joined again.
        let whole = vec![(0..2, a), (3..5, b)];
        assert_eq!(carried(None, Some(("ab cd", &whole)), "cd"), vec![(0..2, b)]);
        let (left, right) = (vec![(0..2, a)], vec![(0..2, b)]);
        assert_eq!(carried(Some(("ab", &left)), Some(("cd", &right)), "abcd"), vec![(0..2, a), (2..4, b)]);
    }

    #[test]
    fn languages_resolve_or_give_none() {
        let code = lines(&["x = 1"]);
        let t = theme();
        let mut h = Highlights::default();
        assert!(show(&mut h, "py", &code, &t).is_some());
        assert!(show(&mut h, "RS", &code, &t).is_some());
        assert!(show(&mut h, "nosuchlang", &code, &t).is_none());
        assert!(show(&mut h, "", &code, &t).is_none());
    }

    #[test]
    fn a_line_is_read_again_only_when_it_or_the_state_before_it_changes() {
        let t = theme();
        let a = lines(&["let a = 1;", "let b = 2;", "let c = 3;"]);
        let mut h = Highlights::default();
        lay(&mut h, &a, &t);
        lay(&mut h, &a, &t);
        assert_eq!(highlighted(&h), 3);
        let b = lines(&["let a = 1;", "let b = 20;", "let c = 3;"]);
        assert_eq!(*lay(&mut h, &b, &t), fresh(&b, &t));
        assert_eq!(highlighted(&h), 4);
        let c = lines(&["/*", "let b = 20;", "let c = 3;"]);
        assert_eq!(*lay(&mut h, &c, &t), fresh(&c, &t));
        assert_eq!(highlighted(&h), 7);
    }

    #[test]
    fn a_block_not_asked_for_is_dropped() {
        let t = theme();
        let a = lines(&["let a = 1;"]);
        let b = lines(&["let b = 2;"]);
        let mut h = Highlights::default();
        h.colors(&Context::default(), "rust", &a, &t);
        h.colors(&Context::default(), "rust", &b, &t);
        h.end_layout();
        while h.busy() {
            h.poll();
            std::thread::yield_now();
        }
        lay(&mut h, &a, &t);
        assert_eq!(h.kept.len(), 1);
        lay(&mut h, &b, &t);
        assert_eq!(highlighted(&h), 3);
    }
}
