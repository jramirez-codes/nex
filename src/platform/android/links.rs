//! `nex://` links Android opened nex with. The activity is `NexActivity`
//! (`nex-android/java/NexActivity.java`, a `NativeActivity` that `nex-android/build-apk.sh`
//! adds to the APK), whose `onNewIntent` keeps the new intent (`setIntent`) and hands it to
//! [`new_intent`] here. Every other decision is made here: at start the activity's own intent
//! is read ([`install`]), and each intent is turned into a link, or dropped, by
//! [`crate::link::link_in_launch`] (a reopen from recents never opens one). Every link taken or
//! dropped is logged, with why (`adb logcat -s nex`). The links wait in a queue that
//! [`opened_links`] hands to the app's next frame.

use std::ffi::c_void;
use std::sync::Mutex;

use jni::objects::{JClass, JObject, JString};
use jni::{JNIEnv, NativeMethod};

use super::clipboard::{optional_string, with_context};
use super::keyboard::activity;

/// `Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY`: reopened from the recent apps.
const FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY: i32 = 0x0010_0000;
/// `Intent.ACTION_VIEW`.
const ACTION_VIEW: &str = "android.intent.action.VIEW";

/// Links opened since the app last asked, in order.
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Woken when a link arrives, so a frame reads it.
static CTX: super::Waker = super::Waker::new();

/// `NexActivity.newIntent`: Android handed the running activity `intent` (a link tapped while
/// nex runs). Called on Android's UI thread.
extern "system" fn new_intent(mut env: JNIEnv, _class: JClass, intent: JObject) {
    take(&mut env, &intent, "new intent");
    CTX.wake();
}

/// Queue the link `intent` carries, if it carries one; log what became of it (`when`: where it
/// came from).
fn take(env: &mut JNIEnv, intent: &JObject, when: &str) {
    let read = read_intent(env, intent);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    let Ok((view, data, from_history)) = read else {
        eprintln!("nex: links: {when}: couldn't read the intent");
        return;
    };
    match crate::link::link_in_launch(view, data.as_deref(), from_history) {
        Ok(link) => {
            eprintln!("nex: links: {when}: opening {link}");
            if let Ok(mut queue) = OPENED.lock() {
                queue.push(link.to_string());
            }
        }
        Err(why) => eprintln!("nex: links: {when}: no link: {why}"),
    }
}

/// Whether `intent` is a VIEW, its data URI, and whether it reopens nex from recents.
fn read_intent(env: &mut JNIEnv, intent: &JObject) -> jni::errors::Result<(bool, Option<String>, bool)> {
    if intent.is_null() {
        return Ok((false, None, false));
    }
    let action = JString::from(env.call_method(intent, "getAction", "()Ljava/lang/String;", &[])?.l()?);
    let view = optional_string(env, &action)?.as_deref() == Some(ACTION_VIEW);
    let data = JString::from(env.call_method(intent, "getDataString", "()Ljava/lang/String;", &[])?.l()?);
    let data = optional_string(env, &data)?;
    let flags = env.call_method(intent, "getFlags", "()I", &[])?.i()?;
    Ok((view, data, flags & FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0))
}

/// Hook up `NexActivity.newIntent` and take the link nex was started with, if any. Run once
/// at start. An activity that isn't `NexActivity` (an APK built without `build-apk.sh`) only
/// opens the link it was started with, and says so on logcat.
pub fn install() {
    let Some(activity) = activity() else {
        return eprintln!("nex: links: no activity to read the start intent from or to hand nex new links");
    };
    let done = with_context(|env, _app| {
        let class = env.get_object_class(&activity)?;
        let method = NativeMethod { name: "newIntent".into(), sig: "(Landroid/content/Intent;)V".into(), fn_ptr: new_intent as *mut c_void };
        if env.register_native_methods(&class, &[method]).is_err() {
            let _ = env.exception_clear();
            eprintln!(
                "nex: links: the activity isn't NexActivity (an APK not built by nex-android/build-apk.sh?): only a link nex starts with opens"
            );
        }
        let intent = env.call_method(&activity, "getIntent", "()Landroid/content/Intent;", &[])?.l()?;
        take(env, &intent, "start");
        Ok(())
    });
    if done.is_none() {
        eprintln!("nex: links: couldn't read the intent nex started with");
    }
}

/// The links nex was opened with since the last call, oldest first. Remembers `ctx` to wake
/// a frame when a later one arrives.
pub fn opened_links(ctx: &egui::Context) -> Vec<String> {
    CTX.set(ctx);
    OPENED.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
}
