//! Stubs shared by the desktop backends (Linux, macOS, Windows): no on-screen keyboard,
//! haptics, microphone permission prompt or system bars, a physical keyboard and a full-size
//! screen, and egui does the clipboard's text itself.

pub use crate::platform::files::downloads::{DOWNLOADS_NAME, downloads_dir};

/// Panes run shells on this machine.
pub const LOCAL_SHELLS: bool = true;

/// A desktop screen: settings default to their full forms.
pub const SMALL_SCREEN: bool = false;

/// A physical keyboard.
pub const SOFT_KEYBOARD: bool = false;

/// No system Back key: a keyboard's Browser Back key does nothing.
pub const SYSTEM_BACK: bool = false;

/// Desktop windows have no system bars or on-screen keyboard drawn over them.
pub fn content_rect_px() -> Option<[f32; 4]> {
    None
}

/// Only the phones have an on-screen keyboard that types outside of key events.
pub fn typed_text() -> Vec<crate::platform::Typed> {
    Vec::new()
}

/// Desktops have no haptics to play.
pub fn haptic(_kind: crate::platform::Haptic) {}

/// Desktops are left to sleep as the system sees fit.
pub fn keep_screen_on(_on: bool) {}

pub fn sync_soft_keyboard(_ctx: &egui::Context) {}

/// Links handed over by the OS (macOS, `macos/links.rs`) or fed in by `--link-feed`
/// ([`feed_links`]), oldest first.
static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// Woken when a fed link arrives, so a frame reads it.
static CTX: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

/// The `nex://` links opened since the last call: those macOS opened nex with (a tap on one
/// in a browser, a chat, a notification), and any fed in by `--link-feed`. Linux and Windows
/// aren't handed links by the OS yet. Remembers `ctx` to wake a frame when a later one arrives.
pub fn opened_links(ctx: &egui::Context) -> Vec<String> {
    let _ = CTX.get_or_init(|| ctx.clone());
    OPENED.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
}

/// Linux and Windows aren't handed links by the OS (macOS is: `macos/links.rs`).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn listen_for_links() {}

/// Queue `link` for [`opened_links`] and wake a frame to read it. Any thread.
pub(in crate::platform) fn queue_link(link: String) {
    if let Ok(mut queue) = OPENED.lock() {
        queue.push(link);
    }
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

/// `--link-feed=PATH`, for trying links on a desktop: every line written to `PATH` is a link
/// opened, as a tap on one is on Android: queued from another thread for
/// [`opened_links`], with a repaint. A FIFO (`mkfifo`) feeds a running nex
/// (`echo nex://agent/devbox/1a2b3c4d > PATH`); anything else (a plain file, `/dev/null`) is
/// read once, at start. A folder is an error.
pub fn feed_links(path: std::path::PathBuf) {
    use std::io::BufRead;
    let fifo = match is_fifo(&path) {
        Ok(fifo) => fifo,
        Err(e) => return eprintln!("nex: --link-feed {}: {e}", path.display()),
    };
    let feed = move || {
        loop {
            // A FIFO's open waits for a writer; at its end, the next writer opens it again.
            let file = match std::fs::File::open(&path) {
                Ok(f) => f,
                Err(e) => return eprintln!("nex: --link-feed {}: {e}", path.display()),
            };
            for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
                let link = line.trim();
                if link.is_empty() {
                    continue;
                }
                eprintln!("nex: links: fed: opening {link}");
                queue_link(link.to_string());
            }
            if !fifo {
                return;
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("link-feed".into()).spawn(feed) {
        eprintln!("nex: --link-feed: {e}");
    }
}

/// Whether `path` is a FIFO, read again after each writer (else it's read once); an error for
/// what can't be read as lines at all (a folder, a path that isn't there).
fn is_fifo(path: &std::path::Path) -> Result<bool, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        return Err("a folder, not a FIFO or a file".into());
    }
    #[cfg(unix)]
    return Ok(std::os::unix::fs::FileTypeExt::is_fifo(&meta.file_type()));
    #[cfg(not(unix))]
    Ok(false)
}

#[cfg(all(test, unix))]
mod tests {
    use super::is_fifo;

    #[test]
    fn only_a_fifo_is_read_again() {
        let dir = std::env::temp_dir().join(format!("nex-link-feed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("links");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        assert_eq!(is_fifo(&fifo), Ok(true));
        let file = dir.join("links.txt");
        std::fs::write(&file, "nex://agent/devbox/1a2b3c4d\n").unwrap();
        assert_eq!(is_fifo(&file), Ok(false), "a file is read once");
        assert_eq!(is_fifo("/dev/null".as_ref()), Ok(false), "a device is read once");
        assert!(is_fifo(&dir).is_err(), "a folder is an error");
        assert!(is_fifo(&dir.join("none")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Whether the on-screen keyboard is up, as far as the system has said.
pub fn soft_keyboard_visible() -> Option<bool> {
    None
}

/// Desktops ask for the microphone themselves when it's opened, or don't ask at all.
pub fn mic_allowed() -> bool {
    true
}

pub fn ask_mic() {}

/// Opening the mic is all it takes here.
pub fn prepare_mic() -> Result<(), crate::platform::MicRefused> {
    Ok(())
}

/// Only Android reads images off the clipboard this way (desktops read them with
/// [`ClipboardFiles`](crate::platform::ClipboardFiles)).
pub fn clipboard_has_image() -> bool {
    false
}

/// See [`clipboard_has_image`].
pub fn clipboard_image() -> Result<Option<crate::platform::PastedImage>, String> {
    Ok(None)
}

/// egui reads and writes the system clipboard itself here (Ctrl+V reaches text fields), so
/// nex never needs to.
pub fn clipboard_text() -> Option<String> {
    None
}

/// egui already puts what nex copies on the system clipboard.
pub fn mirror_copies(_ctx: &egui::Context) {}
