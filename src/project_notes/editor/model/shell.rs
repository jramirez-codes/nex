//! What a code block's Run button runs.

/// The commands to run for a code block in language `lang` (the first word after its opening
/// fence) whose lines are `code`, joined with `\n`; `None` for a block that gets no Run button.
pub fn runnable(lang: &str, code: &[String]) -> Option<String> {
    (lang == "sh" && !code.is_empty()).then(|| code.join("\n"))
}
