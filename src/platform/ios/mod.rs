//! iOS backend: nex as a thin client, as on Android. Nothing runs on the phone except the
//! window; every pane works on an ssh host (`LOCAL_SHELLS` is false). iOS lets an app write
//! only inside its own container, so [`ios_setup`] points `HOME` and the XDG folders there.
//!
//! The on-screen keyboard types into a hidden text view of nex's own (`keyboard.rs`), which
//! iOS treats as a real text field (holding delete repeats); its typing reaches nex through
//! [`typed_text`], as on Android. `screen.rs` makes the window cover the whole screen and
//! reports the part the notch, home indicator and keyboard leave free, as on Android. Links
//! open in Safari (`browser.rs`).

mod browser;
mod clipboard;
mod haptics;
mod keyboard;
mod mic;
mod screen;

use std::path::PathBuf;

pub use super::fontdb::{find_font, nerd_mono_families};
pub use super::no_dnd::Dnd;
pub use super::no_watch::{DirWatch, on_dir_change};
pub use super::phone::{
    LOCAL_SHELLS, LOGIN_SHELL, REMOTE_PANES, SHORTCUTS, SMALL_SCREEN, SOFT_KEYBOARD, align_window_buttons, app_icon, apps_for, clipboard_files,
    file_manager_service, foreground_job, mime_type, notify, open_with, opened_from_desktop, proc_info, process_start, set_window_title, shell_env,
    trim_heap, tune_allocator,
};
pub use super::unix::{
    FileLock, config_dir, create_private_dir, file_mode, format_local_time, home_dir, hostname, is_executable, lock_file, owner_names,
    private_file_options, pty_options, pty_pid, shell_quote, state_dir, symlink,
};
pub use browser::open_uri;
pub use clipboard::{clipboard_text, mirror_copies};
pub use haptics::haptic;
pub use keyboard::{sync_soft_keyboard, typed_text};
pub use mic::{ask_mic, mic_allowed, prepare_mic};
pub use screen::{content_rect_px, soft_keyboard_visible};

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
    let data = container.join("Library/Application Support/nex");
    let _ = std::fs::create_dir_all(&data);
    // SAFETY: called first thing in `ios_main`, before nex starts any thread of its own.
    unsafe {
        std::env::set_var("HOME", &data);
        std::env::set_var("XDG_CONFIG_HOME", data.join("config"));
        std::env::set_var("XDG_STATE_HOME", data.join("state"));
    }
}

/// Only Android reads images off the clipboard this way (desktops read them with
/// [`ClipboardFiles`](super::ClipboardFiles)).
pub fn clipboard_has_image() -> bool {
    false
}

/// See [`clipboard_has_image`].
pub fn clipboard_image() -> Result<Option<super::PastedImage>, String> {
    Ok(None)
}

/// The iPhone app doesn't download files to the device yet: its Files pane only works on the
/// host.
pub fn downloads_dir() -> Option<PathBuf> {
    None
}

/// Where to let nex use the microphone, after the OS refused it.
pub const MIC_PERMISSION_HINT: &str = "Allow it in Settings → Privacy & Security → Microphone → nex, then share again.";

/// `nex://` links aren't handed over on iOS yet (Android reads them, `android/links.rs`).
pub fn opened_links(_ctx: &egui::Context) -> Vec<String> {
    Vec::new()
}
