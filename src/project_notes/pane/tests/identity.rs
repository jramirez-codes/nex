//! Which note a pane shows: its file's names, past and present, and its machine.

use super::*;

#[test]
fn a_pane_is_its_note_under_every_name_its_file_had() {
    let (ctx, dir, mut pane) = open_plan("is-note");
    let folder = Folder::local(dir.clone());
    let first = pane.file().to_string();
    assert!(pane.shows(&folder, &first) && !pane.showed(&folder, &first));
    assert!(!pane.shows(&folder, "other.md") && !pane.showed(&folder, "other.md"));
    assert!(!pane.shows(&folder, ""), "a note being made is no file");
    assert!(!pane.shows(&Folder::local(dir.join("elsewhere")), &first), "another folder");
    assert!(!pane.shows(&remote_folder(), &first), "another machine");

    // A save under a new title renames the file: the old name is a former one.
    pane.editor.set_text("# Better plan\nfirst words\n");
    pane.note_changes();
    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| p.file() != first && !p.save.running());
    let renamed = pane.file().to_string();
    assert!(pane.shows(&folder, &renamed));
    assert!(!pane.shows(&folder, &first) && pane.showed(&folder, &first), "the old name still finds it");
    assert!(!pane.showed(&Folder::local(dir.join("elsewhere")), &first));

    // Once another note has that name, it's that note's.
    pane.forget_names(|f| f == first);
    assert!(!pane.showed(&folder, &first));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_remote_pane_is_its_note_however_its_host_is_reached() {
    let ctx = egui::Context::default();
    let pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    let mut other = remote_folder();
    if let crate::project_notes::store::Place::Host(h) = &mut other.place {
        h.direct = None;
    }
    assert!(pane.shows(&other, "plan.md"));
    let elsewhere = crate::remote::SshTarget { opts: vec![], destination: "other-host.invalid".into() };
    assert!(!pane.shows(&Folder::remote(store::Host::ssh(elsewhere), PathBuf::from("/home/user/project")), "plan.md"));
}
