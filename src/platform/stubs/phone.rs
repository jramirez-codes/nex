//! Stubs shared by the phone backends (Android, iOS): nex there is a thin client to ssh hosts,
//! so there are no local processes, shells, apps, MIME types, file manager service,
//! notifications (yet), allocator tuning or window title.

use std::path::Path;

use crate::platform::{ProcInfo, ShortcutStyle};

/// No shells on the phone: panes are ssh sessions to a host.
pub const LOCAL_SHELLS: bool = false;

/// Panes on a `nex-host` session on an ssh host, and the explorer and diffs following a pane
/// there (a unix socket pair and POSIX shell).
pub const REMOTE_PANES: bool = true;

/// This machine can have a `nex-host` daemon the Agents pane watches.
pub const LOCAL_AGENTS: bool = false;

/// Terminals start the shell as it is, not as a login shell.
pub const LOGIN_SHELL: bool = false;

/// A phone's screen: settings default to their compact forms.
pub const SMALL_SCREEN: bool = true;

/// The on-screen keyboard: nex asks for it while a terminal has focus.
pub const SOFT_KEYBOARD: bool = true;

pub const SHORTCUTS: ShortcutStyle = ShortcutStyle::Ctrl;

/// The window keeps eframe's default icon; the launcher or home screen icon comes from the app
/// package.
pub fn app_icon() -> Option<egui::IconData> {
    None
}

/// No window buttons to align (macOS only).
pub fn align_window_buttons(_frame: &eframe::Frame, _height: f32) {}

/// The phone shows the app's name, not a window title.
pub fn set_window_title(_ctx: &egui::Context, _frame: &eframe::Frame, _title: &str, _buttons_height: Option<f32>) {}

/// Started from the launcher or home screen, always.
pub fn opened_from_desktop() -> bool {
    true
}

/// No local shells, so nothing to pass them.
pub fn shell_env() -> Vec<(String, String)> {
    Vec::new()
}

/// There are no local processes to look at.
pub fn proc_info(_pid: u32) -> ProcInfo {
    ProcInfo::default()
}

pub fn foreground_job(_pid: u32) -> Option<u32> {
    None
}

pub fn process_start(_pid: u32) -> Option<String> {
    None
}

/// Files and images on the clipboard aren't read here.
pub fn clipboard_files() -> Option<crate::platform::ClipboardFiles> {
    None
}

/// The phone's allocator needs no tuning.
pub fn tune_allocator() {}
pub fn trim_heap() {}

/// Showing files for other apps over D-Bus is Linux-only (see `platform/linux/file_manager/`).
pub fn file_manager_service(_window_args: &[String]) -> Result<(), String> {
    Err("--file-manager-service is only available on Linux".into())
}

/// System notifications aren't sent on the phones yet (Android: NotificationManager through
/// JNI, a channel and POST_NOTIFICATIONS; iOS: UNUserNotificationCenter and the user's
/// permission).
pub fn notify(_title: &str, _body: &str) {}

/// Files live on the ssh host, so there are no local apps to open them with.
pub fn apps_for(_path: &Path) -> Vec<crate::platform::AppChoice> {
    Vec::new()
}

pub fn open_with(_app: &crate::platform::AppChoice, _path: &Path) {}

pub fn mime_type(_path: &Path) -> Option<String> {
    None
}

/// The phones take links from their own setup (`android/links.rs`, `ios/links.rs`).
pub fn listen_for_links() {}
