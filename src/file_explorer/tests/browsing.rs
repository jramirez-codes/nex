//! Moving around and picking items: sorting, hidden files, reveal, Up, Back and Forward, marks
//! and what they apply to.

use super::*;

#[test]
fn folders_first_then_case_insensitive() {
    let dir = fixture("sort");
    let b = FileExplorer::new(dir.clone());
    assert_eq!(names(&b), ["Alpha", "beta", "Apple.md", "zeta.txt"]);
    assert_eq!(b.entries[2].size, Some(5));
    assert_eq!(b.entries[0].size, None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hidden_files_toggle() {
    let dir = fixture("hidden");
    let mut b = FileExplorer::new(dir.clone());
    assert!(!names(&b).iter().any(|n| n.starts_with('.')));
    b.toggle_hidden();
    assert_eq!(names(&b), [".hidden_dir", "Alpha", "beta", ".env", "Apple.md", "zeta.txt"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reveal_item_selects_it_showing_hidden_files_if_needed() {
    let dir = fixture("reveal");
    let mut b = FileExplorer::new(dir.clone());
    b.reveal_item(&dir.join("zeta.txt"));
    assert_eq!(b.entries[b.selected].name, "zeta.txt");
    assert!(!b.show_hidden);
    b.reveal_item(&dir.join(".env"));
    assert!(b.show_hidden);
    assert_eq!(b.entries[b.selected].name, ".env");
    // Items outside this folder are left alone.
    b.reveal_item(&dir.join("beta/nothing"));
    assert_eq!(b.entries[b.selected].name, ".env");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn up_selects_the_folder_we_came_from() {
    let dir = fixture("up");
    let mut b = FileExplorer::new(dir.join("beta"));
    b.up();
    assert_eq!(b.dir, dir);
    assert_eq!(b.entries[b.selected].name, "beta");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn back_and_forward() {
    let dir = fixture("history");
    std::fs::create_dir(dir.join("beta/deep")).unwrap();
    let mut b = FileExplorer::new(dir.clone());
    assert!(!b.can_go_back());
    b.navigate(dir.join("beta"));
    b.navigate(dir.join("beta/deep"));
    b.go_back();
    assert_eq!(b.dir, dir.join("beta"));
    assert_eq!(b.entries[b.selected].name, "deep");
    b.go_back();
    assert_eq!(b.dir, dir);
    assert_eq!(b.entries[b.selected].name, "beta");
    assert!(!b.can_go_back());
    b.go_forward();
    assert_eq!(b.dir, dir.join("beta"));
    // Going somewhere new forgets the folders ahead.
    b.navigate(dir.join("Alpha"));
    assert!(!b.can_go_forward());
    b.go_back();
    assert_eq!(b.dir, dir.join("beta"));
    // Up counts as a step too.
    b.up();
    b.go_back();
    assert_eq!(b.dir, dir.join("beta"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unreadable_dir_reports_error() {
    let b = FileExplorer::new(PathBuf::from("/definitely/not/a/real/dir"));
    assert!(b.error.is_some());
    assert!(b.entries.is_empty());
}

#[test]
fn targets_follow_marks_in_listing_order() {
    let dir = fixture("targets");
    let mut b = FileExplorer::new(dir.clone());
    assert_eq!(b.targets(), [dir.join("Alpha")]);
    b.toggle_mark(3);
    b.toggle_mark(1);
    assert_eq!(b.targets(), [dir.join("beta"), dir.join("zeta.txt")]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Whether the delete dialog warns about folders is worked out once, when it is asked for,
/// from the listing: the dialog doesn't look at the disk on every frame it is open.
#[test]
fn delete_dialog_knows_about_folders_from_the_listing() {
    let dir = fixture("delete-folder");
    let mut b = FileExplorer::new(dir.clone());
    b.selected = 3;
    b.request_delete();
    assert_eq!(b.confirm_delete.as_deref(), Some(&[dir.join("zeta.txt")][..]));
    assert!(!b.delete_has_folder);
    b.cancel_delete();

    b.toggle_mark(3);
    b.toggle_mark(0);
    b.request_delete();
    assert!(b.delete_has_folder);
    // The answer was taken when asked: the folder vanishing from the disk doesn't change it.
    std::fs::remove_dir_all(dir.join("Alpha")).unwrap();
    assert!(b.delete_has_folder);
    b.cancel_delete();

    // A link to a folder is deleted as a link, without what's inside the folder.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("beta"), dir.join("link")).unwrap();
        b.clear_selection();
        b.refresh();
        let link = b.entries.iter().position(|e| e.name == "link").unwrap();
        assert!(b.entries[link].is_dir && b.entries[link].is_symlink);
        b.selected = link;
        b.request_delete();
        assert!(!b.delete_has_folder);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_explorers_share_an_origin() {
    let dir = fixture("origin");
    let (a, b) = (FileExplorer::new(dir.clone()), FileExplorer::new(dir.join("beta")));
    assert_eq!(a.origin(), b.origin());
    assert!(!a.origin().is_remote());
    std::fs::remove_dir_all(dir).unwrap();
}
