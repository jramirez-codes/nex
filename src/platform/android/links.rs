//! `nex://` links Android opened nex with. `java/NexLinks.java` reads the activity's intent at
//! start and, while nex runs, the task's base intent whenever the activity resumes or its window
//! regains focus (NativeActivity ignores `onNewIntent`). Each link arrives in [`opened`] on a
//! thread of Android's, is queued, and [`opened_links`] hands the queue to the app's next frame.
//! The same link tapped twice in a row while nex runs only opens the first time.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use jni::objects::{JClass, JString, JValue};
use jni::{JNIEnv, NativeMethod};

use super::clipboard::with_context;
use super::keyboard::{activity, load_class};

const CLASS: &str = "io.github.jramirez_codes.nex.NexLinks";

/// Links opened since the app last asked, in order.
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Woken when a link arrives, so a frame reads it.
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// `NexLinks.opened`: nex was opened with the link `uri`.
extern "system" fn opened(mut env: JNIEnv, _class: JClass, uri: JString) {
    let Ok(uri) = env.get_string(&uri) else { return };
    if let Ok(mut queue) = OPENED.lock() {
        queue.push(uri.into());
    }
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

/// Load `NexLinks` from the built-in dex, hook up its native method and start it watching.
/// Run once at start, after `keyboard::install`; on failure links just don't open.
pub fn install() {
    let Some(activity) = activity() else { return };
    let done = with_context(|env, _app| {
        let class = load_class(env, CLASS)?;
        let method = NativeMethod { name: "opened".into(), sig: "(Ljava/lang/String;)V".into(), fn_ptr: opened as *mut c_void };
        env.register_native_methods(&class, &[method])?;
        env.call_static_method(&class, "install", "(Landroid/app/Activity;)V", &[JValue::Object(&activity)])?;
        Ok(())
    });
    if done.is_none() {
        eprintln!("nex: couldn't load the links class; nex:// links won't open");
    }
}

/// The links nex was opened with since the last call, oldest first. Remembers `ctx` to wake
/// a frame when a later one arrives.
pub fn opened_links(ctx: &egui::Context) -> Vec<String> {
    let _ = CTX.get_or_init(|| ctx.clone());
    OPENED.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
}
