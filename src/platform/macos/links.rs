//! `nex://` links macOS opens nex with: a tap on one in a browser, a chat or a notification,
//! or `open nex://agent/devbox/81ed8fb6` in a shell. nex.app's `Info.plist` claims the `nex`
//! scheme (`CFBundleURLTypes`), and macOS then sends the running app (starting it first if it
//! isn't running) a "get URL" Apple Event. [`listen_for_links`] installs a handler for it,
//! which queues the link for the app's next frame through the desktop link queue
//! (`stubs/desktop.rs`, `opened_links`), as `--link-feed` does.
//!
//! AppKit installs Apple Event handlers of its own while the app finishes launching, so ours
//! goes in at `NSApplicationWillFinishLaunchingNotification`: after AppKit's, and before the
//! event that started the app (a link tapped while nex wasn't running) is handed out.

use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{AllocAnyThread, define_class, msg_send, sel};
use objc2_app_kit::NSApplicationWillFinishLaunchingNotification;
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSObject};

/// `kInternetEventClass` and `kAEGetURL`, both `'GURL'`.
const GET_URL: u32 = u32::from_be_bytes(*b"GURL");
/// `keyDirectObject`, `'----'`: the event's URL.
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and LinkHandler doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "NexLinkHandler"]
    struct LinkHandler;

    impl LinkHandler {
        /// The app is about to finish launching: take "get URL" events from here on.
        #[unsafe(method(willFinishLaunching:))]
        fn will_finish_launching(&self, _note: &NSNotification) {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            // SAFETY: `self` lives for the rest of the process (HANDLER), and the selector is
            // the method below, taking the two descriptors AppKit passes.
            // (Called by hand: objc2-foundation only has it with objc2-core-services.)
            unsafe {
                let _: () = msg_send![
                    &*manager,
                    setEventHandler: self,
                    andSelector: sel!(handleGetURL:withReply:),
                    forEventClass: GET_URL,
                    andEventID: GET_URL
                ];
            };
        }

        /// A "get URL" event: queue its URL if it's a `nex:` link.
        #[unsafe(method(handleGetURL:withReply:))]
        fn handle_get_url(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            // SAFETY: `paramDescriptorForKeyword:` takes an `AEKeyword` (a u32) and returns a
            // descriptor or nil.
            let param: Option<Retained<NSAppleEventDescriptor>> = unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
            let url = param.and_then(|d| d.stringValue()).map(|s| s.to_string());
            match crate::link::link_in_launch(true, url.as_deref(), false) {
                Ok(link) => {
                    eprintln!("nex: links: opening {link}");
                    crate::platform::stubs::desktop::queue_link(link.to_owned());
                }
                Err(why) => eprintln!("nex: links: no link: {why}"),
            }
        }
    }

    unsafe impl NSObjectProtocol for LinkHandler {}
);

thread_local! {
    /// The handler, kept for the life of the process (AppKit doesn't retain it).
    static HANDLER: OnceCell<Retained<LinkHandler>> = const { OnceCell::new() };
}

/// Start taking the `nex://` links macOS opens nex with. Run once, on the main thread, before
/// the event loop starts.
pub fn listen_for_links() {
    HANDLER.with(|cell| {
        if cell.get().is_some() {
            return;
        }
        let handler: Retained<LinkHandler> = {
            let this = LinkHandler::alloc().set_ivars(());
            // SAFETY: NSObject's `init`.
            unsafe { msg_send![super(this), init] }
        };
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the selector is LinkHandler's `willFinishLaunching:`, which takes the
        // notification; the handler outlives the observation (HANDLER).
        unsafe {
            center.addObserver_selector_name_object(
                &handler,
                sel!(willFinishLaunching:),
                Some(NSApplicationWillFinishLaunchingNotification),
                None::<&AnyObject>,
            )
        };
        let _ = cell.set(handler);
    });
}
