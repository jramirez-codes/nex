//! Scrollback search (Ctrl+Shift+F) and link detection (Ctrl+hover / Ctrl+click).
//!
//! The search keeps its compiled regex and, while output streams, rescans the scrollback at
//! most every [`RESCAN_INTERVAL`]; a new query is always searched at once.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::Term;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Direction, Point};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};

use crate::pane::PaneId;

/// Upper bound on matches we track, so a one-letter query in a huge scrollback stays cheap.
const MAX_MATCHES: usize = 10_000;

/// How often the scrollback is searched again while output streams: at most this often, since
/// each scan holds the terminal lock and so stalls the shell's output.
const RESCAN_INTERVAL: Duration = Duration::from_millis(150);

/// Same URL pattern Alacritty uses for its default hint.
const URL_REGEX: &str = "(ipfs:|ipns:|magnet:|mailto:|gemini://|gopher://|https://|http://|news:|file:|git://|ssh:|ftp://)[^\u{0000}-\u{001F}\u{007F}-\u{009F}<>\"\\s{-}\\^⟨⟩`]+";

pub struct Search {
    pub pane: PaneId,
    pub query: String,
    /// All matches, oldest (top of scrollback) first.
    pub matches: Vec<Match>,
    /// Index of the focused match in `matches`.
    pub index: Option<usize>,
    searched_query: Option<String>,
    searched_generation: u64,
    /// See [`Search::results_generation`].
    results_generation: u64,
    /// The query's compiled regex, made for `searched_query`; `None` for an empty or invalid one.
    regex: Option<RegexSearch>,
    /// When the last scan ran.
    searched_at: Option<Instant>,
    /// Output changed since the last scan and the rescan was held back.
    held: bool,
    /// How many scans have run.
    #[cfg(test)]
    pub scans: usize,
    /// How many times a query has been compiled.
    #[cfg(test)]
    pub compiles: usize,
}

/// A number no other set of search results has had, in this search or any other.
fn next_results_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Search {
    pub fn new(pane: PaneId) -> Self {
        Self {
            pane,
            query: String::new(),
            matches: Vec::new(),
            index: None,
            searched_query: None,
            searched_generation: 0,
            results_generation: next_results_generation(),
            regex: None,
            searched_at: None,
            held: false,
            #[cfg(test)]
            scans: 0,
            #[cfg(test)]
            compiles: 0,
        }
    }

    /// Identifies the contents of `matches`: a new number each time they are searched for
    /// again, never shared with another `Search`. With `index`, it stands for everything the
    /// search draws on the grid, so a frame can be compared to the last one without comparing
    /// (or copying) the matches themselves.
    pub fn results_generation(&self) -> u64 {
        self.results_generation
    }

    pub fn current(&self) -> Option<&Match> {
        self.index.and_then(|i| self.matches.get(i))
    }

    /// Re-run the search if the query or the terminal contents changed. Returns the point to
    /// scroll to when the query changed (jump to the most recent match, like Ghostty). While
    /// output streams, the same query is searched again at most every [`RESCAN_INTERVAL`]; the
    /// matches drawn stay as they were until then.
    pub fn refresh<T>(&mut self, term: &Term<T>, generation: u64) -> Option<Point> {
        self.refresh_at(term, generation, Instant::now())
    }

    fn refresh_at<T>(&mut self, term: &Term<T>, generation: u64, now: Instant) -> Option<Point> {
        let query_changed = self.searched_query.as_deref() != Some(self.query.as_str());
        if query_changed {
            self.searched_query = Some(self.query.clone());
            self.regex = compile(&self.query);
            #[cfg(test)]
            {
                self.compiles += 1;
            }
        } else {
            let due = self.searched_at.is_none_or(|at| now.saturating_duration_since(at) >= RESCAN_INTERVAL);
            if generation == self.searched_generation {
                if !(self.held && due) {
                    return None;
                }
            } else if !due {
                self.held = true;
                return None;
            }
        }
        self.scan(term, generation, now);

        if query_changed {
            self.index = self.matches.len().checked_sub(1);
            self.current().map(|m| *m.start())
        } else {
            self.clamp_index();
            None
        }
    }

    /// Search again now if output changed since the last scan (results held back while it
    /// streams), so stepping moves through what's on screen rather than matches up to
    /// [`RESCAN_INTERVAL`] old. Does nothing while the query has changed: the next frame's
    /// [`Search::refresh`] searches that and jumps to its newest match.
    pub fn catch_up<T>(&mut self, term: &Term<T>, generation: u64) {
        let query_same = self.searched_query.as_deref() == Some(self.query.as_str());
        if query_same && (self.held || generation != self.searched_generation) {
            self.scan(term, generation, Instant::now());
            self.clamp_index();
        }
    }

    /// Content changed under us: keep the same position, clamped.
    fn clamp_index(&mut self) {
        self.index = self.index.map(|i| i.min(self.matches.len().saturating_sub(1)));
        if self.matches.is_empty() {
            self.index = None;
        }
    }

    /// Search the whole scrollback with the compiled regex and record that it was done.
    fn scan<T>(&mut self, term: &Term<T>, generation: u64, now: Instant) {
        self.matches = match self.regex.as_mut() {
            Some(regex) => find_all(term, regex),
            None => Vec::new(),
        };
        #[cfg(test)]
        {
            self.scans += 1;
        }
        self.searched_generation = generation;
        self.searched_at = Some(now);
        self.held = false;
        self.results_generation = next_results_generation();
    }

    /// How long until results held back while output streams are due to be searched again,
    /// so the caller can schedule a frame then; `None` when nothing is held back.
    pub fn rescan_due(&self) -> Option<Duration> {
        self.rescan_due_at(Instant::now())
    }

    fn rescan_due_at(&self, now: Instant) -> Option<Duration> {
        if !self.held {
            return None;
        }
        let since = self.searched_at.map_or(RESCAN_INTERVAL, |at| now.saturating_duration_since(at));
        Some(RESCAN_INTERVAL.saturating_sub(since))
    }

    /// Move to the next older (`up`) or newer match, wrapping around. Returns where to scroll.
    pub fn step(&mut self, up: bool) -> Option<Point> {
        let n = self.matches.len();
        if n == 0 {
            return None;
        }
        let i = match self.index {
            None => n - 1,
            Some(i) if up => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
        };
        self.index = Some(i);
        Some(*self.matches[i].start())
    }
}

/// Escape regex metacharacters so the query is matched literally.
fn escape(query: &str) -> String {
    let mut out = String::with_capacity(query.len() * 2);
    for c in query.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The regex for a literal `query`; `None` when it is empty or doesn't compile.
fn compile(query: &str) -> Option<RegexSearch> {
    if query.is_empty() {
        return None;
    }
    RegexSearch::new(&escape(query)).ok()
}

fn find_all<T>(term: &Term<T>, regex: &mut RegexSearch) -> Vec<Match> {
    let start = Point::new(term.topmost_line(), Column(0));
    let end = Point::new(term.bottommost_line(), term.last_column());
    RegexIter::new(start, end, Direction::Right, term, regex).take(MAX_MATCHES).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub range: Match,
    pub uri: String,
}

/// What a link lookup under the pointer depends on: the pane, the cell on screen, the
/// scrollback offset it was drawn at, the grid's size (a resize reflows the text without new
/// output) and the terminal's contents (its output generation).
/// While these stay the same, so does the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoverKey {
    pub pane: PaneId,
    /// Column and line of the cell on screen (0 is the top line shown).
    pub cell: (usize, usize),
    pub display_offset: usize,
    /// Columns and lines of the grid.
    pub grid: (usize, usize),
    pub generation: u64,
}

pub struct LinkFinder {
    regex: Option<RegexSearch>,
    /// The last lookup made under the pointer and what it found (see [`LinkFinder::cached`]).
    last: Option<(HoverKey, Option<Link>)>,
}

impl LinkFinder {
    pub fn new() -> Self {
        Self { regex: RegexSearch::new(URL_REGEX).ok(), last: None }
    }

    /// The answer remembered for `key`: `Some(link or none)` when the last lookup was made
    /// for the same key, else `None` (look it up with [`LinkFinder::link_at`], then
    /// [`LinkFinder::remember`] it).
    pub fn cached(&self, key: &HoverKey) -> Option<Option<Link>> {
        self.last.as_ref().filter(|(k, _)| k == key).map(|(_, link)| link.clone())
    }

    /// Remember what a lookup for `key` found.
    pub fn remember(&mut self, key: HoverKey, link: Option<Link>) {
        self.last = Some((key, link));
    }

    /// Find an OSC 8 hyperlink or a plain-text URL under `point`.
    pub fn link_at<T>(&mut self, term: &Term<T>, point: Point) -> Option<Link> {
        let grid = term.grid();
        if point.line < term.topmost_line() || point.line > term.bottommost_line() {
            return None;
        }

        // Explicit hyperlinks (OSC 8), e.g. from `ls --hyperlink` or gcc diagnostics.
        if let Some(link) = grid[point].hyperlink() {
            let same = |p: Point| grid[p].hyperlink().is_some_and(|h| h.id() == link.id());
            let mut start = point;
            while start.column.0 > 0 && same(Point::new(start.line, start.column - 1)) {
                start.column -= 1;
            }
            let mut end = point;
            while end.column < term.last_column() && same(Point::new(end.line, end.column + 1)) {
                end.column += 1;
            }
            return Some(Link { range: start..=end, uri: link.uri().to_string() });
        }

        // Plain URLs; search a few lines around the point so wrapped URLs are found.
        let regex = self.regex.as_mut()?;
        let start = Point::new(std::cmp::max(point.line - 3i32, term.topmost_line()), Column(0));
        let end = Point::new(std::cmp::min(point.line + 3i32, term.bottommost_line()), term.last_column());
        let m = RegexIter::new(start, end, Direction::Right, term, regex).find(|m| m.contains(&point))?;

        // Drop trailing punctuation that's almost never part of the URL ("see https://x.org.").
        let mut uri = term.bounds_to_string(*m.start(), *m.end());
        let mut end = *m.end();
        while uri.ends_with(['.', ',', ';', ':', '!', '?', ')', '\'', '"']) && uri.len() > 8 {
            // Keep a closing paren if the URL has a matching opening one (Wikipedia links).
            if uri.ends_with(')') && uri.matches('(').count() >= uri.matches(')').count() {
                break;
            }
            uri.pop();
            end = end.sub(term, Boundary::None, 1);
        }
        if end < point {
            return None;
        }
        Some(Link { range: *m.start()..=end, uri })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::index::Line;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::term::test::TermSize;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    fn term_with(text: &str) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &TermSize::new(60, 10), VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, text.replace('\n', "\r\n").as_bytes());
        term
    }

    #[test]
    fn literal_search_finds_all_matches() {
        let term = term_with("foo.bar\nfoo bar\nfooXbar\n");
        let matches = find_all(&term, &mut compile("foo.bar").unwrap());
        assert_eq!(matches.len(), 1, "query must be matched literally, not as a regex");
        assert_eq!(find_all(&term, &mut compile("foo").unwrap()).len(), 3);
        assert!(compile("").is_none());
    }

    /// The frame cache keys on the generation instead of the matches, so it has to change
    /// exactly when the matches may have.
    #[test]
    fn results_generation_changes_only_when_the_search_is_rerun() {
        let term = term_with("foo\nfoo\nbar\n");
        let mut search = Search::new(1);
        search.query = "foo".into();
        let fresh = search.results_generation();
        let t0 = Instant::now();
        let later = |ms: u64| t0 + Duration::from_millis(ms);
        search.refresh_at(&term, 1, t0);
        let first = search.results_generation();
        assert_ne!(first, fresh, "new matches, new generation");
        assert_eq!(search.matches.len(), 2);

        // Nothing changed: no search, same generation. Stepping only moves the index.
        search.refresh_at(&term, 1, later(500));
        search.step(true);
        assert_eq!(search.results_generation(), first);
        assert_eq!(search.index, Some(0));

        // New terminal contents, then a new query: searched again each time.
        search.refresh_at(&term, 2, later(1000));
        let second = search.results_generation();
        assert_ne!(second, first);
        search.query = "bar".into();
        search.refresh_at(&term, 2, later(1001));
        assert_ne!(search.results_generation(), second);

        // Another search never reuses a generation, so one replacing this one between two
        // frames can't be mistaken for it.
        let mut other = Search::new(1);
        other.query = "bar".into();
        other.refresh(&term, 2);
        assert_ne!(other.results_generation(), search.results_generation());
    }

    fn append(term: &mut Term<VoidListener>, parser: &mut Processor<StdSyncHandler>, text: &str) {
        parser.advance(term, text.replace('\n', "\r\n").as_bytes());
    }

    fn spans(search: &Search) -> Vec<(Point, Point)> {
        search.matches.iter().map(|m| (*m.start(), *m.end())).collect()
    }

    #[test]
    fn streaming_output_is_searched_at_most_every_interval() {
        let mut term = term_with("foo\n");
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        let mut search = Search::new(1);
        search.query = "foo".into();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        search.refresh_at(&term, 1, t0);
        assert_eq!((search.scans, search.compiles, search.matches.len()), (1, 1, 1));

        for g in 1..=20u64 {
            append(&mut term, &mut parser, "foo\n");
            assert_eq!(search.refresh_at(&term, 1 + g, at(g)), None);
            assert_eq!(search.scans, 1, "held back");
            assert_eq!(search.matches.len(), 1, "old matches stay");
            assert!(search.rescan_due_at(at(g)).is_some_and(|d| d <= RESCAN_INTERVAL));
        }
        assert_eq!(search.refresh_at(&term, 21, at(149)), None);
        assert_eq!(search.scans, 1);

        search.refresh_at(&term, 21, at(150));
        assert_eq!(search.scans, 2);
        assert_eq!(search.matches.len(), 21);
        assert_eq!(search.rescan_due_at(at(150)), None);
        assert_eq!(search.compiles, 1, "the regex is reused");
    }

    #[test]
    fn settled_results_equal_a_fresh_search() {
        let mut term = term_with("foo\n");
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        let mut search = Search::new(1);
        search.query = "foo".into();
        let t0 = Instant::now();
        search.refresh_at(&term, 1, t0);
        for g in 1..=30u64 {
            append(&mut term, &mut parser, "xfoo bar\n");
            search.refresh_at(&term, 1 + g, t0 + Duration::from_millis(g));
        }
        search.refresh_at(&term, 31, t0 + Duration::from_millis(400));
        let mut fresh = Search::new(2);
        fresh.query = "foo".into();
        fresh.refresh_at(&term, 31, t0);
        assert_eq!(spans(&search), spans(&fresh));
        assert!(!search.matches.is_empty());
    }

    #[test]
    fn a_new_query_is_searched_at_once() {
        let term = term_with("foo\nbar\n");
        let mut search = Search::new(1);
        search.query = "foo".into();
        let t0 = Instant::now();
        search.refresh_at(&term, 1, t0);
        search.query = "bar".into();
        let jump = search.refresh_at(&term, 1, t0 + Duration::from_millis(1));
        assert_eq!((search.scans, search.compiles), (2, 2));
        assert_eq!(jump, Some(Point::new(Line(1), Column(0))));
    }

    #[test]
    fn idle_search_requests_no_repaint() {
        let term = term_with("foo\n");
        let mut search = Search::new(1);
        search.query = "foo".into();
        let t0 = Instant::now();
        search.refresh_at(&term, 1, t0);
        for ms in [0, 10, 150, 10_000] {
            assert_eq!(search.rescan_due_at(t0 + Duration::from_millis(ms)), None);
        }
    }

    /// Cost of searching a busy 10 000-line scrollback for one second of streaming output:
    /// a fresh compile and scan on every generation (before) against `refresh_at` (after).
    /// Run with `cargo test --release measure_streaming_search_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_streaming_search_cost() {
        let config = Config { scrolling_history: 10_000, ..Config::default() };
        let mut term = Term::new(config, &TermSize::new(60, 10), VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        for i in 0..10_000 {
            append(&mut term, &mut parser, &format!("line {i} foo\n"));
        }
        let t0 = Instant::now();
        let mut before = Duration::ZERO;
        let mut after = Duration::ZERO;
        let mut search = Search::new(1);
        search.query = "foo".into();
        search.refresh_at(&term, 0, t0);
        for g in 1..=1000u64 {
            append(&mut term, &mut parser, "more output\n");
            let started = Instant::now();
            let found = find_all(&term, &mut compile("foo").unwrap());
            before += started.elapsed();
            std::hint::black_box(found);
            let started = Instant::now();
            search.refresh_at(&term, g, t0 + Duration::from_millis(g));
            after += started.elapsed();
        }
        println!("streaming search, 1 s at 1 generation/ms: before {before:?}, after {after:?} ({} scans)", search.scans);
    }

    #[test]
    fn finds_url_and_strips_trailing_period() {
        let term = term_with("see https://example.com/path. ok\n");
        let mut finder = LinkFinder::new();
        let link = finder.link_at(&term, Point::new(Line(0), Column(10))).expect("url");
        assert_eq!(link.uri, "https://example.com/path");
        assert!(finder.link_at(&term, Point::new(Line(0), Column(1))).is_none());
    }

    /// Enter/F3 while output streams steps through what's on screen, not through matches held
    /// back for up to [`RESCAN_INTERVAL`].
    #[test]
    fn stepping_catches_up_with_held_back_output() {
        let mut term = term_with("foo\n");
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        let mut search = Search::new(1);
        search.query = "foo".into();
        let t0 = Instant::now();
        search.refresh_at(&term, 1, t0);
        assert_eq!(search.matches.len(), 1);

        append(&mut term, &mut parser, "foo\nfoo\n");
        search.refresh_at(&term, 2, t0 + Duration::from_millis(10));
        assert_eq!(search.matches.len(), 1, "held back while output streams");
        search.catch_up(&term, 2);
        assert_eq!(search.matches.len(), 3, "searched again before stepping");
        assert_eq!(search.rescan_due(), None, "nothing held back any more");
        assert_eq!(search.index, Some(0), "the position is kept");

        // Up to date already: no scan.
        let scans = search.scans;
        search.catch_up(&term, 2);
        assert_eq!(search.scans, scans);
        // A new query is left to the next frame's refresh, which jumps to its newest match.
        search.query = "bar".into();
        search.catch_up(&term, 3);
        assert_eq!(search.scans, scans);
    }

    #[test]
    fn a_remembered_lookup_is_returned_only_for_the_same_key() {
        let mut finder = LinkFinder::new();
        let key = HoverKey { pane: 1, cell: (4, 2), display_offset: 0, grid: (80, 24), generation: 7 };
        assert_eq!(finder.cached(&key), None, "nothing looked up yet");
        finder.remember(key, None);
        assert_eq!(finder.cached(&key), Some(None), "no link there, remembered");
        let link = Link { range: Point::new(Line(2), Column(0))..=Point::new(Line(2), Column(9)), uri: "https://example.com".into() };
        finder.remember(key, Some(link.clone()));
        assert_eq!(finder.cached(&key), Some(Some(link)));
        for other in [
            HoverKey { pane: 2, ..key },
            HoverKey { cell: (5, 2), ..key },
            HoverKey { display_offset: 1, ..key },
            HoverKey { grid: (100, 24), ..key },
            HoverKey { generation: 8, ..key },
        ] {
            assert_eq!(finder.cached(&other), None, "{other:?} must be looked up again");
        }
    }
}
