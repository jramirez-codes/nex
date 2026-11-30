//! Who calls a symbol.

use crate::Result;
use crate::model::EdgeKind;
use crate::query::{Page, Paged, Ref, refs_into};
use crate::savings::Tokenizer;
use crate::store::Store;

/// The references to node `id` through `calls` edges only, sorted and paged as [`refs_into`]
/// does.
pub fn callers(store: &dyn Store, tokenizer: &dyn Tokenizer, id: &str, page: &Page) -> Result<Paged<Ref>> {
    refs_into(store, tokenizer, id, Some(EdgeKind::Calls), page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::query::test_support::fixture;
    use crate::savings::tokenizer::CharsDiv4;

    fn from_ids(refs: &[Ref]) -> Vec<String> {
        refs.iter().map(|r| r.node.id.clone()).collect()
    }

    #[test]
    fn an_unknown_id_is_not_found() {
        let (_dir, store) = fixture();
        assert!(matches!(callers(&store, &CharsDiv4, "src/x.rs::nope", &Page::default()), Err(Error::NotFound(_))));
    }

    #[test]
    fn pages_by_limit_and_cursor() {
        let (_dir, store) = fixture();
        let run = |page: &Page| callers(&store, &CharsDiv4, "src/util.rs::helper", page).unwrap();
        let all = run(&Page::default());
        let mut page = Page { limit: 1, ..Page::default() };
        let mut got = Vec::new();
        loop {
            let found = run(&page);
            assert_eq!(found.items.len(), 1);
            got.extend(from_ids(&found.items));
            if got.len() == 1 {
                assert_eq!(found.next_cursor.as_deref(), Some("1"));
            }
            let Some(next) = found.next_cursor else { break };
            page.cursor = Some(next);
        }
        assert_eq!(got, from_ids(&all.items));
    }

    #[test]
    fn a_tiny_budget_gives_one_row() {
        let (_dir, store) = fixture();
        let tiny = callers(&store, &CharsDiv4, "src/util.rs::helper", &Page { max_tokens: 1, ..Page::default() }).unwrap();
        assert_eq!((tiny.items.len(), tiny.truncated), (1, true));
    }

    #[test]
    fn finds_only_calls() {
        let (_dir, store) = fixture();
        let found = callers(&store, &CharsDiv4, "src/util.rs::helper", &Page::default()).unwrap();
        assert_eq!(from_ids(&found.items), ["src/lib.rs::Config::new", "src/parser.rs::Parser::parse"]);
        assert!(found.items.windows(2).all(|w| w[0].edge.confidence >= w[1].edge.confidence));
        // Token only has `references` edges.
        let token = callers(&store, &CharsDiv4, "src/parser.rs::Token", &Page::default()).unwrap();
        assert!(token.items.is_empty());
    }
}
