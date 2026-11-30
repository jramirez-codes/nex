use crate::Greeter;
use crate::util::helper;

pub struct Parser {
    src: String,
}

/// A token.
pub enum Token {
    Word(String),
    Number(u32),
}

impl Parser {
    /// Make a parser over src.
    pub fn new(src: &str) -> Self {
        Parser { src: src.to_string() }
    }

    /// Split into tokens.
    pub fn parse(&self) -> Vec<Token> {
        let limit = helper();
        self.src.split_whitespace().take(limit).map(|word| self.next_token(word)).collect()
    }

    fn next_token(&self, word: &str) -> Token {
        match word.parse() {
            Ok(number) => Token::Number(number),
            Err(_) => Token::Word(word.to_string()),
        }
    }
}

impl Greeter for Parser {
    fn greet(&self) -> String {
        format!("hi {}", self.src)
    }
}
