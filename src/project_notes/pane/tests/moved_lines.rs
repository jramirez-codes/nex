//! What an agent moved is highlighted where it landed, in an open note and in one opened later,
//! whether it went through `notes::save` or was written straight to the file. What you move isn't.

use super::seen::{Screen, fresh_of, reread};
use super::*;

const PLAN: &str = "# Plan\n\n## Scheduled\n\n- [ ] first\n- [ ] second\n\n## My Ideas\n\n- [ ] glass\n- [ ] moved\n  - why\n  - how\n- [ ] last\n";
/// The item and what is under it, moved to the other section.
const SECTION: &str =
    "# Plan\n\n## Scheduled\n\n- [ ] first\n- [ ] second\n- [ ] moved\n  - why\n  - how\n\n## My Ideas\n\n- [ ] glass\n- [ ] last\n";
/// The same, moved up within its own section.
const REORDER: &str =
    "# Plan\n\n## Scheduled\n\n- [ ] first\n- [ ] second\n\n## My Ideas\n\n- [ ] moved\n  - why\n  - how\n- [ ] glass\n- [ ] last\n";
const MOVED: [&str; 3] = ["- [ ] moved", "  - why", "  - how"];

/// The note of `PLAN`, made by you, in a fresh folder.
fn plan(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    notes::create(&dir, "Plan", PLAN, &Author::You, now_ms()).unwrap();
    dir
}

fn open(ctx: &egui::Context, dir: &Path) -> NotePane {
    let mut pane = NotePane::open(ctx, Folder::local(dir.to_path_buf()), "plan.md".into());
    wait(ctx, &mut pane, |p| p.loaded);
    pane
}

/// Write `text` to the note's file, as an agent that doesn't go through nex does.
fn write(dir: &Path, text: &str) {
    std::fs::write(notes::notes_dir(dir).join("plan.md"), text).unwrap();
}

/// The lines marked in the note, by number, with what each says in `text`.
fn marked<'a>(dir: &Path, text: &'a str) -> Vec<(usize, &'a str)> {
    let lines: Vec<&str> = text.lines().collect();
    fresh_of(dir).iter().map(|f| (f.line, lines[f.line])).collect()
}

/// An agent turns `PLAN` into `text`, through nex and then straight in the file, with the note
/// open or closed meanwhile: the moved lines, now from line `at`, are highlighted until read.
fn moves(name: &str, text: &str, at: usize, opened: bool) {
    let expected: Vec<(usize, &str)> = (at..).zip(MOVED).collect();
    for direct in [false, true] {
        let dir = plan(&format!("{name}-{direct}"));
        let ctx = egui::Context::default();
        let mut screen = Screen::new(&ctx);
        let before = opened.then(|| {
            let mut pane = open(&ctx, &dir);
            assert!(!screen.look(&mut pane, 0.5), "nothing to highlight yet");
            pane
        });
        if direct {
            write(&dir, text);
        } else {
            notes::save(&dir, "plan.md", text, &agent(), now_ms()).unwrap();
        }
        let mut pane = match before {
            Some(mut pane) => {
                reread(&ctx, &mut pane);
                pane
            }
            None => open(&ctx, &dir),
        };
        assert_eq!(pane.text(), text);
        assert!(screen.look(&mut pane, 0.5), "highlighted, direct: {direct}");
        assert_eq!(marked(&dir, text), expected, "direct: {direct}");
        assert!(!screen.look(&mut pane, 12.0), "read by now, direct: {direct}");
        wait(&ctx, &mut pane, |_| fresh_of(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn an_item_an_agent_moves_to_another_section_is_highlighted_in_the_open_note() {
    moves("moved-section-open", SECTION, 6, true);
}

#[test]
fn an_item_an_agent_moved_to_another_section_is_highlighted_when_the_note_is_opened() {
    moves("moved-section-closed", SECTION, 6, false);
}

#[test]
fn an_item_an_agent_reorders_is_highlighted_in_the_open_note() {
    moves("moved-reorder-open", REORDER, 9, true);
}

#[test]
fn an_item_an_agent_reordered_is_highlighted_when_the_note_is_opened() {
    moves("moved-reorder-closed", REORDER, 9, false);
}

#[test]
fn an_agents_move_in_the_file_keeps_your_unsaved_typing() {
    let dir = plan("moved-unsaved");
    let ctx = egui::Context::default();
    let mut screen = Screen::new(&ctx);
    let mut pane = open(&ctx, &dir);
    pane.editor.set_caret(4, "- [ ] first".len());
    pane.editor.insert_text(" mine");
    pane.note_changes();
    pane.due_at = Some(Instant::now() + Duration::from_secs(60));
    write(&dir, SECTION);
    reread(&ctx, &mut pane);
    let text = SECTION.replace("- [ ] first", "- [ ] first mine");
    assert_eq!(pane.text(), text);
    assert!(screen.look(&mut pane, 0.5), "the agent's move");

    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| !p.unsaved());
    assert_eq!(marked(&dir, &text), (6..).zip(MOVED).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_you_move_is_never_highlighted() {
    let dir = plan("moved-mine");
    let ctx = egui::Context::default();
    let mut screen = Screen::new(&ctx);
    let mut pane = open(&ctx, &dir);

    // The last line, cut and pasted one line up.
    let line = PLAN.lines().position(|l| l == "- [ ] last").unwrap();
    pane.editor.set_caret(line, 0);
    for _ in 0.."- [ ] last\n".len() {
        pane.key(Key::ArrowRight, Modifiers::SHIFT);
    }
    let cut = pane.cut().unwrap();
    assert_eq!(cut, "- [ ] last\n");
    pane.editor.set_caret(line - 1, 0);
    pane.paste(&cut);
    let text = PLAN.replace("  - how\n- [ ] last\n", "- [ ] last\n  - how\n");
    assert_eq!(pane.text(), text);
    assert!(!screen.look(&mut pane, 0.5), "before the save");
    wait(&ctx, &mut pane, |p| !p.unsaved());
    reread(&ctx, &mut pane);
    assert!(!screen.look(&mut pane, 0.5), "after it");
    assert_eq!(notes::read(&dir, "plan.md").unwrap(), text);
    assert_eq!(fresh_of(&dir), []);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_nex_never_wrote_is_highlighted_from_its_first_read_on() {
    let dir = temp_dir("moved-unrecorded");
    std::fs::create_dir_all(notes::notes_dir(&dir)).unwrap();
    write(&dir, PLAN);

    let ctx = egui::Context::default();
    let mut screen = Screen::new(&ctx);
    let mut pane = open(&ctx, &dir);
    assert!(!screen.look(&mut pane, 0.5), "nothing to compare it with");

    let text = format!("{PLAN}- [ ] added\n");
    write(&dir, &text);
    reread(&ctx, &mut pane);
    assert_eq!(pane.text(), text);
    assert!(screen.look(&mut pane, 0.5), "the line added");
    let _ = std::fs::remove_dir_all(&dir);
}
