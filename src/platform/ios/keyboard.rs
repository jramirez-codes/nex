//! The on-screen keyboard. winit's view takes the keyboard's typing through `UIKeyInput`
//! alone, and iOS only repeats a held delete key for full text views, so deleting meant
//! tapping once per character. As on Android (`android/java/NexInput.java`), nex puts a view
//! of its own in front of the keyboard: [`NexInput`], a hidden `UITextView` that becomes first
//! responder while nex wants the keyboard. What it types comes back through [`typed_text`].
//!
//! The view keeps what's typed into it, so the keyboard can edit it as in any text field:
//! a swiped word is deleted whole, and the keyboard's own state stays right. After each edit,
//! nex sends the change as Backspaces and typing ([`edit_between`]). With nothing typed
//! (after Return, or before anything), delete goes straight through, so holding it keeps
//! deleting what's already in the terminal.
//!
//! A paste (`Cmd+V` on a hardware keyboard, or the system's paste gesture) reaches the view's
//! `paste:`: text goes to the terminal as a paste, and an image wins over text, as on desktops,
//! going the way a paste key does on them (`platform::paste_key_pressed`): it's uploaded to
//! the pane's host.

use std::cell::{OnceCell, RefCell};
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSInteger, NSObject, NSPoint, NSRect, NSSize, NSString};
use objc2_ui_kit::{UIColor, UIResponder, UIScrollView, UITextView, UIView};

use crate::platform::{Typed, edit_between};

/// Typed or deleted since nex last asked, in order.
static TYPED: Mutex<Vec<Typed>> = Mutex::new(Vec::new());

/// The view's text is started over past this many characters, once nothing is being composed.
const KEEP: usize = 200;

thread_local! {
    /// The input view, once winit's window is open (main thread only).
    static INPUT: OnceCell<Retained<NexInput>> = const { OnceCell::new() };
}

fn push(typed: Typed) {
    if let Ok(mut q) = TYPED.lock() {
        q.push(typed);
    }
    super::screen::wake();
}

/// [`NexInput`]'s state.
#[derive(Default)]
struct Ivars {
    /// The view's text as nex last sent it.
    sent: RefCell<String>,
}

define_class!(
    // SAFETY: UITextView has no subclassing requirements beyond calling super's initializer,
    // and NexInput doesn't implement Drop.
    #[unsafe(super(UITextView, UIScrollView, UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NexInput"]
    #[ivars = Ivars]
    struct NexInput;

    impl NexInput {
        /// The keyboard typed `text` (a key, a swiped word, a paste).
        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            let s = text.to_string();
            if s == "\n" || s == "\r" {
                self.sync();
                push(Typed::Enter);
                self.start_over();
                return;
            }
            if s.chars().count() > 1 && s.contains('\n') {
                self.sync();
                push(Typed::Paste(s));
                self.start_over();
                return;
            }
            // SAFETY: UITextView's own `insertText:`, with the argument we were given.
            let () = unsafe { msg_send![super(self), insertText: text] };
            self.sync();
        }

        /// Delete: called again and again while the key is held.
        #[unsafe(method(deleteBackward))]
        fn delete_backward(&self) {
            if self.text_now().is_empty() {
                push(Typed::Text { delete: 1, text: String::new() });
                return;
            }
            // SAFETY: UITextView's own `deleteBackward`.
            let () = unsafe { msg_send![super(self), deleteBackward] };
            self.sync();
        }

        /// A paste: the clipboard's text as a paste, or its image to upload (see the top).
        #[unsafe(method(paste:))]
        fn paste(&self, _sender: Option<&AnyObject>) {
            self.sync();
            if super::clipboard::clipboard_has_image() {
                crate::platform::paste_key_pressed(false);
                super::screen::wake();
            } else if let Some(text) = super::clipboard::clipboard_text() {
                push(Typed::Paste(text));
            }
            self.start_over();
        }

        /// Paste is offered whenever the clipboard holds text or an image; the rest is up to
        /// UITextView.
        #[unsafe(method(canPerformAction:withSender:))]
        fn can_perform_action(&self, action: objc2::runtime::Sel, sender: Option<&AnyObject>) -> bool {
            if action == objc2::sel!(paste:) {
                super::clipboard::clipboard_has_image() || super::clipboard::clipboard_has_text()
            } else {
                // SAFETY: UITextView's own `canPerformAction:withSender:`, with our arguments.
                unsafe { msg_send![super(self), canPerformAction: action, withSender: sender] }
            }
        }

        /// Always something to delete, so the keyboard keeps repeating delete on an empty view.
        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
            true
        }

        /// The view is its own delegate: any edit the keyboard made some other way (a swiped
        /// word deleted whole, a word replaced) is sent from here.
        #[unsafe(method(textViewDidChange:))]
        fn text_view_did_change(&self, _view: &UITextView) {
            self.sync();
        }
    }

    unsafe impl NSObjectProtocol for NexInput {}
);

impl NexInput {
    fn text_now(&self) -> String {
        // SAFETY: UITextView's `text`, never nil.
        let text: Retained<NSString> = unsafe { msg_send![self, text] };
        text.to_string()
    }

    /// Send what changed since the last call, as Backspaces and typing.
    fn sync(&self) {
        let now = self.text_now();
        let mut sent = self.ivars().sent.borrow_mut();
        let (delete, text) = edit_between(&sent, &now);
        if delete > 0 || !text.is_empty() {
            push(Typed::Text { delete, text });
        }
        *sent = now;
        let long = sent.chars().count() > KEEP;
        drop(sent);
        if long && !self.composing() {
            self.start_over();
        }
    }

    /// Whether the keyboard has a word marked as still being composed (some languages' input).
    fn composing(&self) -> bool {
        // SAFETY: UITextInput's `markedTextRange`, nil when nothing is marked.
        let marked: Option<Retained<AnyObject>> = unsafe { msg_send![self, markedTextRange] };
        marked.is_some()
    }

    /// Empty the view (after Return, a paste, or when it's grown long), sending nothing.
    fn start_over(&self) {
        // SAFETY: UITextView's `setText:`; setting it in code tells the delegate nothing.
        let () = unsafe { msg_send![self, setText: &*NSString::from_str("")] };
        self.ivars().sent.borrow_mut().clear();
    }
}

impl NexInput {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: UITextView's designated initializer for a frame.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let clear = UIColor::clearColor();
        this.setBackgroundColor(Some(&clear));
        this.setAlpha(0.02);
        // SAFETY: plain UITextView / UIView setters on a new view. The trait values below are
        // the enums' "no" / "none" cases (and the dark keyboard).
        unsafe {
            let _: () = msg_send![&*this, setDelegate: &*this];
            let _: () = msg_send![&*this, setTextColor: &*clear];
            let _: () = msg_send![&*this, setTintColor: &*clear];
            let _: () = msg_send![&*this, setScrollEnabled: false];
        }
        set_trait(&this, objc2::sel!(setAutocapitalizationType:), 0);
        set_trait(&this, objc2::sel!(setAutocorrectionType:), 1);
        set_trait(&this, objc2::sel!(setSpellCheckingType:), 1);
        set_trait(&this, objc2::sel!(setSmartQuotesType:), 1);
        set_trait(&this, objc2::sel!(setSmartDashesType:), 1);
        set_trait(&this, objc2::sel!(setSmartInsertDeleteType:), 1);
        set_trait(&this, objc2::sel!(setKeyboardAppearance:), 1);
        // iOS 17's inline predictions would type ahead of the shell.
        set_trait(&this, objc2::sel!(setInlinePredictionType:), 1);
        this
    }
}

/// Set one of the view's `UITextInputTraits` (`sel`, taking an enum) to `value`, if it takes
/// it. Sent through `objc_msgSend` itself: since iOS 27 UITextView answers these setters by
/// forwarding them rather than as methods of its own, and `msg_send!` refuses a selector the
/// class has no method for in debug builds (a panic at launch).
fn set_trait(view: &NexInput, sel: objc2::runtime::Sel, value: NSInteger) {
    if !view.respondsToSelector(sel) {
        return;
    }
    type Setter = unsafe extern "C-unwind" fn(*const NexInput, objc2::runtime::Sel, NSInteger);
    // SAFETY: objc_msgSend called with the signature of a setter taking an NSInteger enum,
    // which `sel` is (checked to be answered above).
    unsafe {
        let send: Setter = std::mem::transmute(objc2::ffi::objc_msgSend as unsafe extern "C-unwind" fn());
        send(view, sel, value);
    }
}

/// The input view, made and put in winit's window the first time it's needed.
fn input(mtm: MainThreadMarker) -> Option<Retained<NexInput>> {
    INPUT.with(|cell| {
        if let Some(input) = cell.get() {
            return Some(input.clone());
        }
        let window = super::screen::winit_window(mtm)?;
        let input = NexInput::new(mtm);
        window.addSubview(&input);
        Some(cell.get_or_init(|| input).clone())
    })
}

/// Text the on-screen keyboard typed or deleted since the last call, oldest first.
pub fn typed_text() -> Vec<Typed> {
    TYPED.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// Keep the input view first responder (so the keyboard is up and types into it) while this
/// frame says where text goes (egui's IME output), and let it go when nothing does. Called at
/// the end of every frame. egui-winit hands winit's own view first responder when the
/// keyboard is first wanted; the next frame takes it back.
pub fn sync_soft_keyboard(ctx: &egui::Context) {
    super::screen::remember(ctx);
    let Some(mtm) = MainThreadMarker::new() else { return };
    let want = ctx.output(|o| o.ime.is_some());
    let Some(input) = input(mtm) else { return };
    let focused = input.isFirstResponder();
    if want && !focused {
        input.becomeFirstResponder();
        // egui-winit may take it for winit's view right after this frame; check again.
        ctx.request_repaint();
    } else if !want && focused {
        input.resignFirstResponder();
        // The next time the keyboard comes up, it starts on an empty line.
        input.start_over();
    }
}
