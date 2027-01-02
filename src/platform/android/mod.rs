//! Android backend: nex as a thin client. Nothing runs on the phone except the window; every
//! pane works on an ssh host (`LOCAL_SHELLS` is false). Android also sets up none of a unix
//! process's usual surroundings, so [`android_setup`] gives nex a `HOME` and a `TMPDIR` in the
//! app's private storage, and sends stdout and stderr to logcat (see `log.rs`). Links open in
//! the phone's browser through an intent (`browser.rs`). The window shows the home-screen
//! wallpaper behind it, blurred by Android 12+ (`backdrop.rs`). `nex://` links Android opens
//! nex with reach the app through `opened_links` (`links.rs`).

mod backdrop;
mod browser;
mod clipboard;
mod downloads;
mod keyboard;
mod links;
mod log;

use std::sync::Mutex;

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
pub use downloads::{DOWNLOADS_NAME, downloads_dir};
pub use keyboard::{ask_mic, haptic, mic_allowed, soft_keyboard_visible, sync_soft_keyboard, typed_text};
pub use links::opened_links;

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

/// The activity, for the screen area the system bars leave free ([`content_rect_px`]). The
/// newest one: Android may destroy the activity and make a new one in the same process (a
/// configuration change, or nex's window closed and opened again), and `android_main` then
/// runs again with it.
static APP: Mutex<Option<winit::platform::android::activity::AndroidApp>> = Mutex::new(None);

/// The running activity's app, if `android_main` has started.
pub(super) fn app() -> Option<winit::platform::android::activity::AndroidApp> {
    APP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The window's egui context, for Android's threads to wake a frame with: the newest one, as
/// a new activity brings a new window and context ([`APP`]).
pub(super) struct Waker(Mutex<Option<egui::Context>>);

impl Waker {
    pub(super) const fn new() -> Self {
        Waker(Mutex::new(None))
    }

    /// Remember `ctx`, the context of the frame being drawn.
    pub(super) fn set(&self, ctx: &egui::Context) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(ctx.clone());
    }

    /// Ask for a frame, if a frame has been drawn yet.
    pub(super) fn wake(&self) {
        if let Some(ctx) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            ctx.request_repaint();
        }
    }
}

/// Run by `android_main` each time it starts (once per activity), before anything reads a
/// path or spawns a thread of its own.
pub fn android_setup(app: &winit::platform::android::activity::AndroidApp) {
    log::to_logcat();
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = Some(app.clone());
    keyboard::install();
    links::install();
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
    let r = app()?.content_rect();
    (r.right > r.left && r.bottom > r.top).then_some([r.left as f32, r.top as f32, r.right as f32, r.bottom as f32])
}

/// Stop the screen from dimming and locking (`on`), or let it again.
pub fn keep_screen_on(on: bool) {
    use winit::platform::android::activity::WindowManagerFlags;
    let Some(app) = app() else { return };
    let (flag, none) = (WindowManagerFlags::KEEP_SCREEN_ON, WindowManagerFlags::empty());
    let (add, remove) = if on { (flag, none) } else { (none, flag) };
    app.set_window_flags(add, remove);
}

/// Opening the mic is all it takes here: the permission was asked for by `ask_mic`.
pub fn prepare_mic() -> Result<(), super::MicRefused> {
    Ok(())
}

/// Where to let nex use the microphone, after the OS refused it.
pub const MIC_PERMISSION_HINT: &str = "Allow it in Settings → Apps → nex → Permissions → Microphone, then share again.";
