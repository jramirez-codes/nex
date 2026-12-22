//! The file on disk: its lock, saving, loading and clearing it.

use super::*;

#[cfg(unix)]
#[test]
fn lock_is_exclusive_and_released_on_drop() {
    let dir = std::env::temp_dir().join(format!("nex-session-lock-test-{}", std::process::id()));
    let path = dir.join("nex").join("session.json");
    let first = try_lock_at(&path).unwrap();
    assert!(first._file.is_some());
    assert!(dir.join("nex").join("session.json.lock").exists());
    assert!(try_lock_at(&path).is_none());
    drop(first);
    assert!(try_lock_at(&path).unwrap()._file.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_load_clear() {
    let dir = std::env::temp_dir().join(format!("nex-session-test-{}", std::process::id()));
    let path = dir.join("nex").join("session.json");
    let s = Session { tabs: vec![tab(term("/a"))], active: 0, explorer: None, explorer_active: false };
    assert_eq!(load_from(&path), None);
    save_to(&path, &s).unwrap();
    assert!(!path.with_extension(format!("json.{}.tmp", std::process::id())).exists());
    assert_eq!(load_from(&path), Some(s));
    std::fs::write(&path, "garbage").unwrap();
    assert_eq!(load_from(&path), None);
    clear_at(&path);
    assert!(!path.exists());
    clear_at(&path);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_write_with_an_older_ticket_is_skipped() {
    let dir = std::env::temp_dir().join(format!("nex-session-tickets-{}", std::process::id()));
    let path = dir.join("session.json");
    let s = Session { tabs: vec![tab(term("/a"))], active: 0, explorer: None, explorer_active: false };
    let (older, newer) = (write_ticket(), write_ticket());
    assert!(save_json_to(&path, newer, &s.to_json()).unwrap());
    assert!(!save_json_to(&path, older, "stale").unwrap(), "an older snapshot never overwrites a newer one");
    assert_eq!(load_from(&path), Some(s));
    let _ = std::fs::remove_dir_all(&dir);
}
