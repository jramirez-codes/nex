//! Tests of the lines agents changed that you haven't read.

use super::super::fresh::{after_save, settled, without};
use super::*;

/// The fresh lines of the note `file`, as a read of it answers them.
fn fresh(dir: &Path, file: &str) -> Vec<FreshLine> {
    find(dir, file).unwrap().unwrap().fresh
}

/// The marks of the lines `at` of `text`.
fn marks(text: &str, at: &[usize]) -> Vec<FreshLine> {
    let lines: Vec<&str> = text.lines().collect();
    at.iter().map(|&line| FreshLine { line, hash: line_hash(lines[line]) }).collect()
}

/// A folder with your note `plan.md` holding `text`.
fn plan(name: &str, text: &str) -> std::path::PathBuf {
    let dir = tmp(name);
    create(&dir, "Plan", "", &Author::You, now_ms()).unwrap();
    save(&dir, "plan.md", text, &Author::You, now_ms()).unwrap();
    dir
}

fn write(dir: &Path, file: &str, text: &str) {
    std::fs::write(notes_dir(dir).join(file), text).unwrap();
}

#[test]
fn an_agents_save_marks_what_it_added_and_changed() {
    let dir = plan("fresh-agent", "# Plan\n\none\ntwo\n");
    let text = "# Plan\n\none\n2\n\n  \nthree\n";
    let saved = save(&dir, "plan.md", text, &agent(), now_ms()).unwrap();
    assert!(saved.fresh.is_empty(), "a save leaves it empty");
    assert_eq!(fresh(&dir, "plan.md"), marks(text, &[3, 6]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn your_save_keeps_the_marks_of_lines_you_left_alone() {
    let dir = plan("fresh-you", "# Plan\n");
    save(&dir, "plan.md", "# Plan\none\ntwo\n", &agent(), now_ms()).unwrap();
    let text = "# Plan\nmine\nalso mine\none\ntwo, changed\n";
    save(&dir, "plan.md", text, &Author::You, now_ms()).unwrap();
    assert_eq!(fresh(&dir, "plan.md"), marks(text, &[3]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_saves_add_up_and_survive_a_rename() {
    let dir = plan("fresh-rename", "# Plan\n");
    save(&dir, "plan.md", "# Plan\none\n", &agent(), now_ms()).unwrap();
    save(&dir, "plan.md", "# Plan\none\ntwo\n", &agent(), now_ms()).unwrap();
    assert_eq!(fresh(&dir, "plan.md"), marks("# Plan\none\ntwo\n", &[1, 2]));
    let text = "# Roadmap\none\ntwo\n";
    assert_eq!(save(&dir, "plan.md", text, &Author::You, now_ms()).unwrap().file, "roadmap.md");
    assert_eq!(fresh(&dir, "roadmap.md"), marks(text, &[1, 2]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_an_agent_made_has_nothing_fresh() {
    let dir = tmp("fresh-made");
    create(&dir, "Plan", "- one\n- two\n", &agent(), now_ms()).unwrap();
    assert!(fresh(&dir, "plan.md").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_outside_nex_moves_and_drops_marks_and_makes_none() {
    let dir = plan("fresh-outside", "# Plan\n");
    save(&dir, "plan.md", "# Plan\none\ntwo\n", &agent(), now_ms()).unwrap();
    let outside = "# Plan\noutside\none\n2\n";
    write(&dir, "plan.md", outside);
    assert_eq!(fresh(&dir, "plan.md"), marks(outside, &[2]));
    let text = "# Plan\noutside\none\n2\nagent\n";
    save(&dir, "plan.md", text, &agent(), now_ms()).unwrap();
    assert_eq!(fresh(&dir, "plan.md"), marks(text, &[2, 4]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mark_moves_to_the_nearest_line_with_its_text() {
    let text = "same\na\nb\nc\nsame\n";
    let hash = line_hash("same");
    let at = |line| FreshLine { line, hash };
    assert_eq!(settled(text, &[at(3)]), [at(4)]);
    assert_eq!(settled(text, &[at(2)]), [at(0)], "of two as near, the earlier");
    assert_eq!(settled(text, &[at(1), at(4)]), [at(0), at(4)], "one that stayed keeps its line");
    assert_eq!(settled(text, &[at(1), at(2), at(3)]), [at(0), at(4)], "no line twice");
}

#[test]
fn seen_takes_away_the_lines_read_and_nothing_else() {
    let dir = plan("fresh-seen", "# Plan\n");
    save(&dir, "plan.md", "# Plan\none\ntwo\nthree\n", &agent(), now_ms()).unwrap();
    let read_then = fresh(&dir, "plan.md");
    let text = "# Plan\none\ntwo\n3\n";
    save(&dir, "plan.md", text, &agent(), now_ms()).unwrap();
    let before = find(&dir, "plan.md").unwrap().unwrap();

    seen(&dir, "plan.md", &[read_then[0], read_then[2]]).unwrap();
    let after = find(&dir, "plan.md").unwrap().unwrap();
    assert_eq!(after.fresh, marks(text, &[2, 3]));
    assert_eq!((after.edited_by, after.edited_at), (before.edited_by, before.edited_at));
    assert_eq!(read(&dir, "plan.md").unwrap(), text);

    seen(&dir, "plan.md", &after.fresh).unwrap();
    assert!(fresh(&dir, "plan.md").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seeing_a_missing_note_makes_nothing() {
    let dir = tmp("fresh-missing");
    seen(&dir, "plan.md", &[]).unwrap();
    assert!(!notes_dir(&dir).exists());
    std::fs::create_dir_all(notes_dir(&dir)).unwrap();
    seen(&dir, "plan.md", &[]).unwrap();
    write(&dir, "plan.md", "# Plan\n");
    seen(&dir, "plan.md", &[]).unwrap();
    assert_eq!(std::fs::read_dir(notes_dir(&dir)).unwrap().count(), 1);
    assert!(seen(&dir, "../plan.md", &[]).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_listing_leaves_the_fresh_lines_out_and_an_index_without_them_loads() {
    let dir = plan("fresh-list", "# Plan\n");
    let index = || std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap();
    assert!(!index().contains("fresh"), "an entry with none is written as before");
    assert!(load_index(&dir).notes.contains_key("plan.md"));
    save(&dir, "plan.md", "# Plan\none\n", &agent(), now_ms()).unwrap();
    assert!(index().contains("fresh"));
    assert!(list(&dir).unwrap()[0].fresh.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_changed_lines_of_a_crlf_note_are_marked() {
    let dir = plan("fresh-crlf", "# Plan\r\none\r\ntwo\r\n");
    let text = "# Plan\r\none\r\n2\r\n";
    save(&dir, "plan.md", text, &agent(), now_ms()).unwrap();
    assert_eq!(fresh(&dir, "plan.md"), marks(text, &[2]));
    // Nor does changing only the line ends mark anything.
    assert!(after_save("one\r\ntwo\r\n", "one\ntwo", &[], &agent()).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rewrite_too_big_for_the_table_still_matches_the_lines_kept() {
    let kept = |i: usize| i % 1000 == 500;
    let old: String = (0..3000).map(|i| if kept(i) { format!("kept {i}\n") } else { format!("old {i}\n") }).collect();
    let new: String = (0..3000).map(|i| if kept(i) { format!("kept {i}\n") } else { format!("new {i}\n") }).collect();
    let changed: Vec<usize> = (0..3000).filter(|&i| !kept(i)).collect();
    assert_eq!(after_save(&old, &new, &[], &agent()), marks(&new, &changed));
}

/// Who writes a step of a history.
#[derive(Clone, Copy, PartialEq)]
enum Writer {
    Agent,
    You,
    Outside,
}

/// A small xorshift, so every history can be had again.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Play the history `seed` of a note: in memory, or with `dir` on disk. After each step the
/// fresh lines are just those an agent wrote that are still there, not blank and not read.
fn history(seed: u64, dir: Option<&Path>) {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    // Each line's text, and whether an agent wrote it and you haven't read it.
    let mut lines = vec![("# Prop".to_string(), false)];
    let mut written = 0;
    let (mut text, mut kept) = (String::from("# Prop\n"), Vec::new());
    if let Some(dir) = dir {
        create(dir, "Prop", "", &Author::You, now_ms()).unwrap();
        save(dir, "prop.md", &text, &Author::You, now_ms()).unwrap();
    }
    let expected = |lines: &[(String, bool)]| -> Vec<FreshLine> {
        let unread = lines.iter().enumerate().filter(|(_, (text, unread))| *unread && !text.trim().is_empty());
        unread.map(|(line, (text, _))| FreshLine { line, hash: line_hash(text) }).collect()
    };
    for step in 0..12 {
        if random.below(4) == 0 {
            let read: Vec<FreshLine> = expected(&lines).into_iter().filter(|_| random.below(2) == 0).collect();
            for line in &read {
                lines[line.line].1 = false;
            }
            match dir {
                Some(dir) => seen(dir, "prop.md", &read).unwrap(),
                None => kept = without(settled(&text, &kept), &read),
            }
        } else {
            let writer = [Writer::Agent, Writer::You, Writer::Outside][random.below(3)];
            for _ in 0..=random.below(3) {
                // The heading stays, so the note keeps its name.
                let at = 1 + random.below(lines.len());
                let change = random.below(3);
                if change != 0 && at < lines.len() {
                    lines.remove(at);
                }
                if change != 1 {
                    for i in 0..=random.below(3) {
                        written += 1;
                        // Blank lines too, each its own run of spaces.
                        let line = if random.below(6) == 0 { " ".repeat(written) } else { format!("line {written}") };
                        lines.insert(at + i, (line, writer == Writer::Agent));
                    }
                }
            }
            let new: String = lines.iter().map(|(line, _)| format!("{line}\n")).collect();
            let by = if writer == Writer::Agent { agent() } else { Author::You };
            match dir {
                Some(dir) if writer == Writer::Outside => write(dir, "prop.md", &new),
                Some(dir) => drop(save(dir, "prop.md", &new, &by, now_ms()).unwrap()),
                None if writer == Writer::Outside => {}
                None => kept = after_save(&text, &new, &kept, &by),
            }
            text = new;
        }
        let got = match dir {
            Some(dir) => {
                assert_eq!(read(dir, "prop.md").unwrap(), text, "history {seed}, step {step}");
                fresh(dir, "prop.md")
            }
            None => settled(&text, &kept),
        };
        assert_eq!(got, expected(&lines), "history {seed}, step {step}: {text:?}");
    }
}

#[test]
fn random_histories_keep_just_the_unread_lines_of_agents() {
    for seed in 0..280 {
        history(seed, None);
    }
    for seed in 280..300 {
        let dir = tmp(&format!("fresh-history-{seed}"));
        history(seed, Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
