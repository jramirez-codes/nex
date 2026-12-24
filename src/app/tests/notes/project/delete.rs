//! Deleting a note, the plain cases: the alert asks first, a confirmed delete closes the pane
//! and leaves nothing behind, a delete that can't happen keeps the unsaved text and says so,
//! and quitting waits for one under way.

use std::time::Duration;

use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

#[cfg(target_os = "linux")]
use crate::app::tests::notes::project::{FAKE_SSH, fake_ssh, listing, remote_note};
use crate::app::tests::notes::project::{ask_delete, copies, identity, key, note_files, open_with_unsaved_typing, settle_jobs, until, window};
use crate::project_notes::Folder;
#[cfg(target_os = "linux")]
use crate::project_notes::store::Identity;

#[test]
fn delete_asks_first_and_cancel_deletes_nothing() {
    let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
    let folder = Folder::local(dir.path().to_path_buf());
    ask_delete(&mut h, agents, folder.clone(), &file);
    assert!(
        matches!(&h.app.ssh.agent_prompt, Some(crate::app::ssh::hosts::AgentPrompt::DeleteNote { file: f, .. }) if *f == file),
        "{:?}",
        h.app.ssh.agent_prompt
    );
    assert!(h.app.ssh_modal_open(), "the alert takes the keyboard");
    assert!(notes::notes_dir(dir.path()).join(&file).exists(), "nothing is deleted before the answer");
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    h.frames(3);
    assert!(h.app.ssh.agent_prompt.is_none());
    assert!(notes::notes_dir(dir.path()).join(&file).exists());
    assert!(h.app.panes.note(id).is_some(), "its pane stays");
}

#[test]
fn a_confirmed_delete_removes_the_note_closes_its_pane_and_writes_nothing_back() {
    let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
    let folder = Folder::local(dir.path().to_path_buf());
    ask_delete(&mut h, agents, folder.clone(), &file);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(h.app.panes.note(id).is_none(), "its pane is closed at once");
    until(&mut h, "the file is gone", |_| !notes::notes_dir(dir.path()).join(&file).exists());
    // Give a write-back every chance to happen.
    for _ in 0..30 {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(note_files(&dir).is_empty(), "no note, no copy: {:?}", note_files(&dir));
    assert!(notes::list(dir.path()).unwrap().is_empty(), "its index entry is gone too");
    assert!(h.app.chrome.toast.is_none(), "nothing failed");
}

#[test]
fn a_note_that_cant_be_found_is_said_so_and_its_unsaved_text_kept() {
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let which = identity(dir.path(), &file);
    // Its file is gone already: a pane that wrote its text back would make a note of it.
    notes::delete(dir.path(), &file).unwrap();
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, Folder::local(dir.path().to_path_buf()), file, which);
    assert!(h.app.panes.note(id).is_none());
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("renamed or is already gone")));
    settle_jobs(&mut h);
    assert!(note_files(&dir).is_empty(), "the pane wrote nothing back: {:?}", note_files(&dir));
    let kept = copies();
    assert_eq!(kept.len(), 1, "{kept:?}");
    let said = h.app.chrome.toast.as_ref().unwrap().text().to_string();
    assert!(said.contains(&kept[0].display().to_string()), "{said}");
    let _ = std::fs::remove_file(&kept[0]);
}

#[test]
fn a_note_someone_else_retitled_is_deleted_under_its_new_name() {
    let (mut h, dir, file, _agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    h.app.project_notes.set(folder.clone(), notes::list(dir.path()).unwrap());
    let base = notes::read(dir.path(), &file).unwrap();
    let which = identity(dir.path(), &file);
    let agent = Author::Agent { name: "builder".into(), cli: None };
    notes::save_over(dir.path(), &file, &base, "# Better plan\n", &agent, now_ms()).unwrap();
    // Listed again while the alert is up: the old name is no longer there.
    h.app.project_notes.set(folder.clone(), notes::list(dir.path()).unwrap());
    assert!(!note_files(&dir).contains(&file), "renamed");
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, file, which);
    until(&mut h, "the renamed note is deleted", |_| note_files(&dir).is_empty());
    settle_jobs(&mut h);
    assert!(h.app.chrome.toast.is_none(), "nothing failed");
}

/// Closing the window right after confirming (the delete can close the last tab itself)
/// still deletes: quit waits for it.
#[test]
#[cfg(target_os = "linux")]
fn quitting_waits_for_a_delete_under_way() {
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    let (log, answer, _env) = fake_ssh("quit-delete");
    let slow = FAKE_SSH.replace("#!/bin/sh\n", "#!/bin/sh\nsleep 1\n");
    std::fs::write(log.parent().unwrap().join("bin").join("ssh"), slow).unwrap();
    let ok = serde_json::to_string(&nex_host::proto::Response::ok()).unwrap();
    std::fs::write(&answer, format!("{ok}\n")).unwrap();
    std::fs::write(log.parent().unwrap().join("list"), listing("/home/user/project", vec![remote_note("plan.md")])).unwrap();
    let (mut h, _dir, _file, _agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, std::path::PathBuf::from("/home/user/project"));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, "plan.md".into(), Identity::of(&remote_note("plan.md")));
    h.app.finish_notes_on_exit(Duration::from_secs(10));
    assert!(std::fs::read_to_string(&log).is_ok_and(|s| s.contains("note_delete")), "the delete was done before quit returned");
}

#[test]
#[cfg(unix)]
fn a_failed_delete_keeps_the_unsaved_text_and_says_where() {
    use std::os::unix::fs::PermissionsExt;
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let notes_dir = notes::notes_dir(dir.path());
    let mode = |m| std::fs::set_permissions(&notes_dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, Folder::local(dir.path().to_path_buf()), file.clone(), identity(dir.path(), &file));
    assert!(h.app.panes.note(id).is_none());
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().starts_with("Couldn't delete the note")));
    mode(0o755);
    let kept = copies();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(std::fs::read_to_string(&kept[0]).unwrap().contains("typed just before the delete"));
    let said = h.app.chrome.toast.as_ref().unwrap().text().to_string();
    assert!(said.contains(&kept[0].display().to_string()), "{said}");
    assert!(notes_dir.join(&file).exists(), "the note is still there");
    let _ = std::fs::remove_file(&kept[0]);
}

#[test]
fn a_delete_takes_the_note_out_of_the_list_in_the_same_frame() {
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let folder = Folder::local(dir.path().to_path_buf());
    h.app.project_notes.set(folder.clone(), notes::list(dir.path()).unwrap());
    assert!(h.app.project_notes.notes(&folder).unwrap().iter().any(|n| n.file == file));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder.clone(), file.clone(), identity(dir.path(), &file));
    assert!(h.app.project_notes.notes(&folder).unwrap().iter().all(|n| n.file != file), "gone from the Notes group at once");
    assert!(h.app.panes.note(id).is_none());
}
