//! Symbols by name.

use crate::model::{Node, NodeKind};
use crate::query::{Budget, Page, Paged, take_symbol_row};
use crate::savings::Tokenizer;
use crate::store::{NodeEntry, Store};
use crate::{Error, Result};

/// How well a symbol matches a pattern, best first.
#[derive(PartialOrd, Ord, PartialEq, Eq, Clone, Copy, Debug)]
enum Tier {
    /// The name or qualified name is the pattern.
    Exact,
    /// The name or qualified name starts with the pattern.
    Prefix,
    /// The name or qualified name contains the pattern, ignoring case.
    Substring,
    /// The pattern's words start words of the qualified name, in order.
    Subword,
}

/// The best [`Tier`] at which `pattern` (`pattern_lower` in lowercase) matches the symbol, or
/// `None`.
fn tier(pattern: &str, pattern_lower: &str, entry: NodeEntry<'_>) -> Option<Tier> {
    let (name, qual_name) = (&entry.node.name, &entry.node.qual_name);
    if name == pattern || qual_name == pattern {
        return Some(Tier::Exact);
    }
    if name.starts_with(pattern) || qual_name.starts_with(pattern) {
        return Some(Tier::Prefix);
    }
    if entry.name_lower.contains(pattern_lower) || entry.qual_lower.contains(pattern_lower) {
        return Some(Tier::Substring);
    }
    subword_match(&subwords(pattern), &subwords(qual_name)).then_some(Tier::Subword)
}

/// `s` in lowercase words: split at every non-alphanumeric character (which is dropped) and
/// where a lowercase letter or digit is followed by an uppercase one.
fn subwords(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut after_lower = false;
    for c in s.chars() {
        let boundary = !c.is_alphanumeric() || (after_lower && c.is_uppercase());
        if boundary && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
        after_lower = c.is_lowercase() || c.is_numeric();
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Whether each word of a non-empty `pat` is a prefix of a word of `words`, in order, each word
/// used at most once.
fn subword_match(pat: &[String], words: &[String]) -> bool {
    let mut rest = words.iter();
    !pat.is_empty() && pat.iter().all(|p| rest.any(|w| w.starts_with(p.as_str())))
}

/// What a search keeps of a matching node until the page is cut.
struct Key {
    id: String,
    qual_name: String,
}

/// Nodes whose name or qualified name matches `pattern`, best match first, of `kind` if given
/// and only in files whose path starts with `path_prefix` if given. Each row costs the tokens of
/// all its columns in the symbols table; the first is kept, without its doc, when it alone is
/// over the budget.
pub fn search(
    store: &dyn Store,
    tokenizer: &dyn Tokenizer,
    pattern: &str,
    kind: Option<NodeKind>,
    path_prefix: Option<&str>,
    page: &Page,
) -> Result<Paged<Node>> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return Err(Error::InvalidArgs("pattern is empty".into()));
    }
    let offset = page.offset()?;
    let pattern_lower = pattern.to_lowercase();
    let mut matches: Vec<(Tier, Key)> = Vec::new();
    store.scan_nodes(&mut |entry| {
        let n = entry.node;
        if kind.is_none_or(|want| n.kind == want)
            && path_prefix.is_none_or(|prefix| n.file.starts_with(prefix))
            && let Some(t) = tier(pattern, &pattern_lower, entry)
        {
            matches.push((t, Key { id: n.id.clone(), qual_name: n.qual_name.clone() }));
        }
    })?;
    matches.sort_by(|(at, a), (bt, b)| (at, a.qual_name.len(), &a.qual_name, &a.id).cmp(&(bt, b.qual_name.len(), &b.qual_name, &b.id)));
    let total = matches.len();
    let mut budget = Budget::new(tokenizer, page.max_tokens);
    let mut items = Vec::new();
    let mut truncated = false;
    // Keys consumed, which the cursor counts (a key whose node is gone yields no item).
    let mut consumed = 0;
    for (_, key) in matches.into_iter().skip(offset).take(page.limit) {
        consumed += 1;
        let Some(mut node) = store.node(&key.id)? else { continue };
        if !take_symbol_row(&mut budget, &node) {
            truncated = true;
            if items.is_empty() {
                node.doc = None;
                items.push(node);
            } else {
                consumed -= 1;
            }
            break;
        }
        items.push(node);
    }
    // The rows report spans: files changed since indexing are refreshed first.
    crate::query::check_fresh(store, items.iter().map(|n| n.file.as_str()))?;
    let end = offset.saturating_add(consumed);
    let next_cursor = (end < total).then(|| Page::cursor_at(end));
    Ok(Paged { items, next_cursor, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::test_support::fixture;
    use crate::savings::tokenizer::CharsDiv4;
    use crate::store::SnapshotStore;

    fn run(store: &SnapshotStore, pattern: &str, page: Page) -> Result<Paged<Node>> {
        search(store, &CharsDiv4, pattern, None, None, &page)
    }

    fn all(store: &SnapshotStore, pattern: &str) -> Paged<Node> {
        run(store, pattern, Page::default()).unwrap()
    }

    fn ids(p: &Paged<Node>) -> Vec<&str> {
        p.items.iter().map(|n| n.id.as_str()).collect()
    }

    /// [`tier`] of `node`, with the lowercase forms the store would give.
    fn tier_of(pattern: &str, node: &Node) -> Option<Tier> {
        let (name_lower, qual_lower) = (node.name.to_lowercase(), node.qual_name.to_lowercase());
        tier(pattern, &pattern.to_lowercase(), NodeEntry { node, name_lower: &name_lower, qual_lower: &qual_lower })
    }

    #[test]
    fn splits_and_matches_subwords() {
        assert_eq!(subwords("parseNext_token::X"), ["parse", "next", "token", "x"]);
        let words = subwords("Parser::next_token");
        assert!(subword_match(&subwords("pars tok"), &words));
        assert!(subword_match(&subwords("next_tok"), &words));
        assert!(!subword_match(&subwords("tok next"), &words));
        assert!(!subword_match(&subwords("next next"), &words));
        assert!(!subword_match(&[], &words));
        let (_dir, store) = fixture();
        let node = store.node("src/parser.rs::Parser::next_token").unwrap().unwrap();
        assert_eq!(tier_of("pars tok", &node), Some(Tier::Subword));
    }

    #[test]
    fn ranks_exact_then_prefix_then_substring_then_subword() {
        let (_dir, store) = fixture();
        let parse = all(&store, "parse");
        assert_eq!(parse.items[0].id, "src/parser.rs::Parser::parse");
        assert_eq!(parse.items[1].id, "src/lib.rs::parser");
        let tiers: Vec<_> = parse.items.iter().map(|n| tier_of("parse", n).unwrap()).collect();
        assert!(tiers.is_sorted(), "{tiers:?}");
        let pars = all(&store, "Pars");
        let at = |id: &str| ids(&pars).iter().position(|i| *i == id).unwrap();
        assert!(at("src/parser.rs::Parser") < at("src/parser.rs::Parser::new"));
        assert!(ids(&all(&store, "TOKEN")).contains(&"src/parser.rs::Token"));
        assert!(ids(&all(&store, "next_tok")).contains(&"src/parser.rs::Parser::next_token"));
    }

    #[test]
    fn unknown_pattern_is_empty() {
        let (_dir, store) = fixture();
        assert_eq!(all(&store, "zzz_nothing"), Paged::empty());
        for blank in ["", "  \t"] {
            assert!(matches!(run(&store, blank, Page::default()), Err(Error::InvalidArgs(_))));
        }
    }

    #[test]
    fn ambiguous_name_returns_every_match() {
        let (_dir, store) = fixture();
        let found = all(&store, "new");
        for id in ["src/lib.rs::Config::new", "src/parser.rs::Parser::new"] {
            let node = found.items.iter().find(|n| n.id == id).unwrap();
            assert_eq!(tier_of("new", node), Some(Tier::Exact));
        }
    }

    #[test]
    fn filters_by_kind_and_path() {
        let (_dir, store) = fixture();
        let structs = search(&store, &CharsDiv4, "Parser", Some(NodeKind::Struct), None, &Page::default()).unwrap();
        assert_eq!(ids(&structs), ["src/parser.rs::Parser"]);
        let elsewhere = search(&store, &CharsDiv4, "helper", None, Some("src/lib"), &Page::default()).unwrap();
        assert!(elsewhere.items.is_empty());
    }

    #[test]
    fn limit_and_cursor_round_trip() {
        let (_dir, store) = fixture();
        let whole = all(&store, "p");
        assert_eq!(whole.next_cursor, None);
        let mut page = Page { limit: 2, ..Page::default() };
        let first = run(&store, "p", page.clone()).unwrap();
        assert_eq!((first.items.len(), first.next_cursor.as_deref()), (2, Some("2")));
        let mut got = Vec::new();
        loop {
            let found = run(&store, "p", page.clone()).unwrap();
            got.extend(found.items.iter().map(|n| n.id.clone()));
            let Some(next) = found.next_cursor else { break };
            page.cursor = Some(next);
        }
        assert_eq!(got, ids(&whole));
    }

    #[test]
    fn max_tokens_truncates() {
        let (_dir, store) = fixture();
        let tiny = run(&store, "p", Page { max_tokens: 1, ..Page::default() }).unwrap();
        assert_eq!((tiny.items.len(), tiny.truncated, tiny.next_cursor.as_deref()), (1, true, Some("1")));
        assert_eq!(tiny.items[0].doc, None);
    }

    #[test]
    fn a_row_is_charged_for_every_column() {
        let (_dir, store) = fixture();
        let two = Page { limit: 2, ..Page::default() };
        let whole = run(&store, "p", two.clone()).unwrap();
        // Room for both rows if only name, file, signature and doc were charged.
        let partial = whole
            .items
            .iter()
            .map(|n| CharsDiv4.count(&format!("{} {} {}\n{}", n.qual_name, n.file, n.signature, n.doc.as_deref().unwrap_or(""))))
            .sum();
        let cut = run(&store, "p", Page { max_tokens: partial, ..two }).unwrap();
        assert_eq!((cut.items.len(), cut.truncated), (1, true));
    }

    #[test]
    fn refuses_a_bad_cursor() {
        let (_dir, store) = fixture();
        let bad = Page { cursor: Some("x".into()), ..Page::default() };
        assert!(matches!(run(&store, "p", bad), Err(Error::InvalidArgs(_))));
    }
}
