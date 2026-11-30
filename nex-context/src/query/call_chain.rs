//! What a symbol calls (or what calls it), transitively.

use std::collections::HashSet;

use crate::model::{Edge, EdgeKind};
use crate::query::{Budget, ChainStep, MAX_EDGES, Page, Paged, check_fresh};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// The depth `get_call_chain` uses when the call gives none.
pub const DEFAULT_DEPTH: usize = 3;
/// The deepest a chain goes; larger requests are clamped to it.
pub const MAX_DEPTH: usize = 6;

/// Which way a chain follows `calls` edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// What the symbol calls, then what those call, …
    Callees,
    /// Who calls the symbol, then who calls those, …
    Callers,
}

impl Direction {
    /// `"callees"` / `"callers"`: the `direction` argument.
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::Callees => "callees",
            Direction::Callers => "callers",
        }
    }

    pub fn parse(s: &str) -> Option<Direction> {
        [Direction::Callees, Direction::Callers].into_iter().find(|d| d.as_str() == s)
    }
}

/// The `calls` edges reachable from node `id` in `direction`, breadth first, down to `depth`
/// levels (at most [`MAX_DEPTH`]). Within a node, edges are ordered by confidence (highest
/// first), then by the far end's id. An edge to a node already reached is a `revisit` step and
/// isn't followed again, so cycles end. The walk stops at [`MAX_EDGES`] steps (the page is then
/// `truncated`). Each row costs the tokens of all its columns in the `call_chain` table
/// ([`Budget::take_row`]); the first row is kept even when it alone is over the budget. `InvalidArgs` when `depth` is 0, `NotFound` when `id`
/// is not a node.
pub fn call_chain(
    store: &dyn Store,
    tokenizer: &dyn Tokenizer,
    id: &str,
    direction: Direction,
    depth: usize,
    page: &Page,
) -> Result<Paged<ChainStep>> {
    let offset = page.offset()?;
    if depth == 0 {
        return Err(Error::InvalidArgs("depth must be at least 1".into()));
    }
    if store.node(id)?.is_none() {
        return Err(Error::NotFound(format!("no symbol with id {id}")));
    }
    let (steps, capped) = walk(store, id, direction, depth.min(MAX_DEPTH))?;
    let total = steps.len();
    let mut budget = Budget::new(tokenizer, page.max_tokens);
    let mut items = Vec::new();
    let mut truncated = false;
    for step in steps.into_iter().skip(offset).take(page.limit) {
        let fits = budget.take_row(&[
            &step.depth.to_string(),
            &step.edge.from,
            &step.edge.to,
            &format!("{:.2}", step.edge.confidence),
            &step.revisit.to_string(),
            &step.node.file,
            &format!("{}-{}", step.node.span.start_line, step.node.span.end_line),
            &step.node.signature,
        ]);
        if !fits {
            truncated = true;
            if items.is_empty() {
                items.push(step);
            }
            break;
        }
        items.push(step);
    }
    // The rows report spans: files changed since indexing are refreshed first.
    check_fresh(store, items.iter().map(|s| s.node.file.as_str()))?;
    let end = offset.saturating_add(items.len());
    let next_cursor = (end < total).then(|| Page::cursor_at(end));
    Ok(Paged { items, next_cursor, truncated: truncated || capped })
}

/// The end of `edge` a walk in `direction` goes to.
fn far_end(direction: Direction, edge: &Edge) -> &str {
    match direction {
        Direction::Callees => &edge.to,
        Direction::Callers => &edge.from,
    }
}

/// Every step of the chain from `id`, and whether it was cut off at [`MAX_EDGES`] steps.
fn walk(store: &dyn Store, id: &str, direction: Direction, depth: usize) -> Result<(Vec<ChainStep>, bool)> {
    let mut visited = HashSet::from([id.to_string()]);
    let mut frontier = vec![id.to_string()];
    let mut steps = Vec::new();
    for level in 1..=depth {
        let mut next = Vec::new();
        for from in &frontier {
            let mut edges = match direction {
                Direction::Callees => store.edges_from(from, Some(EdgeKind::Calls), MAX_EDGES)?,
                Direction::Callers => store.edges_to(from, Some(EdgeKind::Calls), MAX_EDGES)?,
            };
            edges.sort_by(|a, b| b.confidence.total_cmp(&a.confidence).then_with(|| far_end(direction, a).cmp(far_end(direction, b))));
            for edge in edges {
                let far = far_end(direction, &edge).to_string();
                let Some(node) = store.node(&far)? else { continue };
                let revisit = !visited.insert(far.clone());
                steps.push(ChainStep { depth: level, edge, node, revisit });
                if !revisit {
                    next.push(far);
                }
                if steps.len() >= MAX_EDGES {
                    return Ok((steps, true));
                }
            }
        }
        frontier = next;
    }
    Ok((steps, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::test_support::{fixture, repo};
    use crate::savings::tokenizer::CharsDiv4;
    use crate::store::SnapshotStore;

    const RUN: &str = "src/lib.rs::run";
    const HELPER: &str = "src/util.rs::helper";
    const NEW: &str = "src/parser.rs::Parser::new";
    const PARSE: &str = "src/parser.rs::Parser::parse";
    const NEXT: &str = "src/parser.rs::Parser::next_token";

    fn chain(store: &SnapshotStore, id: &str, direction: Direction, depth: usize) -> Paged<ChainStep> {
        call_chain(store, &CharsDiv4, id, direction, depth, &Page::default()).unwrap()
    }

    fn at(page: &Paged<ChainStep>, depth: usize) -> Vec<&str> {
        page.items.iter().filter(|s| s.depth == depth).map(|s| s.node.id.as_str()).collect()
    }

    fn has(page: &Paged<ChainStep>, depth: usize, from: &str, to: &str, revisit: bool) -> bool {
        page.items.iter().any(|s| s.depth == depth && s.edge.from == from && s.edge.to == to && s.revisit == revisit)
    }

    #[test]
    fn follows_callees_and_marks_the_cycle() {
        let (_dir, store) = fixture();
        let all = chain(&store, RUN, Direction::Callees, 3);
        assert!(at(&all, 1).contains(&NEW) && at(&all, 1).contains(&PARSE));
        assert!(at(&all, 2).contains(&NEXT) && at(&all, 2).contains(&HELPER));
        assert!(has(&all, 3, NEXT, PARSE, true));
        assert!(all.items.iter().any(|s| s.depth == 3 && s.edge.from == HELPER && s.edge.to == "src/util.rs::square"));
        let mut seen = HashSet::new();
        for step in all.items.iter().filter(|s| !s.revisit) {
            assert!(seen.insert(step.node.id.as_str()), "{}", step.node.id);
        }
        assert!(all.items.windows(2).all(|w| w[0].depth <= w[1].depth));
        let from_run: Vec<f32> = all.items.iter().filter(|s| s.edge.from == RUN).map(|s| s.edge.confidence).collect();
        assert!(from_run.windows(2).all(|w| w[0] >= w[1]));
        assert_eq!((all.next_cursor, all.truncated), (None, false));
    }

    #[test]
    fn depth_is_limited_and_clamped() {
        let (_dir, store) = fixture();
        let one = chain(&store, RUN, Direction::Callees, 1);
        assert!(!one.items.is_empty() && one.items.iter().all(|s| s.depth == 1));
        let deep = chain(&store, RUN, Direction::Callees, 100);
        assert!(deep.items.iter().all(|s| s.depth <= MAX_DEPTH));
        let zero = call_chain(&store, &CharsDiv4, RUN, Direction::Callees, 0, &Page::default());
        assert!(matches!(zero, Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn follows_callers() {
        let (_dir, store) = fixture();
        let up = chain(&store, HELPER, Direction::Callers, 2);
        let mut direct = at(&up, 1);
        direct.sort_unstable();
        assert_eq!(direct, ["src/lib.rs::Config::new", PARSE]);
        assert!(at(&up, 2).contains(&RUN) && at(&up, 2).contains(&NEXT));
    }

    #[test]
    fn a_tight_cycle_ends() {
        let (_dir, store) = repo(&[("src/lib.rs", "pub fn a() { b() }\npub fn b() { c() }\npub fn c() { a() }\n")]);
        let all = chain(&store, "src/lib.rs::a", Direction::Callees, 6);
        assert_eq!(all.items.len(), 3);
        assert!(has(&all, 3, "src/lib.rs::c", "src/lib.rs::a", true));
        assert!(all.items[2].revisit);
    }

    #[test]
    fn an_unknown_id_is_not_found() {
        let (_dir, store) = fixture();
        let none = call_chain(&store, &CharsDiv4, "nope", Direction::Callees, 1, &Page::default());
        assert!(matches!(none, Err(Error::NotFound(_))));
    }

    #[test]
    fn pages_by_cursor_and_budget() {
        let (_dir, store) = fixture();
        let all = chain(&store, RUN, Direction::Callees, DEFAULT_DEPTH);
        let mut page = Page { limit: 1, ..Page::default() };
        let mut items = Vec::new();
        loop {
            let got = call_chain(&store, &CharsDiv4, RUN, Direction::Callees, DEFAULT_DEPTH, &page).unwrap();
            items.extend(got.items);
            match got.next_cursor {
                Some(cursor) => page.cursor = Some(cursor),
                None => break,
            }
        }
        assert_eq!(items, all.items);
        let tiny = Page { max_tokens: 1, ..Page::default() };
        let tiny = call_chain(&store, &CharsDiv4, RUN, Direction::Callees, DEFAULT_DEPTH, &tiny).unwrap();
        assert_eq!((tiny.items.len(), tiny.truncated, tiny.next_cursor.as_deref()), (1, true, Some("1")));
    }

    #[test]
    fn a_changed_file_on_the_page_is_stale() {
        let (dir, store) = crate::query::test_support::fixture();
        let path = dir.path().join("src/parser.rs");
        std::fs::write(&path, format!("// edited\n{}", std::fs::read_to_string(&path).unwrap())).unwrap();
        let chain = call_chain(&store, &CharsDiv4, "src/lib.rs::Config::new", Direction::Callees, 3, &Page::default());
        let any = call_chain(&store, &CharsDiv4, "src/parser.rs::Parser::parse", Direction::Callees, 3, &Page::default());
        assert!(
            [chain, any].into_iter().any(|r| matches!(r, Err(Error::Stale { files }) if files == ["src/parser.rs"])),
            "a step in src/parser.rs reports it stale"
        );
    }
}
