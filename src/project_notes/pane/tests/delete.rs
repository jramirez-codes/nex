//! Deleting a note: the delete waits for any write of it that is still under way.

use super::*;
use crate::project_notes::library::Library;

/// Poll `library` until a delete has finished, and say how it went.
fn wait_deleted(library: &mut Library) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(done) = library.poll_deleted().pop() {
            return done.result;
        }
        assert!(Instant::now() < deadline, "never deleted");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A pane closed just before the delete is still writing: the delete waits for it. Done
/// first, that write would find the file gone and make the note again.
#[test]
fn a_delete_waits_for_a_closed_panes_last_write() {
    let (ctx, dir, pane) = open_plan("delete-closing");
    let folder = Folder::local(dir.clone());
    let file = pane.file.clone();
    let close = close_of(folder.clone(), &file, &pane.saved_text, "# Plan\ntyped before closing\n");
    drop(pane);
    spawn_close(folder.clone(), move || {
        std::thread::sleep(Duration::from_millis(300));
        close.write(None);
    });
    let which = Identity::of(&notes::list(&dir).expect("listed")[0]);
    let mut library = Library::new();
    library.delete(&ctx, folder, file, which, Vec::new(), Vec::new());
    let result = wait_deleted(&mut library);
    assert!(result.is_ok(), "{result:?}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(md_files(&dir), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The save is running and hasn't written when the delete comes: the delete waits for
/// it. Done first, the save would find the file gone and make the note again.
#[test]
fn a_delete_waits_for_the_running_save() {
    let (ctx, dir, mut pane) = open_plan("delete-slow-save");
    let folder = Folder::local(dir.clone());
    let (file, base, at) = (pane.file.clone(), pane.saved_text.clone(), folder.clone());
    pane.save.start("nex-test-save", ctx.clone(), move || {
        std::thread::sleep(Duration::from_millis(300));
        save_job(&at, &file, None, &base, "# Plan\nmore\n", &store::make_key())
    });
    let file = pane.file.clone();
    let mut library = Library::new();
    let which = Identity::of(&notes::list(&dir).expect("listed")[0]);
    library.delete(&ctx, folder, file, which, vec![pane.doom()], Vec::new());
    drop(pane);
    let result = wait_deleted(&mut library);
    assert!(result.is_ok(), "{result:?}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(md_files(&dir), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}
