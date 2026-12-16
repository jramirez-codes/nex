//! The see-through window over the home-screen wallpaper (`background-style = wallpaper`), and
//! the OS's blur behind it. The theme shows the wallpaper (`nex-android/res/values/styles.xml`);
//! `java/NexBackdrop.java` gives the window alpha and, on Android 12+, turns on blur-behind
//! while the system allows cross-window blur (battery saver turns it off).
//!
//! The GL side needs nothing: eframe 0.33.3 (`glow_integration.rs`) asks for an EGL config
//! `with_transparency`, which filters nothing on Android, but glutin's default template already
//! wants 8 bits of alpha. When the format change replaces the surface, eframe recreates it as
//! it does on a resume.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use jni::objects::{GlobalRef, JClass, JValue};
use jni::{JNIEnv, NativeMethod};

use super::clipboard::with_context;
use super::keyboard::{activity, load_class};

const CLASS: &str = "io.github.jramirez_codes.nex.NexBackdrop";

/// `NexBackdrop`, once loaded and hooked up; `None` if that failed.
static BACKDROP_CLASS: OnceLock<Option<GlobalRef>> = OnceLock::new();
/// Woken when the blur comes or goes.
static CTX: OnceLock<egui::Context> = OnceLock::new();
static BLURRED: AtomicBool = AtomicBool::new(false);

/// `NexBackdrop.blurChanged`. Called on Android's UI thread.
extern "system" fn blur_changed(_env: JNIEnv, _class: JClass, blurred: jni::sys::jboolean) {
    let blurred = blurred != 0;
    if BLURRED.swap(blurred, Ordering::Relaxed) != blurred
        && let Some(ctx) = CTX.get()
    {
        ctx.request_repaint();
    }
}

fn load() -> Option<GlobalRef> {
    with_context(|env, _app| {
        let class = load_class(env, CLASS)?;
        let method = NativeMethod { name: "blurChanged".into(), sig: "(Z)V".into(), fn_ptr: blur_changed as *mut c_void };
        env.register_native_methods(&class, &[method])?;
        env.new_global_ref(&class)
    })
}

/// Asks the OS to blur what is behind the window (`on`), or to stop. Called when the window
/// first draws and whenever `background-style` changes.
pub fn set_backdrop(ctx: &egui::Context, _frame: &eframe::Frame, on: bool) {
    let _ = CTX.get_or_init(|| ctx.clone());
    let class = BACKDROP_CLASS.get_or_init(|| {
        let class = load();
        if class.is_none() {
            eprintln!("nex: couldn't load the backdrop's class; the wallpaper won't show");
        }
        class
    });
    let (Some(class), Some(activity)) = (class, activity()) else { return };
    let set = with_context(|env, _app| {
        let class: &JClass = class.as_obj().into();
        env.call_static_method(class, "set", "(Landroid/app/Activity;Z)V", &[JValue::Object(&activity), JValue::Bool(on.into())])?;
        Ok(())
    });
    if set.is_none() {
        eprintln!("nex: couldn't set up the window's backdrop");
    }
}

/// Whether the OS blurs what is behind the window right now. Read every frame, as it can
/// change while nex runs.
pub fn backdrop_blurred(_ctx: &egui::Context) -> bool {
    BLURRED.load(Ordering::Relaxed)
}
