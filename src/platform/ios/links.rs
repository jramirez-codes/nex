//! `nex://` links iOS opened nex with. `Info.plist` claims the `nex` scheme
//! (`CFBundleURLTypes`), and iOS hands a tapped link to the app's scene: at launch in the
//! scene's connection options, else in `scene:openURLContexts:` (`nex-ios/xcode/scene.m`,
//! `NexSceneDelegate`). Both call `nex_ios_open_url` (`nex-ios/src/lib.rs`), which lands in
//! [`open_url`] here. Each URL is kept, or dropped, by [`crate::link::link_in_launch`], with
//! why logged, and the links wait in a queue that [`opened_links`] hands to the next frame.

use std::sync::Mutex;

/// Links opened since the app last asked, in order.
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// iOS opened nex with `url`. Main thread, from the scene delegate.
pub fn open_url(url: &str) {
    match crate::link::link_in_launch(true, Some(url), false) {
        Ok(link) => {
            eprintln!("nex: links: opening {link}");
            if let Ok(mut queue) = OPENED.lock() {
                queue.push(link.to_owned());
            }
            super::screen::wake();
        }
        Err(why) => eprintln!("nex: links: no link: {why}"),
    }
}

/// The links nex was opened with since the last call, oldest first. Remembers `ctx` to wake
/// a frame when a later one arrives.
pub fn opened_links(ctx: &egui::Context) -> Vec<String> {
    super::screen::remember(ctx);
    OPENED.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
}
