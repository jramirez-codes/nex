//! Watching folders for changes with inotify, so a file explorer updates the moment
//! something in its folder changes (another nex moved a file away, `mv` in a terminal, a
//! file manager) instead of on its next periodic re-read.
//!
//! One inotify instance and one thread serve every watch. inotify hands out one watch per
//! folder, shared by everything watching it, so watches are counted and removed with the last.
//! Each read's events are parsed for their watch descriptors, which map back to the folders
//! as they were passed to [`DirWatch::new`], so a listener learns which folders changed. When
//! that can't be told (events were lost, or a folder was moved or deleted, so folders inside
//! it may be on screen) listeners are told to treat every folder as changed.

use std::collections::HashMap;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use nex_host::util::Locked;

/// Created, deleted, renamed or moved in or out, finished writing, or permissions changed. Not
/// every write: a file being copied in would wake the app thousands of times.
const MASK: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_CLOSE_WRITE
    | libc::IN_ATTRIB
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF;

struct Watcher {
    fd: i32,
    /// Watch descriptor → how many `DirWatch`es use it, and every path `DirWatch::new` was
    /// given for it (one folder reached by a link and by its own path is one watch).
    dirs: Mutex<HashMap<i32, (usize, Vec<PathBuf>)>>,
}

static WATCHER: OnceLock<Option<Watcher>> = OnceLock::new();
type Callback = Box<dyn Fn(Option<&[PathBuf]>) + Send + Sync>;
static ON_CHANGE: Mutex<Vec<Callback>> = Mutex::new(Vec::new());

/// Call `f` (on a background thread) whenever a watched folder changes, from now on, with the
/// folders that changed as they were passed to [`DirWatch::new`]; `None` when it can't tell
/// which (every folder may have): events were lost, or a folder was moved or deleted.
pub fn on_dir_change(f: impl Fn(Option<&[PathBuf]>) + Send + Sync + 'static) {
    ON_CHANGE.locked().push(Box::new(f));
}

fn watcher() -> Option<&'static Watcher> {
    WATCHER
        .get_or_init(|| {
            // SAFETY: plain syscall.
            let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
            if fd < 0 {
                return None;
            }
            std::thread::Builder::new().name("nex-inotify".into()).spawn(move || read_events(fd)).ok()?;
            Some(Watcher { fd, dirs: Mutex::new(HashMap::new()) })
        })
        .as_ref()
}

/// The watch descriptors of the events in `buf` (what one `read` returned), in order and
/// without repeats, leaving out the ones for watches that were removed (`IN_IGNORED`); and
/// whether it can't be told which folders changed (`everything`): the kernel's queue
/// overflowed, or a folder was moved or deleted (folders inside it may be on screen, and no
/// watch of theirs reports it).
fn parse_events(buf: &[u8]) -> (Vec<i32>, bool) {
    const HEADER: usize = std::mem::size_of::<libc::inotify_event>();
    let mut wds = Vec::new();
    let mut everything = false;
    let mut at = 0;
    while at + HEADER <= buf.len() {
        // SAFETY: the header lies within `buf` (checked above); it may be unaligned.
        let ev: libc::inotify_event = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at).cast()) };
        let end = at + HEADER + ev.len as usize;
        if end > buf.len() {
            break;
        }
        at = end;
        let dir_gone = ev.mask & libc::IN_ISDIR != 0 && ev.mask & (libc::IN_MOVED_FROM | libc::IN_DELETE) != 0;
        if ev.mask & (libc::IN_Q_OVERFLOW | libc::IN_MOVE_SELF | libc::IN_DELETE_SELF) != 0 || ev.wd == -1 || dir_gone {
            everything = true;
        } else if ev.mask & libc::IN_IGNORED == 0 && !wds.contains(&ev.wd) {
            wds.push(ev.wd);
        }
    }
    (wds, everything)
}

/// Wait for events; each read (however many events it holds) is one change, reported with the
/// folders it touched.
fn read_events(fd: i32) {
    let mut buf = [0u8; 4096];
    loop {
        // SAFETY: reading into a buffer of the given length.
        let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        if n <= 0 {
            return;
        }
        let (wds, everything) = parse_events(&buf[..n as usize]);
        if everything {
            for f in ON_CHANGE.locked().iter() {
                f(None);
            }
        } else {
            let folders: Vec<PathBuf> = match watcher() {
                Some(w) => {
                    let dirs = w.dirs.locked();
                    wds.iter().filter_map(|wd| dirs.get(wd)).flat_map(|(_, paths)| paths.iter().cloned()).collect()
                }
                None => Vec::new(),
            };
            if !folders.is_empty() {
                for f in ON_CHANGE.locked().iter() {
                    f(Some(&folders));
                }
            }
        }
        // Let a burst of changes (a build, an archive unpacking) pile up into the next read.
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// A folder being watched for as long as this lives.
pub struct DirWatch {
    wd: i32,
}

impl DirWatch {
    /// Watch `dir`; `None` if it can't be (gone, no permission, out of inotify watches).
    pub fn new(dir: &Path) -> Option<Self> {
        let w = watcher()?;
        let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
        // Holding the lock keeps a concurrent drop from removing the shared watch in between.
        let mut dirs = w.dirs.locked();
        // SAFETY: a valid fd and C string.
        let wd = unsafe { libc::inotify_add_watch(w.fd, path.as_ptr(), MASK) };
        if wd < 0 {
            return None;
        }
        let (n, paths) = dirs.entry(wd).or_default();
        *n += 1;
        if !paths.iter().any(|p| p == dir) {
            paths.push(dir.to_path_buf());
        }
        Some(Self { wd })
    }
}

impl Drop for DirWatch {
    fn drop(&mut self) {
        let Some(w) = watcher() else { return };
        let mut dirs = w.dirs.locked();
        let Some((n, _)) = dirs.get_mut(&self.wd) else { return };
        *n -= 1;
        if *n == 0 {
            dirs.remove(&self.wd);
            // SAFETY: plain syscall on our own fd and watch.
            unsafe { libc::inotify_rm_watch(w.fd, self.wd) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    static DIRS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    static UNKNOWN: AtomicUsize = AtomicUsize::new(0);
    /// The live tests share the one watcher, its callbacks and the counters above: they run one
    /// at a time, and each waits for its own condition rather than for any change.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Waits until every one of `paths` was reported as changed since `DIRS` was last cleared,
    /// or until a `None` (every folder) came in after `unknown` were counted. Other tests in
    /// the same process (explorers in the app tests) share the watcher, and a read holding one
    /// of their folder moves reports everything, ours included, as it should.
    fn wait_reported(paths: &[&Path], unknown: usize) -> bool {
        wait_until(|| UNKNOWN.load(Ordering::SeqCst) > unknown || paths.iter().all(|p| DIRS.locked().iter().any(|d| d == p)))
    }

    fn wait_until(done: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// One `inotify_event` record as the kernel lays it out: the header, then `name_len` bytes of name.
    fn record(wd: i32, mask: u32, name_len: u32) -> Vec<u8> {
        let ev = libc::inotify_event { wd, mask, cookie: 0, len: name_len };
        // SAFETY: a plain struct of integers, viewed as bytes.
        let head =
            unsafe { std::slice::from_raw_parts((&ev as *const libc::inotify_event).cast::<u8>(), std::mem::size_of::<libc::inotify_event>()) };
        let mut v = head.to_vec();
        v.extend(std::iter::repeat_n(b'x', name_len as usize));
        v
    }

    #[test]
    fn parse_events_lists_each_watch_once_in_order() {
        let buf = [record(3, libc::IN_CREATE, 0), record(5, libc::IN_DELETE, 0), record(3, libc::IN_ATTRIB, 0)].concat();
        assert_eq!(parse_events(&buf), (vec![3, 5], false));
    }

    #[test]
    fn parse_events_leaves_out_removed_watches() {
        let buf = [record(3, libc::IN_IGNORED, 0), record(4, libc::IN_CREATE, 0)].concat();
        assert_eq!(parse_events(&buf), (vec![4], false));
    }

    #[test]
    fn parse_events_flags_an_overflow() {
        let buf = [record(2, libc::IN_CREATE, 0), record(-1, libc::IN_Q_OVERFLOW, 0)].concat();
        assert_eq!(parse_events(&buf), (vec![2], true));
    }

    #[test]
    fn parse_events_flags_folders_moved_or_deleted_but_not_files() {
        assert_eq!(parse_events(&record(3, libc::IN_DELETE, 0)), (vec![3], false));
        for mask in [libc::IN_DELETE | libc::IN_ISDIR, libc::IN_MOVED_FROM | libc::IN_ISDIR, libc::IN_MOVE_SELF, libc::IN_DELETE_SELF] {
            assert!(parse_events(&record(3, mask, 0)).1, "mask {mask:#x}");
        }
        // A folder created or moved in is just a change of the folder it is in.
        assert_eq!(parse_events(&record(3, libc::IN_CREATE | libc::IN_ISDIR, 0)), (vec![3], false));
    }

    #[test]
    fn parse_events_skips_names_and_ignores_a_truncated_tail() {
        let mut buf = [record(7, libc::IN_CREATE, 16), record(8, libc::IN_CREATE, 0)].concat();
        assert_eq!(parse_events(&buf).0, vec![7, 8]);
        // A record cut short in its name, and one cut short in its header.
        let whole = buf.len();
        buf.extend(record(9, libc::IN_CREATE, 16));
        buf.truncate(whole + std::mem::size_of::<libc::inotify_event>() + 4);
        assert_eq!(parse_events(&buf).0, vec![7, 8]);
        buf.truncate(whole + 3);
        assert_eq!(parse_events(&buf).0, vec![7, 8]);
    }

    #[test]
    fn notices_files_moving_out_and_shares_watches() {
        let _serial = serial();
        on_dir_change(|dirs| match dirs {
            Some(dirs) => DIRS.locked().extend_from_slice(dirs),
            None => {
                UNKNOWN.fetch_add(1, Ordering::SeqCst);
            }
        });
        let dir = std::env::temp_dir().join(format!("nex-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let Some(first) = DirWatch::new(&dir) else {
            eprintln!("skipped: no inotify instance or watch could be made on this machine");
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        };
        let second = DirWatch::new(&dir).unwrap();
        assert_eq!(first.wd, second.wd);

        DIRS.locked().clear();
        let unknown = UNKNOWN.load(Ordering::SeqCst);
        std::fs::rename(dir.join("a.txt"), dir.join("sub/a.txt")).unwrap();
        assert!(wait_reported(&[&dir], unknown), "the change wasn't reported for the watched folder: {:?}", DIRS.locked());

        // Dropping one watcher keeps the folder watched for the other.
        drop(first);
        std::thread::sleep(Duration::from_millis(50));
        DIRS.locked().clear();
        let unknown = UNKNOWN.load(Ordering::SeqCst);
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        assert!(wait_reported(&[&dir], unknown), "watch removed while still in use");

        // The same folder through a link is the same watch, and a change is reported under
        // both paths, so the explorer showing either re-reads.
        let link = std::env::temp_dir().join(format!("nex-watch-link-{}", std::process::id()));
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        let linked = DirWatch::new(&link).unwrap();
        assert_eq!(linked.wd, second.wd);
        DIRS.locked().clear();
        let unknown = UNKNOWN.load(Ordering::SeqCst);
        std::fs::write(dir.join("c.txt"), "c").unwrap();
        assert!(wait_reported(&[&dir, &link], unknown), "not reported under both paths: {:?}", DIRS.locked());
        drop(linked);
        drop(second);
        std::fs::remove_file(&link).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A folder renamed inside a watched one can't be told by folder: the callback gets `None`.
    #[test]
    fn a_folder_moved_inside_a_watched_one_reports_everything() {
        let _serial = serial();
        on_dir_change(|dirs| {
            if dirs.is_none() {
                UNKNOWN.fetch_add(1, Ordering::SeqCst);
            }
        });
        let dir = std::env::temp_dir().join(format!("nex-watch-dirs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let Some(watch) = DirWatch::new(&dir) else {
            eprintln!("skipped: no inotify instance or watch could be made on this machine");
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        };
        let unknown = UNKNOWN.load(Ordering::SeqCst);
        std::fs::rename(dir.join("sub"), dir.join("sub2")).unwrap();
        assert!(wait_until(|| UNKNOWN.load(Ordering::SeqCst) > unknown), "a renamed folder wasn't reported as `None`");
        drop(watch);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
