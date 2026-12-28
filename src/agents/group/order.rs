//! The order of the cards inside a section: by the agent's type, then by the name its card
//! shows, as a person would sort them ([`card_key`]).

use super::*;

/// What a card is sorted by: its agent's type (`claude`, `codex`, `pi`), then `name`, the name
/// the card shows, then its key, so that no two cards are ever equal and none swap places.
pub(super) fn card_key(a: &Agent, name: &str) -> (&'static str, Vec<Piece>, AgentKey) {
    (a.kind.process(), name_key(name), a.pane)
}

/// A piece of a name, as it's compared: a number comes before any other character.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Piece {
    /// A run of digits by its value, however long: how many digits it has without its leading
    /// zeros, then those digits.
    Number(usize, String),
    Char(char),
}

/// `name` as it's compared: in lower case, from its first letter or digit on (`($) Foo` is
/// `foo`), each run of digits a number (2 before 10). A name of only symbols is empty, which
/// comes first. Letters outside ASCII go by their code point, after `z`.
pub(super) fn name_key(name: &str) -> Vec<Piece> {
    let mut chars = name.chars().skip_while(|c| !c.is_alphanumeric()).flat_map(char::to_lowercase).peekable();
    let mut pieces = Vec::new();
    while let Some(c) = chars.next() {
        if !c.is_ascii_digit() {
            pieces.push(Piece::Char(c));
            continue;
        }
        let mut digits = String::from(c);
        while let Some(d) = chars.next_if(char::is_ascii_digit) {
            digits.push(d);
        }
        let value = digits.trim_start_matches('0');
        pieces.push(Piece::Number(value.len(), value.to_string()));
    }
    pieces
}
