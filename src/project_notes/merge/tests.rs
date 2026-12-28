use super::merge_texts;

#[test]
fn both_edits_go_into_one_line() {
    assert_eq!(merge_texts("- [ ] buy milk\n", "- [x] buy milk\n", "- [ ] get oat milk\n"), "- [x] get oat milk\n");
}

#[test]
fn the_same_words_changed_by_both_keep_both_lines() {
    assert_eq!(merge_texts("a\nx\nb", "a\ny\nb", "a\nz\nb"), "a\ny\nz\nb");
}

#[test]
fn changes_of_different_lines_are_each_in_place() {
    assert_eq!(merge_texts("a\nb\nc\n", "A\nb\nc\nmine\n", "top\na\nb\nC\n"), "top\nA\nb\nC\nmine\n");
}

#[test]
fn an_edited_line_stays_when_the_other_side_takes_it_out() {
    assert_eq!(merge_texts("a\nbuy milk\nc", "a\nbuy oat milk\nc", "a\nc"), "a\nbuy oat milk\nc");
    assert_eq!(merge_texts("a\nbuy milk\nc", "a\nc", "a\nbuy oat milk\nc"), "a\nbuy oat milk\nc");
}
