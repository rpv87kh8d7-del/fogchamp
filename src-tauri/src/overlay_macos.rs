//! The overlay window on macOS. Tauri's own `always on top` is not enough there:
//! a game in fullscreen has a Space of its own or covers the whole display, and
//! a normal window of another app never shows on it. So the window may join
//! every Space, sits at a high level, and the app counts as an accessory (no
//! Dock icon) while a game is on. A user's log showed that this can still leave
//! it behind the game, so `check` tries more, one `STEP` at a time, until macOS
//! says that the window is on screen.
//!
//! The TAB key can only be read with the Accessibility permission. macOS ties
//! that to one exact build, so after an update the switch may look on in System
//! Settings while the app has no access.

use objc2::runtime::AnyObject;
use objc2::ClassType;
use objc2_app_kit::{NSPanel, NSWindow, NSWindowCollectionBehavior, NSWindowOcclusionState, NSWindowStyleMask};
use std::sync::atomic::{AtomicU8, Ordering};
use tauri::{ActivationPolicy, AppHandle, Manager};

/// NSScreenSaverWindowLevel.
const LEVEL: isize = 1000;

/// What `check` has tried; it stays for the next game.
/// 0: as a game starts; 1: above a captured display; 2: as a panel; 3: gave up.
static STEP: AtomicU8 = AtomicU8::new(0);

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

/// Whether the app may read the keyboard while another app is in front. Never
/// prompts, and notices at once when the user allows it.
pub fn keyboard_allowed() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Runs `f` with the overlay's window on the main thread, as AppKit wants.
fn with_window(app: &AppHandle, f: impl FnOnce(&NSWindow) + Send + 'static) {
    let Some(window) = app.get_webview_window("overlay") else { return };
    let _ = app.run_on_main_thread(move || {
        let Ok(ptr) = window.ns_window() else { return };
        if ptr.is_null() {
            return;
        }
        // Safety: Tauri's own window, alive as long as `window` is.
        f(unsafe { &*(ptr as *const NSWindow) });
    });
}

/// A game starts or is over.
pub fn game(app: &AppHandle, on: bool) {
    let policy = if on { ActivationPolicy::Accessory } else { ActivationPolicy::Regular };
    if let Err(e) = app.set_activation_policy(policy) {
        log::warn!("Overlay: could not change the activation policy: {e}");
    }
    if on {
        // Given up on: the player may have changed the display mode since.
        let _ = STEP.compare_exchange(3, 2, Ordering::Relaxed, Ordering::Relaxed);
        with_window(app, |w| {
            join_spaces(w);
            if STEP.load(Ordering::Relaxed) == 0 {
                w.setLevel(LEVEL);
            }
        });
    }
}

fn join_spaces(w: &NSWindow) {
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
}

/// Shows it without making it the key window, so the game keeps the keyboard.
pub fn set_visible(app: &AppHandle, visible: bool) {
    with_window(app, move |w| {
        if visible {
            w.orderFrontRegardless();
        } else {
            w.orderOut(None);
        }
    });
}

/// A CoreGraphics function by name: looked up while running, so one that Apple
/// removes cannot stop the app from building or starting.
fn core_graphics(name: &std::ffi::CStr) -> Option<*mut libc::c_void> {
    let f = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    (!f.is_null()).then_some(f)
}

/// The level of the shield macOS puts up when a game captures the display.
fn shield_level() -> isize {
    core_graphics(c"CGShieldingWindowLevel").map_or(2_147_483_628, |f| {
        let f: extern "C" fn() -> i32 = unsafe { std::mem::transmute(f) };
        f() as isize
    })
}

/// Whether an app has the main display to itself, the old kind of fullscreen.
fn display_captured() -> Option<bool> {
    let main: extern "C" fn() -> u32 = unsafe { std::mem::transmute(core_graphics(c"CGMainDisplayID")?) };
    let captured: extern "C" fn(u32) -> i32 = unsafe { std::mem::transmute(core_graphics(c"CGDisplayIsCaptured")?) };
    Some(captured(main()) != 0)
}

/// Makes the window a panel that never activates the app. macOS lets those
/// float over another app's fullscreen Space. NSPanel is what AppKit has for
/// this, but Tauri only makes plain windows, so its class is changed, as the
/// tauri-nspanel plugin does. False when that would not be safe.
fn make_panel(w: &NSWindow) -> bool {
    let object: &AnyObject = w.as_ref();
    let now = object.class();
    // Not while something observes the window (its class is a stand-in then),
    // and never to a class that needs more room than the window has.
    if now.name().to_bytes().starts_with(b"NSKVONotifying") || NSPanel::class().instance_size() > now.instance_size() {
        log::warn!("Overlay: cannot become a panel ({:?}, {} and {} bytes)", now.name(), now.instance_size(), NSPanel::class().instance_size());
        return false;
    }
    unsafe {
        objc2::ffi::object_setClass(object as *const AnyObject as *mut AnyObject, NSPanel::class());
    }
    w.setStyleMask(w.styleMask() | NSWindowStyleMask::NonactivatingPanel);
    w.setHidesOnDeactivate(false);
    true
}

/// Called while the overlay should be on screen, some time after it was shown
/// or after the last call. Logs whether it is, and tries the next step if not.
/// `done` is set when there is nothing left to do this game.
pub fn check(app: &AppHandle, done: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    with_window(app, move |w| {
        let step = STEP.load(Ordering::Relaxed);
        let seen = w.occlusionState().contains(NSWindowOcclusionState::Visible);
        let here = w.isOnActiveSpace();
        log::info!(
            "Overlay {} (step {step}, level {}, this Space: {here}, display captured: {:?}, visible: {})",
            if seen && here { "on screen" } else { "covered" },
            w.level(),
            display_captured(),
            w.isVisible(),
        );
        if (seen && here) || step >= 3 {
            done.store(true, Ordering::Relaxed);
            return;
        }
        if step == 1 && !make_panel(w) {
            STEP.store(3, Ordering::Relaxed);
            return;
        }
        STEP.store(step + 1, Ordering::Relaxed);
        w.setLevel(shield_level() + 1);
        join_spaces(w);
        w.orderOut(None);
        w.orderFrontRegardless();
    });
}
