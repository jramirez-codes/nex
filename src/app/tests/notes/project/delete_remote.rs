//! Deleting a note on an ssh host, against a stand-in `ssh`: it goes through the host, by
//! identity, and a gone note or an older nex-host is said so.

use crate::app::tests::notes::project::{FAKE_SSH, ask_delete, key, listing, remote_note, until, window};
use crate::project_notes::Folder;
use crate::project_notes::store::Identity;

/// On a host, the daemon is told which note: one nothing recorded that is gone is refused
/// there, and said so here.
#[test]
#[cfg(target_os = "linux")]
fn a_hosts_note_is_deleted_by_identity_and_a_gone_one_is_said_so() {
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    let ssh = crate::project_notes::store::fake_ssh::FakeSsh::new("app-gone", FAKE_SSH);
    let gone = nex_host::proto::Response::error("no such note: a.md");
    std::fs::write(&ssh.answer, format!("{}\n", serde_json::to_string(&gone).unwrap())).unwrap();
    let (mut h, _dir, _file, _agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, std::path::PathBuf::from("/home/user/project"));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, "a.md".into(), Identity { started_at: 5, started_by: None });
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("renamed or is already gone")));
    let sent = std::fs::read_to_string(&ssh.log).unwrap();
    assert!(sent.contains(r#""identity":{"started_at":5}"#), "{sent}");
}

#[test]
#[cfg(target_os = "linux")]
fn a_remote_note_is_deleted_through_its_host_and_an_old_host_says_so() {
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    use nex_host::proto::Response;
    let ssh = crate::project_notes::store::fake_ssh::FakeSsh::new("app-delete", FAKE_SSH);
    let (mut h, _dir, _file, agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, std::path::PathBuf::from("/home/user/project"));
    let reply = |r: &Response| std::fs::write(&ssh.answer, format!("{}\n", serde_json::to_string(r).unwrap())).unwrap();

    std::fs::write(ssh.root.join("list"), listing("/home/user/project", vec![remote_note("plan.md")])).unwrap();
    reply(&Response::ok());
    ask_delete(&mut h, agents, folder.clone(), "plan.md");
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    until(&mut h, "the request reached the host", |_| std::fs::read_to_string(&ssh.log).is_ok_and(|s| s.contains("note_delete")));
    let sent = std::fs::read_to_string(&ssh.log).unwrap();
    assert!(sent.contains("plan.md") && sent.contains("/home/user/project"), "{sent}");
    h.frames(3);
    assert!(h.app.chrome.toast.is_none(), "it worked");

    // An older nex-host doesn't know the request.
    reply(&Response::error("bad request: unknown op"));
    ask_delete(&mut h, agents, folder, "plan.md");
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("too old")));
    let said = h.app.chrome.toast.as_ref().map(|t| t.text().to_string()).unwrap_or_default();
    assert!(said.starts_with("Couldn't delete the note") && said.contains("example-host"), "{said}");
}
