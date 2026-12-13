//! `terminate:` on macOS. The Dock's Quit, a logout, a restart and a shutdown end the
//! application without a close request, and winit's application delegate has no
//! `applicationShouldTerminate:`, so nothing could hold them up. This adds that method to
//! winit's delegate class: the quit goes through the studio's own questions about unsaved
//! documents and print jobs, and the system waits for the answer (`NSTerminateLater`).
//! See ADR-0047.

// The Objective-C runtime has no safe way to add a method to another crate's class.
#![allow(unsafe_code)]

use std::sync::OnceLock;

use labely_studio::app::{SystemQuit, ask_system_quit};
use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};

/// Wakes the frame loop, which asks the questions.
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// `applicationShouldTerminate:`, as the Objective-C runtime calls it.
type ShouldTerminate = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize;

/// `NSApplicationTerminateReply` (`NSUInteger`) from `id self, SEL _cmd, NSApplication *`.
const SHOULD_TERMINATE_TYPES: &std::ffi::CStr = c"Q@:@";

extern "C-unwind" fn should_terminate(
    _this: &AnyObject,
    _cmd: Sel,
    _sender: *mut AnyObject,
) -> usize {
    let reply = match ask_system_quit() {
        SystemQuit::Now => NSApplicationTerminateReply::TerminateNow,
        SystemQuit::Later => {
            tracing::debug!("the system asks to quit; the user is asked first");
            if let Some(ctx) = CTX.get() {
                ctx.request_repaint();
            }
            NSApplicationTerminateReply::TerminateLater
        }
    };
    reply.0
}

/// Make the application ask the studio before it terminates. Call on the main thread, once
/// the application runs (winit has set its delegate by then).
pub fn install(ctx: &egui::Context) -> Result<(), &'static str> {
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    let delegate = app.delegate().ok_or("the application has no delegate")?;
    let object: &AnyObject = (*delegate).as_ref();
    let class = object.class();
    let sel = sel!(applicationShouldTerminate:);
    if class.instance_method(sel).is_some() {
        // A later winit may answer it itself; its answer is not ours to replace.
        return Err("the application delegate already answers applicationShouldTerminate:");
    }
    let _ = CTX.set(ctx.clone());
    let handler: ShouldTerminate = should_terminate;
    // SAFETY: `Imp` is the type-erased form of a method implementation; the runtime calls
    // it with the signature in `SHOULD_TERMINATE_TYPES`, which is `ShouldTerminate`'s:
    // the receiver, the selector and one object argument, returning an `NSUInteger`.
    let imp = unsafe { std::mem::transmute::<ShouldTerminate, Imp>(handler) };
    // SAFETY: the class is alive (the delegate is an instance of it), the selector and the
    // type encoding are valid, and the class had no such method, so none is replaced.
    // `applicationShouldTerminate:` is only sent on the main thread, where
    // `should_terminate` may run.
    let added = unsafe {
        objc2::ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel,
            imp,
            SHOULD_TERMINATE_TYPES.as_ptr(),
        )
    };
    if !added.as_bool() {
        return Err("applicationShouldTerminate: was not added to the application delegate");
    }
    Ok(())
}

/// Tell the application how the quit it waits for ended: it terminates, or it stays (and a
/// logout is cancelled). For [`labely_studio::LabelyApp::system_quit_reply`].
pub fn reply(goes_ahead: bool) {
    tracing::debug!("a quit the system asked for goes ahead: {goes_ahead}");
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(goes_ahead);
    }
}
