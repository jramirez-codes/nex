//! The lines an agent changed, from its save to being read: through the index, the pane and the
//! editor.

use super::*;
use nex_host::notes::{FreshLine, line_hash};

use crate::project_notes::pane::NotePaint;
use crate::ui::theme::Theme;

/// What is held for undo and the like.
const SHORTCUT: Modifiers = match crate::platform::SHORTCUTS {
    crate::platform::ShortcutStyle::Ctrl => Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
    crate::platform::ShortcutStyle::Cmd => Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE },
};

/// Draws a pane, at times of its own.
pub(super) struct Screen {
    ctx: egui::Context,
    theme: Theme,
    time: f64,
}

impl Screen {
    pub(super) fn new(ctx: &egui::Context) -> Screen {
        let config = crate::config::Config::default();
        crate::render::fonts::install(ctx, &config);
        Screen { ctx: ctx.clone(), theme: Theme::from_config(&config), time: 0.0 }
    }

    /// One frame of `pane`, focused, a tenth of a second after the last: whether it highlights
    /// anything.
    fn frame(&mut self, pane: &mut NotePane) -> bool {
        self.time += 0.1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            time: Some(self.time),
            events: vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0 + (self.time as f32) % 2.0))],
            ..Default::default()
        };
        let theme = &self.theme;
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let args = NotePaint { pane: 1, focused: true, theme, back: false, zoom: 1.0, round: None, ctrl: false };
                pane.paint(ui, ui.painter(), ui.max_rect(), args);
            });
        });
        let tint = self.theme.green.gamma_multiply(0.12);
        out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == tint))
    }

    /// Look at `pane` for `seconds`: whether it still highlights anything.
    pub(super) fn look(&mut self, pane: &mut NotePane, seconds: f64) -> bool {
        let until = self.time + seconds;
        let mut lit = false;
        while self.time < until {
            lit = self.frame(pane);
        }
        lit
    }
}

pub(super) fn fresh_of(dir: &Path) -> Vec<FreshLine> {
    notes::read_with_note(dir, "plan.md").unwrap().1.expect("the note").fresh
}

/// A host's note with `text` and these fresh lines.
fn hosts_note(fresh: Vec<FreshLine>) -> Note {
    Note {
        file: "plan.md".into(),
        title: "Plan".into(),
        started_by: Some(Author::You),
        started_at: 1,
        edited_by: Some(agent()),
        edited_at: 2,
        checked: 0,
        boxes: 0,
        fresh,
    }
}

/// A pane on a host's note `# Plan`, `theirs`, whose second line, with id 7, was just read.
fn read_on_a_host() -> (egui::Context, Screen, NotePane, FreshLine) {
    let ctx = egui::Context::default();
    let mut screen = Screen::new(&ctx);
    let mut pane = NotePane::blank(&ctx, remote_folder(), "plan.md".into());
    let line = FreshLine { line: 1, hash: line_hash("theirs"), id: 7 };
    pane.loaded_from(Ok(("# Plan\ntheirs\n".into(), Some(hosts_note(vec![line])))));
    assert!(screen.look(&mut pane, 0.5));
    assert!(!screen.look(&mut pane, 6.0));
    assert_eq!(pane.seen.waiting, [7]);
    (ctx, screen, pane, line)
}

/// Have the job that tells the host end with `result`.
fn told(ctx: &egui::Context, pane: &mut NotePane, result: impl FnOnce() -> io::Result<()> + Send + 'static) {
    pane.seen.telling = std::mem::take(&mut pane.seen.waiting);
    pane.seen.job.start("test-seen", ctx.clone(), result);
    wait(ctx, pane, |p| !p.seen.job.running());
}

/// Have the pane look at its file again now.
pub(super) fn reread(ctx: &egui::Context, pane: &mut NotePane) {
    pane.read_at = Instant::now().checked_sub(Duration::from_secs(10)).expect("a time before now");
    pane.refresh_if_stale();
    assert!(pane.reread.running());
    wait(ctx, pane, |p| !p.reread.running());
}

#[test]
fn a_note_an_agent_edited_while_closed_is_highlighted_until_its_read() {
    let dir = temp_dir("fresh-closed");
    notes::create(&dir, "Plan", "mine\n", &Author::You, now_ms()).unwrap();
    let text = "# Plan\n\nmine\nan agent's line\n";
    notes::save(&dir, "plan.md", text, &agent(), now_ms()).unwrap();

    let ctx = egui::Context::default();
    let mut screen = Screen::new(&ctx);
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), "plan.md".into());
    wait(&ctx, &mut pane, |p| p.loaded);
    assert!(screen.look(&mut pane, 1.0), "highlighted at first");
    assert_eq!(fresh_of(&dir).iter().map(|f| f.line).collect::<Vec<_>>(), [3]);
    assert!(!screen.look(&mut pane, 6.0), "read by now");
    wait(&ctx, &mut pane, |_| fresh_of(&dir).is_empty());
    assert!(!pane.unsaved());
    assert_eq!(notes::read(&dir, "plan.md").unwrap(), text, "nothing is written into the note");

    let mut again = NotePane::open(&ctx, Folder::local(dir.clone()), "plan.md".into());
    wait(&ctx, &mut again, |p| p.loaded);
    assert!(!screen.look(&mut again, 0.5), "read once is read");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_open_note_highlights_an_agents_edit_and_never_mine() {
    let (ctx, dir, mut pane) = open_plan("fresh-open");
    let mut screen = Screen::new(&ctx);
    pane.editor.set_caret(2, 0);
    pane.editor.insert_text("typed here ");
    pane.note_changes();
    wait(&ctx, &mut pane, |p| !p.unsaved());
    reread(&ctx, &mut pane);
    assert!(!screen.look(&mut pane, 0.5), "my own edit");

    let text = format!("{}the agent's\n", pane.text());
    notes::save(&dir, "plan.md", &text, &agent(), now_ms()).unwrap();
    reread(&ctx, &mut pane);
    assert_eq!(pane.text(), text);
    assert!(screen.look(&mut pane, 0.5), "the agent's edit");

    // Changing that line makes it mine, here and in the index.
    let last = text.lines().count() - 1;
    pane.editor.set_caret(last, 0);
    pane.editor.insert_text("now ");
    pane.note_changes();
    assert!(!screen.look(&mut pane, 0.5));
    wait(&ctx, &mut pane, |p| !p.unsaved());
    assert_eq!(fresh_of(&dir), []);
    reread(&ctx, &mut pane);
    assert!(!screen.look(&mut pane, 0.5));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_edit_undone_before_the_save_doesnt_bring_the_highlight_back() {
    let (ctx, dir, mut pane) = open_plan("fresh-undone");
    let mut screen = Screen::new(&ctx);
    let text = format!("{}- [ ] the agent's\n", pane.text());
    notes::save(&dir, "plan.md", &text, &agent(), now_ms()).unwrap();
    reread(&ctx, &mut pane);
    assert!(screen.look(&mut pane, 0.5));
    pane.editor.set_caret(text.lines().count() - 1, 0);
    pane.insert_text("x");
    assert!(pane.key(Key::Z, SHORTCUT));
    assert_eq!(pane.text(), text);
    assert!(!screen.look(&mut pane, 0.5));
    wait(&ctx, &mut pane, |p| !p.unsaved() && fresh_of(&dir).is_empty());
    reread(&ctx, &mut pane);
    assert!(!screen.look(&mut pane, 0.5), "still mine after a re-read");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_was_read_is_told_when_the_pane_closes_and_after_a_rename() {
    let (ctx, dir, mut pane) = open_plan("fresh-close");
    let mut screen = Screen::new(&ctx);
    let text = format!("{}the agent's\n", pane.text());
    notes::save(&dir, "plan.md", &text, &agent(), now_ms()).unwrap();
    reread(&ctx, &mut pane);
    // Read, and closed before a poll could tell; meanwhile the agent gave the note another title.
    assert!(!screen.look(&mut pane, 6.0));
    assert_eq!(pane.seen.waiting.len(), 1);
    notes::save(&dir, "plan.md", &text.replace("# Plan", "# Roadmap"), &agent(), now_ms()).unwrap();
    drop(pane);
    finish_closes(Duration::from_secs(10));
    let fresh = notes::read_with_note(&dir, "roadmap.md").unwrap().1.expect("the note").fresh;
    assert_eq!(fresh.iter().map(|f| f.line).collect::<Vec<_>>(), [0], "only the title is unread");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a host's nex-host answers a read with is highlighted like a local note's lines, and
/// what is read stays read here while the host can't be told.
#[test]
fn a_hosts_note_is_highlighted_and_what_was_read_waits_for_the_host() {
    let (ctx, mut screen, mut pane, line) = read_on_a_host();
    told(&ctx, &mut pane, || Err(io::Error::new(io::ErrorKind::NotConnected, "offline")));
    assert_eq!(pane.seen.waiting, [7]);
    assert!(pane.seen.retry_at.is_some());
    pane.read_again(Reread::Text("# Plan\ntheirs\n".into(), Some(hosts_note(vec![line]))));
    assert!(!screen.look(&mut pane, 0.5));

    // Another line with the same text, which the agent wrote since, isn't taken for that one.
    let again = FreshLine { line: 2, id: 8, ..line };
    pane.read_again(Reread::Text("# Plan\ntheirs\ntheirs\n".into(), Some(hosts_note(vec![line, again]))));
    assert!(screen.look(&mut pane, 0.5));
}

#[test]
fn a_report_whose_job_dies_is_tried_again() {
    let (ctx, _screen, mut pane, _) = read_on_a_host();
    told(&ctx, &mut pane, || panic!("on purpose"));
    wait(&ctx, &mut pane, |p| p.seen.telling.is_empty());
    assert_eq!(pane.seen.waiting, [7]);
    assert!(pane.seen.retry_at.is_some());
}

#[test]
fn a_host_too_old_to_be_told_isnt_asked_again() {
    let (ctx, _screen, mut pane, _) = read_on_a_host();
    told(&ctx, &mut pane, || Err(io::Error::new(io::ErrorKind::InvalidInput, "bad request: unknown op")));
    assert!(pane.seen.waiting.is_empty() && pane.seen.telling.is_empty());
    assert!(pane.seen.retry_at.is_none());
}

#[test]
fn a_slip_and_an_undo_or_a_move_leave_the_highlight_through_the_save() {
    let (ctx, dir, mut pane) = open_plan("fresh-slip");
    let mut screen = Screen::new(&ctx);
    let text = format!("{}the agent's\nand another\n", pane.text());
    notes::save(&dir, "plan.md", &text, &agent(), now_ms()).unwrap();
    reread(&ctx, &mut pane);
    assert!(screen.look(&mut pane, 0.5));
    let texts = |pane: &NotePane| -> Vec<String> { fresh_of(&dir).iter().map(|f| pane.text().lines().nth(f.line).unwrap().to_string()).collect() };

    pane.select_all();
    pane.insert_text("x");
    screen.look(&mut pane, 0.2);
    assert!(pane.key(Key::Z, SHORTCUT));
    assert_eq!(pane.text(), text);
    assert!(screen.look(&mut pane, 0.2));
    wait(&ctx, &mut pane, |p| !p.unsaved());
    reread(&ctx, &mut pane);
    assert!(screen.look(&mut pane, 0.2));
    assert_eq!(texts(&pane), ["the agent's", "and another"]);

    // The first of them, cut and pasted above the user's own line.
    let line = text.lines().position(|l| l == "the agent's").unwrap();
    pane.editor.set_caret(line, 0);
    for _ in 0.."the agent's\n".len() {
        pane.key(Key::ArrowRight, Modifiers::SHIFT);
    }
    let cut = pane.cut().unwrap();
    assert_eq!(cut, "the agent's\n");
    pane.editor.set_caret(2, 0);
    pane.paste(&cut);
    assert!(screen.look(&mut pane, 0.2));
    wait(&ctx, &mut pane, |p| !p.unsaved());
    reread(&ctx, &mut pane);
    assert!(pane.text().contains("the agent's\nfirst words\n"), "{}", pane.text());
    assert_eq!(texts(&pane), ["the agent's", "and another"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_undo_after_the_save_brings_the_highlights_back() {
    let (ctx, dir, mut pane) = open_plan("fresh-late-undo");
    let mut screen = Screen::new(&ctx);
    let text = format!("{}the agent's\n", pane.text());
    notes::save(&dir, "plan.md", &text, &agent(), now_ms()).unwrap();
    reread(&ctx, &mut pane);
    assert!(screen.look(&mut pane, 0.5));
    pane.select_all();
    pane.insert_text("x");
    wait(&ctx, &mut pane, |p| !p.unsaved());
    reread(&ctx, &mut pane);
    assert!(!screen.look(&mut pane, 0.2));
    assert!(pane.key(Key::Z, SHORTCUT));
    wait(&ctx, &mut pane, |p| !p.unsaved());
    reread(&ctx, &mut pane);
    assert_eq!(pane.text(), text);
    assert!(screen.look(&mut pane, 0.2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_agents_line_merged_into_unsaved_text_is_highlighted() {
    let (ctx, dir, mut pane) = open_plan("fresh-merged");
    let mut screen = Screen::new(&ctx);
    pane.editor.set_caret(2, 0);
    pane.editor.insert_text("typed here ");
    pane.note_changes();
    pane.due_at = Some(Instant::now() + Duration::from_secs(60));
    notes::save(&dir, "plan.md", "# Plan\n\nfirst words\nthe agent's\n", &agent(), now_ms()).unwrap();
    reread(&ctx, &mut pane);
    assert_eq!(pane.text(), "# Plan\n\ntyped here first words\nthe agent's\n");
    assert!(screen.look(&mut pane, 0.5), "the agent's line");
    let _ = std::fs::remove_dir_all(&dir);
}
