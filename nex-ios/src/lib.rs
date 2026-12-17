//! The nex iPhone app. The Xcode project's `main` (xcode/main.c) calls [`nex_ios_main`] on
//! the main thread, and the scene delegate (xcode/scene.m) hands over the links iOS opens the
//! app with through [`nex_ios_open_url`]; everything else is nex itself (`nex::ios_main`,
//! see `src/platform/ios/`).

/// iOS opened the app with the URL `url` (a NUL-terminated UTF-8 string, or null), from
/// `NexSceneDelegate` (xcode/scene.m) on the main thread.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn nex_ios_open_url(url: *const std::ffi::c_char) {
    if url.is_null() {
        return;
    }
    // SAFETY: scene.m passes `-[NSString UTF8String]`, valid for the length of this call.
    let url = unsafe { std::ffi::CStr::from_ptr(url) }.to_string_lossy();
    nex::ios_open_url(&url);
}

/// Run the app. UIKit takes over the main thread, so this never returns.
#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub extern "C" fn nex_ios_main() {
    nex::ios_main();
}
