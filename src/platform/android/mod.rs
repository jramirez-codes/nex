//! Android backend: nex as a thin client. Nothing runs on the phone except the window; every
//! pane works on an ssh host (`LOCAL_SHELLS` is false). Android also sets up none of a unix
//! process's usual surroundings, so [`android_setup`] gives nex a `HOME` and a `TMPDIR` in the
//! app's private storage, and sends stdout and stderr to logcat (see `log.rs`). Links open in
//! the phone's browser through an intent (`browser.rs`). The window shows the home-screen
//! wallpaper behind it, blurred by Android 12+ (`backdrop.rs`).

mod backdrop;
mod browser;
mod clipboard;
mod downloads;
mod keyboard;
mod log;

use std::sync::OnceLock;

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
pub use clipboard::{clipboard_has_image, clipboard_image, clipboard_text, mirror_copies};
pub use downloads::downloads_dir;
pub use keyboard::{ask_mic, haptic, mic_allowed, soft_keyboard_visible, sync_soft_keyboard, typed_text};

use super::WindowDefaults;
pub use backdrop::{backdrop_blurred, set_backdrop};

/// The system Back button and back gesture, which arrive as `Key::BrowserBack` (winit maps
/// `KEYCODE_BACK` to it, and reports the key as handled, so Android never closes the app on
/// it): Back closes what Escape would, else goes back to the previous tab.
pub const SYSTEM_BACK: bool = true;

/// Full screen: no OS decorations, no window buttons, any size the screen is, and tabs
/// two and a half to a screen that swipe sideways.
pub const WINDOW: WindowDefaults = WindowDefaults {
    decorations: false,
    controls: false,
    titlebar_inset: 0.0,
    min_size: [0.0, 0.0],
    transparent: false,
    wallpaper: true,
    scroll_tabs: true,
};

/// Android's own fonts cover symbols, emoji and CJK.
pub const FALLBACK_FAMILIES: &[&str] = &["Droid Sans Mono", "Noto Sans Symbols", "Noto Sans Symbols 2", "Noto Color Emoji", "Noto Sans CJK JP"];

pub(super) const SANS_SERIF: &str = "Roboto";
pub(super) const MONOSPACE: &str = "Droid Sans Mono";
/// fontdb has no list of Android's font folders.
pub(super) const FONT_DIRS: &[&str] = &["/system/fonts", "/product/fonts"];

/// The activity, for the screen area the system bars leave free ([`content_rect_px`]).
static APP: OnceLock<winit::platform::android::activity::AndroidApp> = OnceLock::new();

/// Run once by `android_main`, before anything reads a path or spawns a thread of its own.
pub fn android_setup(app: &winit::platform::android::activity::AndroidApp) {
    log::to_logcat();
    let _ = APP.set(app.clone());
    keyboard::install();
    let Some(data) = app.internal_data_path() else {
        eprintln!("nex: Android gave the app no data folder; nothing will be saved");
        return;
    };
    let tmp = data.join("tmp");
    let _ = std::fs::create_dir_all(&tmp);
    // SAFETY: called first thing in `android_main`, while no other thread of nex reads the
    // environment (android-activity's own threads never touch these variables).
    unsafe {
        std::env::set_var("HOME", &data);
        std::env::set_var("TMPDIR", &tmp);
        std::env::set_var("XDG_CONFIG_HOME", data.join("config"));
        std::env::set_var("XDG_STATE_HOME", data.join("state"));
    }
}

/// The part of the window, in pixels, that the status bar, navigation bar and keyboard leave
/// free: `[left, top, right, bottom]`. The window itself covers the whole screen.
pub fn content_rect_px() -> Option<[f32; 4]> {
    let r = APP.get()?.content_rect();
    (r.right > r.left && r.bottom > r.top).then_some([r.left as f32, r.top as f32, r.right as f32, r.bottom as f32])
}

/// `nex://` links the phone opened nex with. A stub until `links.rs` reads them.
pub fn opened_links(_ctx: &egui::Context) -> Vec<String> {
    Vec::new()
}

/// Opening the mic is all it takes here: the permission was asked for by `ask_mic`.
pub fn prepare_mic() -> Result<(), super::MicRefused> {
    Ok(())
}

/// Where to let nex use the microphone, after the OS refused it.
pub const MIC_PERMISSION_HINT: &str = "Allow it in Settings → Apps → nex → Permissions → Microphone, then share again.";
