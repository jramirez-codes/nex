//! Stops a plain `cargo apk build` (or `cargo apk run`) for Android: its APK names
//! `NexActivity` as the activity but lacks the class, so it would crash at launch.
//! `build-apk.sh` builds the APK and then adds the class; it sets `NEX_APK_BUILD`.

fn main() {
    println!("cargo:rerun-if-env-changed=NEX_APK_BUILD");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") && std::env::var_os("NEX_APK_BUILD").is_none() {
        eprintln!(
            "error: build the Android app with nex-android/build-apk.sh, not `cargo apk build`/`cargo apk run`: \
             it adds NexActivity to the APK, without which the app crashes at launch (see nex-android/README.md)"
        );
        std::process::exit(1);
    }
}
