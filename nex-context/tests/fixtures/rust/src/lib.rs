mod parser;
mod util;

/// The settings.
#[derive(Debug, Clone)]
pub struct Config {
    pub name: String,
    pub depth: usize,
}

impl Config {
    /// A config with defaults.
    pub fn new(name: &str) -> Self {
        let depth = util::helper();
        Config { name: name.to_string(), depth }
    }
}

/// Says hello.
pub trait Greeter {
    fn greet(&self) -> String;
}

pub fn run(src: &str) -> usize {
    let p = parser::Parser::new(src);
    p.parse().len()
}
