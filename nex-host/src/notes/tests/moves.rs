//! What an agent moved in a note is marked where it landed, and what it went past isn't: by
//! `nex-host note edit`, and by a write to the file itself.

use super::super::fresh::{Unread, after_save, settled};
use super::*;

const NOTE: &str = "\
# Backlog

## Scheduled

- [ ] first
- [ ] second
  - its detail

## My Ideas

- [ ] glass
- [ ] moved
  - why
  - how
- [ ] last
";

/// The texts of the lines marked after an agent made `new` of `old`, by a save and by a write to
/// the file, which have to agree.
fn marked(name: &str, old: &str, new: &str) -> Vec<String> {
    let by = |way: &str, write: &dyn Fn(&Path)| {
        let dir = tmp(&format!("moves-{name}-{way}"));
        create(&dir, "Backlog", old, &Author::You, now_ms()).unwrap();
        write(&dir);
        let (text, note) = read_with_note(&dir, "backlog.md").unwrap();
        assert_eq!(text, new);
        let lines: Vec<&str> = text.lines().collect();
        let marked: Vec<String> = note.unwrap().fresh.iter().map(|f| lines[f.line].to_string()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        marked
    };
    let saved = by("save", &|dir| drop(save(dir, "backlog.md", new, &agent(), now_ms()).unwrap()));
    let written = by("write", &|dir| std::fs::write(notes_dir(dir).join("backlog.md"), new).unwrap());
    assert_eq!(saved, written, "{name}");
    saved
}

/// `NOTE` with `part` taken out and put in before `before`.
fn with(part: &str, before: &str) -> String {
    assert!(NOTE.contains(part));
    let without = NOTE.replacen(part, "", 1);
    let at = without.find(before).unwrap();
    format!("{}{part}{}", &without[..at], &without[at..])
}

const MOVED: &str = "- [ ] moved\n  - why\n  - how\n";

#[test]
fn an_item_moved_to_another_section_is_marked_and_not_the_heading() {
    let moved = ["- [ ] moved", "  - why", "  - how"];
    assert_eq!(marked("up", NOTE, &with(MOVED, "- [ ] first\n")), moved);
    assert_eq!(marked("up-end", NOTE, &with(MOVED, "\n## My Ideas")), moved);
    // Three items go past nothing but the heading.
    let ideas = "- [ ] glass\n- [ ] moved\n  - why\n  - how\n- [ ] last\n";
    assert_eq!(marked("all", NOTE, &with(ideas, "\n## My Ideas")), ["- [ ] glass", "- [ ] moved", "  - why", "  - how", "- [ ] last"]);
    assert_eq!(marked("down", NOTE, &with("- [ ] second\n  - its detail\n", "- [ ] last")), ["- [ ] second", "  - its detail"]);
}

#[test]
fn an_item_moved_within_its_section_is_marked_and_not_those_it_went_past() {
    // Larger than what it goes past.
    assert_eq!(marked("reorder", NOTE, &with(MOVED, "- [ ] glass")), ["- [ ] moved", "  - why", "  - how"]);
    // Smaller.
    assert_eq!(marked("last", NOTE, &with("- [ ] last\n", "- [ ] moved")), ["- [ ] last"]);
    assert_eq!(marked("far", NOTE, &with("- [ ] last\n", "- [ ] glass")), ["- [ ] last"]);
    assert_eq!(marked("nested", NOTE, &with("  - how\n", "  - why")), ["  - how"]);
}

#[test]
fn an_item_ticked_or_reworded_as_it_moved_is_marked() {
    let new = with(MOVED, "- [ ] first").replace("- [ ] moved", "- [x] moved");
    assert_eq!(marked("ticked", NOTE, &new), ["- [x] moved", "  - why", "  - how"]);
    let new = with(MOVED, "- [ ] first").replace("- [ ] moved", "- [x] moved (done)");
    assert_eq!(marked("reworded", NOTE, &new), ["- [x] moved (done)", "  - why", "  - how"]);
    // One ticked where it was isn't taken for the one that moved.
    let new = with("- [ ] last\n", "- [ ] moved").replace("- [ ] moved", "- [x] moved");
    assert_eq!(marked("other-ticked", NOTE, &new), ["- [ ] last", "- [x] moved"]);
}

#[test]
fn a_code_block_a_paragraph_and_a_whole_section_move_as_one() {
    let old = "# Backlog\n\nOne.\n\n```sh\n# no heading\n\n- no item\n```\n\nTwo\nlines.\n\n## A\n\n- a\n- b\n\n## B\n\n- c\n";
    let code = "```sh\n# no heading\n\n- no item\n```\n\n";
    let moved = old.replacen(code, "", 1).replacen("One.", &format!("{code}One."), 1);
    assert_eq!(marked("code", old, &moved), ["```sh", "# no heading", "- no item", "```"]);
    let two = old.replacen("Two\nlines.\n\n", "", 1).replacen("One.", "Two\nlines.\n\nOne.", 1);
    assert_eq!(marked("paragraph", old, &two), ["Two", "lines."]);
    let section = old.replacen("\n## B\n\n- c\n", "", 1).replacen("## A", "## B\n\n- c\n\n## A", 1);
    assert_eq!(marked("section", old, &section), ["## B", "- c"]);
}

#[test]
fn an_item_moved_past_something_edited_is_marked_and_not_the_rest_of_that() {
    let old = "# Backlog\n\n- [ ] p\n  - k1\n  - k2\n- [ ] x\n";
    let past = "# Backlog\n\n- [ ] x\n- [x] p (done)\n  - k1\n  - k2\n";
    assert_eq!(marked("past-reworded", old, past), ["- [ ] x", "- [x] p (done)"]);
    // The edited one is what moved.
    let old = "# Backlog\n\n- [ ] x\n- [ ] p\n  - k1\n  - k2\n";
    let up = "# Backlog\n\n- [x] p (done)\n  - k1\n  - k2\n- [ ] x\n";
    assert_eq!(marked("reworded-up", old, up), ["- [x] p (done)", "  - k1", "  - k2"]);
    let up = "# Backlog\n\n- [ ] p\n  - k1\n  - k2\n  - k3\n- [ ] x\n";
    assert_eq!(marked("extended-up", old, up), ["- [ ] p", "  - k1", "  - k2", "  - k3"]);

    let (table, edited) = ("| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n", "| a | b |\n|---|---|\n| 1 | 9 |\n| 3 | 4 |\n");
    let (above, below) = (|t: &str| format!("# Backlog\n\n- [ ] x\n\n{t}\n- [ ] y\n"), |t: &str| format!("# Backlog\n\n{t}\n- [ ] x\n- [ ] y\n"));
    assert_eq!(marked("table-up", &below(table), &above(edited)), ["- [ ] x", "| 1 | 9 |"]);
    assert_eq!(marked("table-down", &above(table), &below(edited)), ["| 1 | 9 |", "- [ ] x"]);
    let code = |line: &str| format!("```sh\none\n{line}\nthree\n```\n");
    assert_eq!(marked("code-up", &below(&code("two")), &above(&code("2"))), ["- [ ] x", "2"]);
}

#[test]
fn lines_you_move_are_never_marked() {
    let dir = tmp("moves-yours");
    create(&dir, "Backlog", NOTE, &Author::You, now_ms()).unwrap();
    save(&dir, "backlog.md", &with(MOVED, "- [ ] first"), &Author::You, now_ms()).unwrap();
    assert!(read_with_note(&dir, "backlog.md").unwrap().1.unwrap().fresh.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An item, with the details under it, or a heading.
type Part = Vec<String>;

#[test]
fn random_moves_mark_just_the_item_that_moved() {
    for seed in 1..400u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut parts: Vec<Part> = vec![vec!["## Section 0".into()]];
        for i in 1..4 + below(12) {
            parts.push(match below(4) {
                0 => vec![format!("## Section {i}")],
                _ => {
                    let details = below(5);
                    // Some details are the same in every item.
                    let detail = |k| if k == 1 { "  - tests".to_string() } else { format!("  - detail {i}.{k}") };
                    [format!("- [ ] item {i}")].into_iter().chain((0..details).map(detail)).collect()
                }
            });
        }
        let is_heading = |part: &Part| part[0].starts_with('#');
        let items: Vec<usize> = (1..parts.len()).filter(|&i| !is_heading(&parts[i])).collect();
        if items.is_empty() {
            continue;
        }
        let from = items[below(items.len())];
        let to = 1 + below(parts.len() - 1);
        // Down past one item is the same as that one up.
        if to == from || (to == from + 1 && !is_heading(&parts[to])) {
            continue;
        }
        // A blank line before each heading, as notes have them.
        let text = |parts: &[Part]| -> String {
            parts.iter().flat_map(|p| is_heading(p).then(String::new).into_iter().chain(p.iter().cloned())).map(|line| line + "\n").collect()
        };
        let old = format!("# Backlog\n{}", text(&parts));
        let part = parts.remove(from);
        parts.insert(to, part.clone());
        let new = format!("# Backlog\n{}", text(&parts));
        let marks = after_save(&old, &new, &Unread::default(), &agent(), 1, 1).marks;
        let lines: Vec<&str> = new.lines().collect();
        let marked: Vec<&str> = settled(&new, &marks).iter().map(|f| lines[f.line]).collect();
        assert_eq!(marked, part, "seed {seed}: {from} to {to}\n{old}\nbecame\n{new}");
    }
}
