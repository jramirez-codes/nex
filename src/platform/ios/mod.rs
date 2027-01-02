//! iOS backend: nex as a thin client, as on Android. Nothing runs on the phone except the
//! window; every pane works on an ssh host (`LOCAL_SHELLS` is false). iOS lets an app write
//! only inside its own container, so [`ios_setup`] points `HOME` and the XDG folders there.
//!
//! The on-screen keyboard types into a hidden text view of nex's own (`keyboard.rs`), which
//! iOS treats as a real text field (holding delete repeats); its typing reaches nex through
//! [`typed_text`], as on Android. `screen.rs` makes the window cover the whole screen and
//! reports the part the notch, home indicator and keyboard leave free, as on Android. Links
//! open in Safari (`browser.rs`), and `nex://` links iOS opens nex with arrive through
//! `links.rs`.

mod browser;
mod clipboard;
mod haptics;
mod keyboard;
mod links;
mod mic;
mod screen;

use std::path::PathBuf;

pub use super::unix::{
    FileLock, config_dir, create_private_dir, file_mode, format_local_time, home_dir, hostname, is_executable, lock_file, owner_names,
    private_file_options, pty_options, pty_pid, shell_quote, state_dir, symlink,
};
pub use crate::platform::stubs::no_dnd::Dnd;
pub use crate::platform::stubs::no_watch::{DirWatch, on_dir_change};
pub use crate::platform::stubs::phone::{
    LOCAL_AGENTS, LOCAL_SHELLS, LOGIN_SHELL, REMOTE_PANES, SHORTCUTS, SMALL_SCREEN, SOFT_KEYBOARD, align_window_buttons, app_icon, apps_for,
    clipboard_files, file_manager_service, foreground_job, listen_for_links, mime_type, notify, open_with, opened_from_desktop, proc_info,
    process_start, set_window_title, shell_env, trim_heap, tune_allocator,
};
pub use crate::platform::text::fontdb::{find_font, nerd_mono_families};
pub use browser::open_uri;
pub use clipboard::{clipboard_has_image, clipboard_image, clipboard_text, mirror_copies};
pub use haptics::haptic;
pub use keyboard::{sync_soft_keyboard, typed_text};
pub use links::{open_url as ios_open_url, opened_links};
pub use mic::{ask_mic, mic_allowed, prepare_mic};
pub use screen::{content_rect_px, keep_screen_on, soft_keyboard_visible};

use super::WindowDefaults;

/// iOS apps can't show the home-screen wallpaper: nothing to blur.
pub fn set_backdrop(_ctx: &egui::Context, _frame: &eframe::Frame, _on: bool) {}

/// No wallpaper behind the window, so never blurred.
pub fn backdrop_blurred(_ctx: &egui::Context) -> bool {
    false
}

/// No system Back key: a keyboard's Browser Back key does nothing.
pub const SYSTEM_BACK: bool = false;

/// Full screen, as on Android: no decorations or window buttons, and title-bar tabs that swipe.
pub const WINDOW: WindowDefaults = WindowDefaults {
    decorations: false,
    controls: false,
    titlebar_inset: 0.0,
    min_size: [0.0, 0.0],
    transparent: false,
    wallpaper: false,
    scroll_tabs: true,
};

/// iOS's own fonts cover symbols, emoji and CJK.
pub const FALLBACK_FAMILIES: &[&str] = &["Menlo", "Apple Symbols", "Apple Color Emoji", "PingFang SC", "Hiragino Sans"];

pub(super) const SANS_SERIF: &str = "Helvetica Neue";
pub(super) const MONOSPACE: &str = "Menlo";
/// fontdb has no list of iOS's font folders.
pub(super) const FONT_DIRS: &[&str] = &["/System/Library/Fonts"];

/// Run once by `ios_main`, before anything reads a path or spawns a thread of its own.
pub fn ios_setup() {
    // iOS sets `HOME` to the app's container, whose top level can't be written to;
    // `Library/Application Support` can, and isn't shown to the user in Files.
    let Some(container) = home_dir() else {
        eprintln!("nex: iOS gave the app no HOME; nothing will be saved");
        return;
    };
    screen::install();
    let _ = CONTAINER.set(container.clone());
    let data = container.join("Library/Application Support/nex");
    let _ = std::fs::create_dir_all(&data);
    // SAFETY: called first thing in `ios_main`, before nex starts any thread of its own.
    unsafe {
        std::env::set_var("HOME", &data);
        std::env::set_var("XDG_CONFIG_HOME", data.join("config"));
        std::env::set_var("XDG_STATE_HOME", data.join("state"));
    }
}

/// The app's Documents folder, where the Files pane saves a file downloaded from the ssh
/// host. `Info.plist` shares it (`UIFileSharingEnabled`, `LSSupportsOpeningDocumentsInPlace`),
/// so the Files app shows it as On My iPhone › nex, and the files can be opened, shared or
/// moved from there. Made if missing.
pub fn downloads_dir() -> Option<PathBuf> {
    let dir = CONTAINER.get()?.join("Documents");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// What the user calls [`downloads_dir`], for "Saved … to Files".
pub const DOWNLOADS_NAME: &str = "Files › On My iPhone › nex";

/// The app's container, iOS's `HOME` before [`ios_setup`] moves it.
static CONTAINER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Where to let nex use the microphone, after the OS refused it.
pub const MIC_PERMISSION_HINT: &str = "Allow it in Settings → Privacy & Security → Microphone → nex, then share again.";
