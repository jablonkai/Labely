//! `labely://` links on macOS (ADR-0057). The system hands a link to the application as a
//! "get URL" Apple Event, and winit's application delegate does not answer it. This registers
//! a handler for the event in `applicationWillFinishLaunching`, as AppKit expects, so the link
//! that launches the studio arrives too; each link goes to [`labely_studio::share::queue_link`].

// The Objective-C runtime has no safe way to call these Foundation methods without
// pulling in the CoreServices bindings for the four-character codes.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char};
use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, class, define_class, msg_send, sel};

/// `kInternetEventClass` and `kAEGetURL`: both `'GURL'`.
const GURL: u32 = u32::from_be_bytes(*b"GURL");
/// `keyDirectObject`: `'----'`.
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

/// Wakes the frame loop, which opens the link.
static CTX: OnceLock<egui::Context> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "LabelyOpenUrlHandler"]
    struct Handler;

    impl Handler {
        /// `NSApplicationWillFinishLaunchingNotification`: register for the URL events.
        #[unsafe(method(willFinishLaunching:))]
        fn will_finish_launching(&self, _note: &AnyObject) {
            register(self);
        }

        /// `handleGetURLEvent:withReplyEvent:`
        #[unsafe(method(handleGetURLEvent:withReplyEvent:))]
        fn handle_get_url(&self, event: &AnyObject, _reply: &AnyObject) {
            if let Some(url) = url_of(event) {
                labely_studio::share::queue_link(url);
                if let Some(ctx) = CTX.get() {
                    ctx.request_repaint();
                }
            }
        }
    }
);

/// The URL string of a "get URL" event.
fn url_of(event: &AnyObject) -> Option<String> {
    // SAFETY: `event` is an `NSAppleEventDescriptor`; both methods exist on it and return an
    // object or nil, and `UTF8String` a NUL-terminated string that lives as long as `text`.
    unsafe {
        let param: Option<Retained<AnyObject>> =
            msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT];
        let text: Option<Retained<AnyObject>> = msg_send![&*param?, stringValue];
        let text = text?;
        let utf8: *const c_char = msg_send![&*text, UTF8String];
        (!utf8.is_null()).then(|| CStr::from_ptr(utf8).to_string_lossy().into_owned())
    }
}

/// Make `handler` the handler of "get URL" Apple Events.
fn register(handler: &Handler) {
    // SAFETY: `sharedAppleEventManager` returns the process's manager; the handler lives for
    // the rest of the process (it is leaked in `install`), and its selector takes the event
    // and the reply, as the manager calls it.
    unsafe {
        let manager: Retained<AnyObject> =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let _: () = msg_send![
            &*manager,
            setEventHandler: handler,
            andSelector: sel!(handleGetURLEvent:withReplyEvent:),
            forEventClass: GURL,
            andEventID: GURL
        ];
    }
}

/// Listen for links. Call on the main thread before the event loop starts, so the link that
/// launches the studio is not missed.
pub fn install() {
    // SAFETY: plain `alloc`/`init` of an `NSObject` subclass; the notification centre keeps
    // a weak reference to the observer, which is leaked so it lives as long as the process.
    unsafe {
        let handler: Retained<Handler> = msg_send![Handler::alloc(), init];
        let name: Retained<AnyObject> = msg_send![
            class!(NSString),
            stringWithUTF8String: c"NSApplicationWillFinishLaunchingNotification".as_ptr()
        ];
        let center: Retained<AnyObject> = msg_send![class!(NSNotificationCenter), defaultCenter];
        let nil: Option<&AnyObject> = None;
        let _: () = msg_send![
            &*center,
            addObserver: &*handler,
            selector: sel!(willFinishLaunching:),
            name: &*name,
            object: nil
        ];
        // Also now, in case the application has already finished launching.
        register(&handler);
        std::mem::forget(handler);
    }
}

/// Wake the frame loop for links that arrive from now on.
pub fn set_context(ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
}
