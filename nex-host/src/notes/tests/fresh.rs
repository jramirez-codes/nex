//! Tests of the lines agents changed that you haven't read.

use super::super::fresh::{Unread, after_save, settled};
use super::*;

/// The fresh lines of the note `file`, as a read of it answers them.
fn fresh(dir: &Path, file: &str) -> Vec<FreshLine> {
    read_with_note(dir, file).unwrap().1.unwrap().fresh
}

/// The numbers of the fresh lines.
fn at(fresh: &[FreshLine]) -> Vec<usize> {
    fresh.iter().map(|f| f.line).collect()
}

/// The fresh lines after `saves` (who, the text) over `base`, yours.
fn after(base: &str, saves: &[(&Author, &str)]) -> Vec<usize> {
    let (mut text, mut unread) = (base, Unread::default());
    for (i, (by, new)) in saves.iter().enumerate() {
        let now = (i as u64 + 1) * 1000;
        unread = after_save(text, new, &unread, by, now, now);
        text = new;
    }
    at(&settled(text, &unread.marks))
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
    let fresh = fresh(&dir, "plan.md");
    assert_eq!(at(&fresh), [3, 6]);
    assert_eq!((fresh[0].hash, fresh[1].hash), (line_hash("2"), line_hash("three")));
    assert_ne!(fresh[0].id, fresh[1].id);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn your_save_keeps_the_marks_of_lines_you_left_alone() {
    assert_eq!(after("t", &[(&agent(), "t\none\ntwo"), (&Author::You, "t\nmine\nmine too\none\ntwo, changed")]), [3]);
}

#[test]
fn a_line_moved_in_your_save_keeps_its_mark() {
    let you = Author::You;
    // Yours went above the agent's, whichever of the two the matching takes as the moved one.
    assert_eq!(after("t\nb", &[(&agent(), "t\na\nb"), (&you, "t\nb\na")]), [2]);
    assert_eq!(after("t\nb", &[(&agent(), "t\nb\na"), (&you, "t\na\nb")]), [1]);
    assert_eq!(after("t\nb\nc", &[(&agent(), "t\na\na\nb\nc"), (&you, "t\nb\nc\na\na")]), [3, 4]);
}

#[test]
fn a_line_taken_out_by_one_save_and_back_in_a_later_one_keeps_its_mark() {
    let you = Author::You;
    let agents = (&agent(), "mine\nx\ny\nx");
    // A slip that was saved before the undo; a cut that was saved before the paste.
    assert_eq!(after("mine", &[agents, (&you, "z"), (&you, "mine\nx\ny\nx")]), [1, 2, 3]);
    assert_eq!(after("mine", &[agents, (&you, "mine\nx\nx"), (&you, "mine too\nx\nx"), (&you, "y\nmine too\nx\nx")]), [0, 2, 3]);
    // Also with an agent's save in between.
    assert_eq!(after("mine", &[agents, (&you, "mine"), (&agent(), "mine\nz"), (&you, "mine\nz\ny")]), [1, 2]);
    // More of them than there were: some are yours. And one of yours with that text was there.
    assert_eq!(after("mine", &[agents, (&you, "mine"), (&you, "mine\ny\ny")]), [] as [usize; 0]);
    assert_eq!(after("mine\ny", &[(&agent(), "y\nmine\ny"), (&you, "mine"), (&you, "y\nmine")]), [] as [usize; 0]);
}

#[test]
fn a_line_taken_out_comes_back_as_yours_once_it_was_read_changed_or_long_gone() {
    let now = 1_000_000_000;
    let was = after_save("mine", "mine\nx", &Unread::default(), &agent(), now, 5);
    let gone = after_save("mine\nx", "mine", &was, &Author::You, now, 6);
    let back = |gone: &Unread, later: u64| after_save("mine", "mine\nx", gone, &Author::You, now + later, 7).marks.len();
    assert_eq!((back(&gone, 60_000), back(&gone, 11 * 60_000)), (1, 0));
    // The clock was set back: a little, or an hour.
    let earlier = |by: u64| after_save("mine", "mine\nx", &gone, &Author::You, now - by, 7).marks.len();
    assert_eq!((earlier(1_000), earlier(60 * 60_000)), (1, 0));
    let mut told = gone.clone();
    told.forget(&[5]);
    assert_eq!(back(&told, 60_000), 0);

    // The same on disk, across a rename.
    let dir = plan("fresh-back", "# Plan\n");
    for (text, by) in [("# Plan\none\ntwo\n", agent()), ("# Plan\n", Author::You)] {
        save(&dir, "plan.md", text, &by, now_ms()).unwrap();
    }
    save(&dir, "plan.md", "# Roadmap\n", &Author::You, now_ms()).unwrap();
    save(&dir, "roadmap.md", "# Roadmap\none\ntwo\n", &Author::You, now_ms()).unwrap();
    let both = fresh(&dir, "roadmap.md");
    assert_eq!(at(&both), [1, 2]);
    save(&dir, "roadmap.md", "# Roadmap\n", &Author::You, now_ms()).unwrap();
    seen(&dir, &[both[0].id]).unwrap();
    save(&dir, "roadmap.md", "# Roadmap\none\ntwo\n", &Author::You, now_ms()).unwrap();
    assert_eq!(at(&fresh(&dir, "roadmap.md")), [2]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn of_equal_lines_only_the_agents_are_marked() {
    let you = Author::You;
    let mixed = [(&agent(), "x\nagent x follows\nx")];
    let after_mixed = |by: &Author, text: &str| after("x", &[mixed[0], (by, text)]);
    assert_eq!(after("x", &mixed), [1, 2]);
    assert_eq!(after_mixed(&you, "agent x follows\nx"), [0, 1], "yours was deleted");
    assert_eq!(after_mixed(&you, "x\nagent x follows"), [1], "the agent's was deleted");
    // Side by side it can't be told which one went: what's left isn't claimed to be the agent's.
    assert_eq!(after("x", &[(&agent(), "x\nx"), (&you, "x")]), [] as [usize; 0]);
    // Also with other changes above them.
    assert_eq!(after("t\nx", &[(&agent(), "t\nx\nx"), (&agent(), "t\nnew\nx")]), [1]);
    // Nor when you put one of yours beside the agent's.
    assert_eq!(after("t", &[(&agent(), "t\nx"), (&you, "t\nx\nx")]), [] as [usize; 0]);
    // The agent's, yours, the agent's: with the first or the last deleted, yours gets no mark.
    let three = [(&agent(), "x\na\nx\nb\nx"), (&you, "x\nx\nx")];
    assert_eq!(after("a\nx\nb", &three), [0, 2]);
    assert_eq!(after("a\nx\nb", &[three[0], three[1], (&you, "x\nx")]), [] as [usize; 0]);
}

#[test]
fn agent_saves_add_up_and_survive_a_rename() {
    let dir = plan("fresh-rename", "# Plan\n");
    save(&dir, "plan.md", "# Plan\none\n", &agent(), now_ms()).unwrap();
    let one = fresh(&dir, "plan.md")[0];
    save(&dir, "plan.md", "# Plan\none\ntwo\n", &agent(), now_ms()).unwrap();
    let both = fresh(&dir, "plan.md");
    assert_eq!(at(&both), [1, 2]);
    assert_eq!(both[0].id, one.id, "a line left alone keeps its id");
    assert_eq!(save(&dir, "plan.md", "# Roadmap\none\ntwo\n", &Author::You, now_ms()).unwrap().file, "roadmap.md");
    assert_eq!(fresh(&dir, "roadmap.md"), both);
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
    write(&dir, "plan.md", "# Plan\noutside\none\n2\n");
    assert_eq!(at(&fresh(&dir, "plan.md")), [2]);
    save(&dir, "plan.md", "# Plan\noutside\none\n2\nagent\n", &agent(), now_ms()).unwrap();
    assert_eq!(at(&fresh(&dir, "plan.md")), [2, 4]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_outside_nex_never_puts_a_mark_on_an_equal_line_of_yours() {
    let marks = after_save("t\nx\nb", "t\nx\nb\nx", &Unread::default(), &agent(), 1, 1).marks;
    assert_eq!(at(&settled("t\nx\nb\nx", &marks)), [3]);
    assert_eq!(at(&settled("new\nt\nx\nb\nx", &marks)), [4], "both are there still: the second one");
    assert!(settled("t\nx\nb", &marks).is_empty(), "one is gone, and which can't be told");
    assert!(settled("t\nb\nx", &marks).is_empty());
}

#[test]
fn seen_takes_away_the_lines_read_and_nothing_else() {
    let dir = plan("fresh-seen", "# Plan\n");
    save(&dir, "plan.md", "# Plan\none\ntwo\nthree\n", &agent(), now_ms()).unwrap();
    let then = fresh(&dir, "plan.md");
    let text = "# Plan\none\ntwo\n3\n";
    save(&dir, "plan.md", text, &agent(), now_ms()).unwrap();
    let before = find(&dir, "plan.md").unwrap().unwrap();

    seen(&dir, &[then[0].id, then[2].id]).unwrap();
    assert_eq!(at(&fresh(&dir, "plan.md")), [2, 3]);
    assert_eq!(find(&dir, "plan.md").unwrap().unwrap(), before);
    assert_eq!(read(&dir, "plan.md").unwrap(), text);

    let ids: Vec<u64> = fresh(&dir, "plan.md").iter().map(|f| f.id).collect();
    seen(&dir, &ids).unwrap();
    assert!(fresh(&dir, "plan.md").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn being_told_twice_or_late_takes_no_other_line() {
    let dir = plan("fresh-twice", "# Plan\n");
    let test = "- [ ] test";
    save(&dir, "plan.md", &format!("# Plan\n{test}\nbuild\n{test}\n"), &agent(), now_ms()).unwrap();
    let first = fresh(&dir, "plan.md")[0].id;
    for _ in 0..3 {
        seen(&dir, &[first]).unwrap();
        assert_eq!(at(&fresh(&dir, "plan.md")), [2, 3]);
    }
    // The agent takes the line out and puts it back: a new edit, which the old report isn't of.
    save(&dir, "plan.md", &format!("# Plan\nbuild\n{test}\n"), &agent(), now_ms()).unwrap();
    save(&dir, "plan.md", &format!("# Plan\n{test}\nbuild\n{test}\n"), &agent(), now_ms()).unwrap();
    seen(&dir, &[first]).unwrap();
    assert_eq!(at(&fresh(&dir, "plan.md")), [1, 2, 3]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_was_read_is_found_after_a_rename() {
    let dir = plan("fresh-renamed", "# Plan\n");
    save(&dir, "plan.md", "# Plan\none\n", &agent(), now_ms()).unwrap();
    let id = fresh(&dir, "plan.md")[0].id;
    save(&dir, "plan.md", "# Roadmap\none\n", &agent(), now_ms()).unwrap();
    seen(&dir, &[id]).unwrap();
    assert_eq!(at(&fresh(&dir, "roadmap.md")), [0], "only the new title");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_id_is_never_given_twice() {
    let dir = plan("fresh-ids", "# Plan\n");
    let mut ids = std::collections::HashSet::new();
    for i in 0..20 {
        // Also when the clock goes back.
        save(&dir, "plan.md", &format!("# Plan\n{i}\nand {i}\n"), &agent(), 5_000_000 - i % 3).unwrap();
        let new: Vec<u64> = fresh(&dir, "plan.md").iter().map(|f| f.id).collect();
        assert!(new.iter().all(|id| ids.insert(*id)));
        // Read, so nothing but the index's own count remembers them.
        seen(&dir, &new).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seeing_nothing_there_makes_nothing() {
    let dir = tmp("fresh-missing");
    seen(&dir, &[1]).unwrap();
    assert!(!notes_dir(&dir).exists());
    std::fs::create_dir_all(notes_dir(&dir)).unwrap();
    seen(&dir, &[1]).unwrap();
    assert_eq!(std::fs::read_dir(notes_dir(&dir)).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_listing_leaves_the_fresh_lines_out_and_an_index_without_them_loads() {
    let dir = plan("fresh-list", "# Plan\n");
    let index = || std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap();
    assert!(!index().contains("unread"), "an entry with none is written as before");
    assert!(load_index(&dir).notes.contains_key("plan.md"));
    save(&dir, "plan.md", "# Plan\none\n", &agent(), now_ms()).unwrap();
    assert!(index().contains("unread"));
    assert!(list(&dir).unwrap()[0].fresh.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_the_changed_lines_of_a_crlf_note_are_marked() {
    assert_eq!(after("t\r\none\r\ntwo\r\n", &[(&agent(), "t\r\none\r\n2\r\n")]), [2]);
    // Nor does changing only the line ends mark anything.
    assert!(after("one\r\ntwo\r\n", &[(&agent(), "one\ntwo")]).is_empty());
}

#[test]
fn a_rewrite_too_big_for_the_table_still_matches_the_lines_kept() {
    let kept = |i: usize| i % 1000 == 500;
    let text = |word: &str| -> String { (0..3000).map(|i| if kept(i) { format!("kept {i}\n") } else { format!("{word} {i}\n") }).collect() };
    let changed: Vec<usize> = (0..3000).filter(|&i| !kept(i)).collect();
    assert_eq!(after(&text("old"), &[(&agent(), &text("new"))]), changed);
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

/// Lines a history writes again and again.
const COMMON: [&str; 3] = ["- [ ] test", "}", "same"];

/// Which of [`COMMON`] a line is.
fn common(line: &str) -> Option<usize> {
    COMMON.iter().position(|c| *c == line)
}

/// Lines of a note: each one's text, and whether an agent wrote it and you haven't read it.
type Lines = Vec<(String, bool)>;

/// One to three changes of `lines` by `writer`: lines put in, taken out, replaced, and (not by an
/// agent, whose moved line is a new one, and it's open which one moved) moved. How many of each of
/// [`COMMON`] were put in, and whether anything moved.
///
/// Of one text, lines are only put in or only taken out: one replaced by an equal one is no
/// change anybody could see.
fn change(random: &mut Random, lines: &mut Lines, writer: Writer, written: &mut usize) -> ([usize; 3], bool) {
    let (mut put, mut out, mut moved) = ([0; 3], [false; 3], false);
    for _ in 0..=random.below(3) {
        // The heading stays, so the note keeps its name.
        let at = 1 + random.below(lines.len());
        let kind = random.below(4);
        if kind == 3 && writer != Writer::Agent {
            if at < lines.len() {
                let line = lines.remove(at);
                lines.insert(1 + random.below(lines.len()), line);
                moved = true;
            }
            continue;
        }
        if kind != 0 && at < lines.len() {
            let which = common(&lines[at].0);
            if which.is_none_or(|i| put[i] == 0) {
                lines.remove(at);
                if let Some(i) = which {
                    out[i] = true;
                }
            }
        }
        if kind != 1 {
            for i in 0..=random.below(3) {
                *written += 1;
                let line = match random.below(6) {
                    // Blank lines too, each its own run of spaces.
                    0 => " ".repeat(*written),
                    1 | 2 => COMMON[random.below(3)].to_string(),
                    _ => format!("line {written}"),
                };
                let line = if common(&line).is_some_and(|i| out[i]) { format!("line {written}") } else { line };
                if let Some(i) = common(&line) {
                    put[i] += 1;
                }
                lines.insert(at + i, (line, writer == Writer::Agent));
            }
        }
    }
    (put, moved)
}

/// Play the history `seed` of a note: in memory, or with `dir` on disk. After each step, of the
/// lines with a text of their own just those an agent wrote that you haven't read are fresh. Of
/// those with a text in [`COMMON`] never more are, and no fewer wherever it is certain which
/// ones are the agent's.
fn history(seed: u64, dir: Option<&Path>) {
    let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut lines: Lines = vec![("# Prop".to_string(), false)];
    let mut written = 0;
    let (mut text, mut kept) = (String::from("# Prop\n"), Unread::default());
    // Every id reported so far: told again now and then.
    let mut told: Vec<u64> = Vec::new();
    // For each text of COMMON, how many lines had it at the last save, and how many of them that
    // left marked, less those read since.
    let mut saved = [(0usize, 0usize); COMMON.len()];
    if let Some(dir) = dir {
        create(dir, "Prop", "", &Author::You, now_ms()).unwrap();
        save(dir, "prop.md", &text, &Author::You, now_ms()).unwrap();
    }
    let mut got: Vec<FreshLine> = Vec::new();
    // The lines before the last save, when that was yours: for an undo of it.
    let mut undo: Option<Lines> = None;
    let count = |lines: &Lines| -> [(usize, usize); 3] {
        COMMON.map(|c| {
            let of = lines.iter().filter(|(line, _)| line == c);
            (of.clone().count(), of.filter(|(_, unread)| *unread).count())
        })
    };
    for step in 0..12 {
        let before = count(&lines);
        // Who saved, what was put in and whether something moved.
        let mut by_save = None;
        // Marks that went with lines you took out: a line of yours equal to one gets it.
        let lost = match dir {
            Some(dir) => load_index(dir).notes.get("prop.md").map(|e| e.unread.clone()).unwrap_or_default().lost_hashes(),
            None => kept.lost_hashes(),
        };
        if random.below(4) == 0 {
            for f in &got {
                if random.below(2) == 0 {
                    told.push(f.id);
                    if let Some(i) = common(&lines[f.line].0) {
                        saved[i].1 -= 1;
                    }
                    lines[f.line].1 = false;
                    let text = &lines[f.line].0;
                    for line in undo.iter_mut().flatten().filter(|(line, _)| line == text && common(line).is_none()) {
                        line.1 = false;
                    }
                }
            }
            match dir {
                Some(dir) => seen(dir, &told).unwrap(),
                None => kept.forget(&told),
            }
        } else {
            let writer = [Writer::Agent, Writer::You, Writer::Outside][random.below(3)];
            let was = lines.clone();
            let undone = undo.take().filter(|_| writer == Writer::You && random.below(2) == 0);
            let is_undo = undone.is_some();
            let (put, moved) = match undone {
                Some(before) => {
                    lines = before;
                    ([0; 3], true)
                }
                None => change(&mut random, &mut lines, writer, &mut written),
            };
            if writer == Writer::You && !is_undo {
                undo = Some(was);
            }
            let new: String = lines.iter().map(|(line, _)| format!("{line}\n")).collect();
            let by = if writer == Writer::Agent { agent() } else { Author::You };
            match dir {
                Some(dir) if writer == Writer::Outside => write(dir, "prop.md", &new),
                Some(dir) => drop(save(dir, "prop.md", &new, &by, now_ms()).unwrap()),
                None if writer == Writer::Outside => {}
                None => kept = after_save(&text, &new, &kept, &by, (step + 1) * 1000, (step + 1) * 1000),
            }
            if writer != Writer::Outside {
                by_save = Some((writer, put, moved, is_undo));
            }
            text = new;
        }
        got = match dir {
            Some(dir) => {
                assert_eq!(read(dir, "prop.md").unwrap(), text, "history {seed}, step {step}");
                fresh(dir, "prop.md")
            }
            None => settled(&text, &kept.marks),
        };
        let context = || format!("history {seed}, step {step}: {text:?}");
        let own = |line: usize| common(&lines[line].0).is_none();
        let expected: Vec<usize> = (0..lines.len()).filter(|&i| own(i) && lines[i].1 && !lines[i].0.trim().is_empty()).collect();
        let own_got: Vec<usize> = at(&got).into_iter().filter(|&i| own(i)).collect();
        assert_eq!(own_got, expected, "{}", context());
        let now = count(&lines);
        for i in 0..COMMON.len() {
            let marked = got.iter().filter(|f| lines[f.line].0 == COMMON[i]).count();
            let ((had, had_unread), (n, unread)) = (before[i], now[i]);
            let (least, most) = match by_save {
                // Whatever it was, all of them are the agent's.
                Some((Writer::Agent, ..)) if had_unread == had => (n, n),
                Some((_, _, false, _)) if n == had => (had_unread, had_unread),
                Some((Writer::Agent, put, ..)) => (put[i], unread),
                Some((_, put, _, false)) if had_unread == had && put[i] == 0 => (n, n),
                // Yours moved to where the agent's was taken out looks like yours taken out.
                Some((_, _, true, _)) => (0, had_unread + lost.iter().filter(|hash| **hash == line_hash(COMMON[i])).count()),
                Some(_) => (0, unread + lost.iter().filter(|hash| **hash == line_hash(COMMON[i])).count()),
                // An edit outside nex hides the marks while there are more or fewer lines than
                // the save left, and what was read is gone.
                None if n == saved[i].0 => (saved[i].1, saved[i].1),
                None => (0, 0),
            };
            assert!((least..=most).contains(&marked), "{marked} of {least} to {most} {:?}: {}", COMMON[i], context());
            if by_save.is_some() {
                saved[i] = (n, marked);
            }
        }
        assert!(got.iter().all(|f| !told.contains(&f.id) && line_hash(&lines[f.line].0) == f.hash), "{}", context());
        // From here the fresh lines are the truth for equal ones: which of them is which can't
        // be seen, and one that was dropped stays so.
        for (i, (line, unread)) in lines.iter_mut().enumerate() {
            if common(line).is_some() {
                *unread = got.iter().any(|f| f.line == i);
            }
        }
    }
}

#[test]
fn random_histories_keep_just_the_unread_lines_of_agents() {
    for seed in 0..2000 {
        history(seed, None);
    }
    for seed in 2000..2020 {
        let dir = tmp(&format!("fresh-history-{seed}"));
        history(seed, Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
