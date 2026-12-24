//! The lines an agent changed, from its save to being read: through the index, the pane and the
//! editor.

use super::*;
use nex_host::notes::{FreshLine, line_hash};

use crate::jobs::Job;
use crate::project_notes::pane::NotePaint;
use crate::ui::theme::Theme;

/// Draws a pane, at times of its own.
struct Screen {
    ctx: egui::Context,
    theme: Theme,
    time: f64,
}

impl Screen {
    fn new(ctx: &egui::Context) -> Screen {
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
                let args = NotePaint { pane: 1, focused: true, theme, back: false, zoom: 1.0, round: None };
                pane.paint(ui, ui.painter(), ui.max_rect(), args);
            });
        });
        let tint = self.theme.green.gamma_multiply(0.12);
        out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == tint))
    }

    /// Look at `pane` for `seconds`: whether it still highlights anything.
    fn look(&mut self, pane: &mut NotePane, seconds: f64) -> bool {
        let until = self.time + seconds;
        let mut lit = false;
        while self.time < until {
            lit = self.frame(pane);
        }
        lit
    }
}

fn fresh_of(dir: &Path) -> Vec<FreshLine> {
    notes::find(dir, "plan.md").unwrap().expect("the note").fresh
}

/// Have the pane look at its file again now.
fn reread(ctx: &egui::Context, pane: &mut NotePane) {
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
    assert_eq!(fresh_of(&dir), [FreshLine { line: 3, hash: line_hash("an agent's line") }]);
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

/// What a host's nex-host answers a read with is highlighted like a local note's lines, and
/// what is read stays read here while the host can't be told.
#[test]
fn a_hosts_note_is_highlighted_and_what_was_read_waits_for_the_host() {
    let ctx = egui::Context::default();
    let mut screen = Screen::new(&ctx);
    let mut pane = NotePane::blank(&ctx, remote_folder(), "plan.md".into());
    let line = FreshLine { line: 1, hash: line_hash("theirs") };
    let note = Note {
        file: "plan.md".into(),
        title: "Plan".into(),
        started_by: Some(Author::You),
        started_at: 1,
        edited_by: Some(agent()),
        edited_at: 2,
        checked: 0,
        boxes: 0,
        fresh: vec![line],
    };
    pane.loaded_from(Ok(("# Plan\ntheirs\n".into(), Some(note.clone()))));
    assert!(screen.look(&mut pane, 0.5));
    assert!(!screen.look(&mut pane, 6.0));
    assert_eq!(pane.seen.waiting, [line]);

    // The host can't be reached: kept for later, and a re-read that still has it shows nothing.
    pane.seen.telling = std::mem::take(&mut pane.seen.waiting);
    pane.seen.job = Job::new();
    pane.seen.job.start("test-seen", ctx.clone(), || Err(io::Error::new(io::ErrorKind::NotConnected, "offline")));
    wait(&ctx, &mut pane, |p| !p.seen.job.running());
    assert_eq!(pane.seen.waiting, [line]);
    assert!(pane.seen.retry_at.is_some());
    pane.read_again(Reread::Text("# Plan\ntheirs\n".into(), Some(note)));
    assert!(!screen.look(&mut pane, 0.5));
}
