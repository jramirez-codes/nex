//! Every tool, by name. A new tool is a new file in `tools/` plus one line here.

use crate::tools::{
    Tool, find_usages, get_call_chain, get_callers, get_editing_context, get_file_summary, get_repo_outline, get_symbol_source, search_symbols,
};

pub struct Registry {
    tools: Vec<Box<dyn Tool>>,
}

impl Registry {
    /// Every tool, implemented or not.
    pub fn all() -> Self {
        Registry {
            tools: vec![
                Box::new(get_repo_outline::GetRepoOutline),
                Box::new(get_file_summary::GetFileSummary),
                Box::new(get_symbol_source::GetSymbolSource),
                Box::new(search_symbols::SearchSymbols),
                Box::new(find_usages::FindUsages),
                Box::new(get_callers::GetCallers),
                Box::new(get_call_chain::GetCallChain),
                Box::new(get_editing_context::GetEditingContext),
            ],
        }
    }

    /// Only the given tools (for tests).
    pub fn from_vec(tools: Vec<Box<dyn Tool>>) -> Self {
        Registry { tools }
    }

    /// The tool called `name`, available or not.
    pub fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.tools.iter().map(|t| t.as_ref()).find(|t| t.name() == name)
    }

    /// The tools `tools/list` shows: the available ones, in registry order.
    pub fn listed(&self) -> impl Iterator<Item = &dyn Tool> {
        self.tools.iter().map(|t| t.as_ref()).filter(|t| t.available())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_found() {
        let r = Registry::all();
        let mut seen = HashSet::new();
        for t in &r.tools {
            assert!(seen.insert(t.name()), "duplicate {}", t.name());
            assert_eq!(r.get(t.name()).map(|t| t.name()), Some(t.name()));
            assert_eq!(t.schema()["type"], "object", "{}", t.name());
        }
        assert!(r.get("nope").is_none());
    }
}
