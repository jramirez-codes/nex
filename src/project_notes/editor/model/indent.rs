//! The indentation a fenced code block's lines have from the fence itself (a fence in a list
//! is indented), which is no part of the code.

/// `code` without the indentation of its opening `fence` line: at most that many leading
/// spaces come off each line, as CommonMark has it, and never anything but spaces.
#[allow(dead_code)]
pub fn without_fence_indent(fence: &str, code: &[String]) -> Vec<String> {
    let indent = spaces(fence);
    code.iter().map(|line| line[spaces(line).min(indent)..].to_string()).collect()
}

#[allow(dead_code)]
fn spaces(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

#[cfg(test)]
mod tests {
    use crate::project_notes::editor::model::indent::without_fence_indent;

    fn off(fence: &str, code: &[&str]) -> Vec<String> {
        let code: Vec<String> = code.iter().map(|&l| l.into()).collect();
        without_fence_indent(fence, &code)
    }

    #[test]
    fn at_most_the_fences_spaces_come_off_each_line() {
        let code = ["  cat <<EOF", "    a", " b", "", "  EOF"];
        assert_eq!(off("  ```sh", &code), ["cat <<EOF", "  a", "b", "", "EOF"]);
        assert_eq!(off("```sh", &code), code);
    }

    #[test]
    fn nothing_but_spaces_comes_off() {
        assert_eq!(off("    ```sh", &["\tls", " \tls", "é"]), ["\tls", "\tls", "é"]);
    }
}
