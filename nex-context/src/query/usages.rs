//! Every reference to a symbol.

use crate::Result;
use crate::query::{Page, Paged, Ref, refs_into};
use crate::savings::Tokenizer;
use crate::store::Store;

/// Every reference to node `id`, of every edge kind (calls, type uses, impls), sorted and paged
/// as [`refs_into`] does.
pub fn usages(store: &dyn Store, tokenizer: &dyn Tokenizer, id: &str, page: &Page) -> Result<Paged<Ref>> {
    refs_into(store, tokenizer, id, None, page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::model::EdgeKind;
    use crate::query::test_support::fixture;
    use crate::savings::tokenizer::CharsDiv4;

    fn from_ids(refs: &[Ref]) -> Vec<String> {
        refs.iter().map(|r| r.node.id.clone()).collect()
    }

    #[test]
    fn an_unknown_id_is_not_found() {
        let (_dir, store) = fixture();
        assert!(matches!(usages(&store, &CharsDiv4, "src/x.rs::nope", &Page::default()), Err(Error::NotFound(_))));
    }

    #[test]
    fn pages_by_limit_and_cursor() {
        let (_dir, store) = fixture();
        let run = |page: &Page| usages(&store, &CharsDiv4, "src/parser.rs::Token", page).unwrap();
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
        let tiny = usages(&store, &CharsDiv4, "src/parser.rs::Token", &Page { max_tokens: 1, ..Page::default() }).unwrap();
        assert_eq!((tiny.items.len(), tiny.truncated), (1, true));
    }

    #[test]
    fn finds_every_kind_of_reference() {
        let (_dir, store) = fixture();
        let token = usages(&store, &CharsDiv4, "src/parser.rs::Token", &Page::default()).unwrap();
        let mut ids = from_ids(&token.items);
        ids.sort();
        assert_eq!(ids, ["src/parser.rs::Parser::next_token", "src/parser.rs::Parser::parse"]);
        for r in &token.items {
            assert_eq!((r.edge.kind, r.node.file.as_str()), (EdgeKind::References, "src/parser.rs"));
            assert!((r.node.span.start_line..=r.node.span.end_line).contains(&r.line), "{r:?}");
        }
        let greeter = usages(&store, &CharsDiv4, "src/lib.rs::Greeter", &Page::default()).unwrap();
        let kinds: Vec<_> = greeter.items.iter().filter(|r| r.node.id == "src/parser.rs::Parser#3").map(|r| r.edge.kind).collect();
        assert_eq!(kinds.len(), 2);
        assert!(kinds.contains(&EdgeKind::Implements) && kinds.contains(&EdgeKind::References), "{kinds:?}");
    }
}
