//! Linux backend: `/proc`, fontconfig, `xdg-open`, desktop entries, Wayland drag and drop, and
//! glibc heap tuning.

mod apps;
mod backdrop;
mod clipboard;
mod dnd;
mod file_manager;
mod fonts;
mod memory;
mod proc;
mod watch;

pub use super::unix::{
    FileLock, config_dir, create_private_dir, file_mode, format_local_time, home_dir, hostname, is_executable, lock_file, owner_names,
    private_file_options, pty_options, pty_pid, shell_quote, state_dir, symlink,
};
pub use crate::platform::stubs::desktop::{
    DOWNLOADS_NAME, LOCAL_SHELLS, SMALL_SCREEN, SOFT_KEYBOARD, SYSTEM_BACK, ask_mic, clipboard_has_image, clipboard_image, clipboard_text,
    content_rect_px, downloads_dir, feed_links, haptic, keep_screen_on, listen_for_links, mic_allowed, mirror_copies, opened_links, prepare_mic,
    soft_keyboard_visible, sync_soft_keyboard, typed_text,
};
pub use apps::{apps_for, mime_type, open_with};
pub use clipboard::clipboard_files;
pub use dnd::Dnd;
pub use file_manager::file_manager_service;
pub use fonts::{FALLBACK_FAMILIES, find_font, nerd_mono_families};
pub use memory::{trim_heap, tune_allocator};
pub use proc::{foreground_job, proc_info, process_start};
pub use watch::{DirWatch, on_dir_change};

use super::{ShortcutStyle, WindowDefaults};
pub use backdrop::{backdrop_blurred, set_backdrop};

/// Panes on a `nex-host` session on an ssh host, and the explorer and diffs following a pane
/// there (a unix socket pair and POSIX shell).
pub const REMOTE_PANES: bool = true;

/// This machine can have a `nex-host` daemon the Agents pane watches.
pub const LOCAL_AGENTS: bool = true;

/// Terminals start the shell as it is, not as a login shell.
pub const LOGIN_SHELL: bool = false;

pub const SHORTCUTS: ShortcutStyle = ShortcutStyle::Ctrl;

/// nex draws its own title bar and window buttons.
pub const WINDOW: WindowDefaults = WindowDefaults {
    decorations: false,
    controls: true,
    titlebar_inset: 0.0,
    min_size: [420.0, 260.0],
    transparent: true,
    wallpaper: true,
    scroll_tabs: false,
};

/// Desktop launchers start nex in the home folder already, so there is nothing to detect.
/// The window keeps eframe's default icon (on macOS, the bundle's own icon wins).
pub fn app_icon() -> Option<egui::IconData> {
    None
}

/// nex draws its own window buttons here, so there is nothing to align (macOS only).
pub fn align_window_buttons(_frame: &eframe::Frame, _height: f32) {}

pub fn set_window_title(ctx: &egui::Context, _frame: &eframe::Frame, title: &str, _buttons_height: Option<f32>) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.to_owned()));
}

pub fn opened_from_desktop() -> bool {
    false
}

/// Linux sessions pass the locale on to every app.
pub fn shell_env() -> Vec<(String, String)> {
    Vec::new()
}

/// Open a URI with the desktop's default handler.
pub fn open_uri(uri: &std::ffi::OsStr) {
    super::unix::spawn_opener("xdg-open", uri);
}

/// A desktop notification through `notify-send` (libnotify, which speaks the freedesktop
/// `org.freedesktop.Notifications` D-Bus interface). Nothing happens without it.
pub fn notify(title: &str, body: &str) {
    let args = ["--app-name=nex", "--icon=nex", "--", title, body].map(str::to_string).to_vec();
    super::unix::spawn_quiet("notify-send", args);
}

/// Where to let nex use the microphone, after the OS refused it.
pub const MIC_PERMISSION_HINT: &str = "Check that your user can open audio devices (the `audio` group), and that no other app has the microphone.";
