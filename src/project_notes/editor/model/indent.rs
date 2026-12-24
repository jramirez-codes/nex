//! The indentation a fenced code block's lines have from the fence itself (a fence in a list
//! is indented), which is no part of the code.

/// `code` without the indentation of its opening `fence` line, counted in columns as
/// CommonMark does (a tab goes to the next multiple of 4): at most that much leading space
/// and tab comes off each line. What a tab reaches beyond it stays, as spaces.
pub fn without_fence_indent(fence: &str, code: &[String]) -> Vec<String> {
    let (indent, _) = blank_start(fence, usize::MAX);
    code.iter()
        .map(|line| {
            let (column, bytes) = blank_start(line, indent);
            " ".repeat(column.saturating_sub(indent)) + &line[bytes..]
        })
        .collect()
}

/// Go past the spaces and tabs `line` starts with, until column `upto`: the column reached
/// and the bytes gone past.
fn blank_start(line: &str, upto: usize) -> (usize, usize) {
    let (mut column, mut bytes) = (0, 0);
    for c in line.chars() {
        match c {
            ' ' if column < upto => column += 1,
            '\t' if column < upto => column += 4 - column % 4,
            _ => break,
        }
        bytes += 1;
    }
    (column, bytes)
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
    fn a_tab_goes_to_the_next_fourth_column() {
        let code = ["\tcat <<EOF", "\t\ta", "    b", "  \tc\td", "  e", "f", "\tEOF"];
        let cut = ["cat <<EOF", "\ta", "b", "c\td", "e", "f", "EOF"];
        assert_eq!(off("\t```sh", &code), cut);
        assert_eq!(off("    ```sh", &code), cut);
    }

    #[test]
    fn what_a_tab_reaches_past_the_fence_stays_as_spaces() {
        let code = ["\tls", " \t\tls", "é"];
        assert_eq!(off("  ```sh", &code), ["  ls", "  \tls", "é"]);
    }
}
