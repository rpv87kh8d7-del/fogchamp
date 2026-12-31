//! The overlay window on macOS. Tauri's own `always on top` is not enough there:
//! League's fullscreen captures the whole display, and macOS puts a shield over
//! every other window. So the window sits just above that shield, may join every
//! Space, and the app counts as an accessory (no Dock icon) while a game is on.
//! Confirmed by a user's log: level 1000 was covered, this one is on screen.
//!
//! The TAB key can only be read with the Accessibility permission. macOS ties
//! that to the app's signature: with one that changes, the switch may look on in
//! System Settings while the app has no access.

use crate::overlay_place::Rect;
use objc2_app_kit::{NSApplication, NSWindow, NSWindowCollectionBehavior, NSWindowOcclusionState};
use objc2_core_foundation::{CFDictionary, CFString, CGRect};
use objc2_core_graphics::{kCGWindowBounds, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use tauri::{ActivationPolicy, AppHandle, Manager};

/// How often `check` found the window covered this game.
static COVERED: AtomicU8 = AtomicU8::new(0);

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

/// Whether the app may read the keyboard while another app is in front. Never
/// prompts, and notices at once when the user allows it.
pub fn keyboard_allowed() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Runs `f` with one of the app's windows. Main thread only, as AppKit wants.
fn with_window_now<R>(app: &AppHandle, label: &str, f: impl FnOnce(&NSWindow) -> R) -> Option<R> {
    let window = app.get_webview_window(label)?;
    let ptr = window.ns_window().ok().filter(|p| !p.is_null())?;
    // Safety: Tauri's own window, alive as long as `window` is.
    Some(f(unsafe { &*(ptr as *const NSWindow) }))
}

/// Runs `f` with the overlay's window on the main thread.
fn with_window(app: &AppHandle, f: impl FnOnce(&NSWindow) + Send + 'static) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        with_window_now(&handle, "overlay", f);
    });
}

/// A game starts or is over. As an accessory the app has no Dock icon, so the
/// menu bar gets one meanwhile.
///
/// macOS hides an app's windows when it turns into an accessory, unless they
/// say they cannot be hidden: the app looked closed while the overlay and the
/// recording went on. That holds during the game, and `keep_main` looks after.
pub fn game(app: &AppHandle, on: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let app = handle;
        if on {
            COVERED.store(0, Ordering::Relaxed);
        }
        let open = with_window_now(&app, "main", |w| {
            if on {
                w.setCanHide(false);
            }
            w.isVisible()
        }).unwrap_or(false);
        MAIN_OPEN.store(open || (!on && MAIN_OPEN.load(Ordering::Relaxed)), Ordering::Relaxed);
        with_window_now(&app, "overlay", |w| {
            w.setCanHide(false);
            if on {
                raise(w);
            }
        });
        let policy = if on { ActivationPolicy::Accessory } else { ActivationPolicy::Regular };
        if let Err(e) = app.set_activation_policy(policy) {
            log::warn!("Overlay: could not change the activation policy: {e}");
        }
        crate::tray::set_visible(&app, on);
        if !on {
            with_window_now(&app, "main", |w| w.setCanHide(true));
        }
        log::info!("Game {}: main window open: {open}", if on { "on" } else { "over" });
    });
    // The switch works a moment later.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for ms in [500, 1500] {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            keep_main(&app);
        }
    });
}

/// Whether the main window was open when the game started or ended.
static MAIN_OPEN: AtomicBool = AtomicBool::new(false);

/// The user closed the main window: do not bring it back.
pub fn main_closed() {
    MAIN_OPEN.store(false, Ordering::Relaxed);
}

/// Brings the main window back if the switch took it away. It stays behind the
/// window in use, and the game keeps the keyboard.
fn keep_main(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(mtm) = objc2::MainThreadMarker::new() else { return };
        if !MAIN_OPEN.load(Ordering::Relaxed) {
            return;
        }
        with_window_now(&handle, "main", |w| {
            let ns_app = NSApplication::sharedApplication(mtm);
            if w.isMiniaturized() || (w.isVisible() && !ns_app.isHidden()) {
                return;
            }
            log::warn!("macOS hid the main window (app hidden: {}): showing it again", ns_app.isHidden());
            ns_app.unhideWithoutActivation();
            w.orderFront(None);
        });
    });
}

/// Puts the window where a game cannot cover it.
fn raise(w: &NSWindow) {
    w.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    w.setLevel(shield_level() + 1);
    // macOS draws it around the see-through window, as a thin frame.
    w.setHasShadow(false);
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

/// Where the window server draws the window, from the top left of the main
/// display. AppKit can be behind: an app is not told when a game in fullscreen
/// changes the display. None while it is hidden. Main thread only.
pub fn drawn_at(window: &tauri::WebviewWindow) -> Option<Rect> {
    let ptr = window.ns_window().ok().filter(|p| !p.is_null())?;
    // Safety: Tauri's own window, alive as long as `window` is.
    let w = unsafe { &*(ptr as *const NSWindow) };
    if !w.isVisible() {
        return None;
    }
    let id = u32::try_from(w.windowNumber()).ok()?;
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, id)?;
    if list.count() < 1 {
        return None;
    }
    let mut r = CGRect::default();
    // Safety: a list of dictionaries, each with its bounds as a dictionary
    // (CGWindow.h); both live as long as `list`.
    let read = unsafe {
        let info = list.value_at_index(0).cast::<CFDictionary>().as_ref()?;
        let bounds = info.value((kCGWindowBounds as *const CFString).cast()).cast::<CFDictionary>().as_ref()?;
        CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut r)
    };
    read.then_some(Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height })
}

/// Hides the mouse until it moves.
pub fn hide_cursor(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| objc2_app_kit::NSCursor::setHiddenUntilMouseMoves(true));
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

/// Called while the overlay should be on screen, some time after it was shown
/// or after the last call. Logs whether it is, and brings it forward again if
/// not. `done` is set when there is nothing left to do this game.
pub fn check(app: &AppHandle, done: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    with_window(app, move |w| {
        let seen = w.occlusionState().contains(NSWindowOcclusionState::Visible) && w.isOnActiveSpace();
        log::info!(
            "Overlay {} (level {}, this Space: {}, display captured: {:?}, visible: {})",
            if seen { "on screen" } else { "covered" },
            w.level(),
            w.isOnActiveSpace(),
            display_captured(),
            w.isVisible(),
        );
        if seen || COVERED.fetch_add(1, Ordering::Relaxed) >= 2 {
            done.store(true, Ordering::Relaxed);
            return;
        }
        raise(w);
        w.orderOut(None);
        w.orderFrontRegardless();
    });
}
