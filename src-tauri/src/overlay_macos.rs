//! The overlay window on macOS. Tauri's own `always on top` is not enough there:
//! League's fullscreen captures the whole display, and macOS puts a shield over
//! every other window. So the window sits just above that shield and may join
//! every Space. Confirmed by a user's log: level 1000 was covered, this one is
//! on screen.
//!
//! A game in a fullscreen Space of its own (the green button) is another matter:
//! only an accessory app may draw over that. Being one costs the Dock icon and
//! Cmd-Tab and hides the main window, so the app turns into one only when
//! `check` finds the overlay covered.
//!
//! The TAB key can only be read with the Accessibility permission. macOS ties
//! that to the app's signature: with one that changes, the switch may look on in
//! System Settings while the app has no access.

use crate::overlay_place::Rect;
use objc2_app_kit::{NSApplication, NSScreen, NSWindow, NSWindowCollectionBehavior, NSWindowOcclusionState};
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

/// The overlay was covered without it: an accessory in the next games too, until
/// the app is closed.
static ACCESSORY: AtomicBool = AtomicBool::new(false);
/// A game with the overlay is on.
static PLAYING: AtomicBool = AtomicBool::new(false);

/// A game starts or is over.
pub fn game(app: &AppHandle, on: bool) {
    PLAYING.store(on, Ordering::Relaxed);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = main_state(&handle);
        log::info!("Game {}: main window {state:?}", if on { "on" } else { "over" });
        // Open at the start stays so, even if macOS took it away in between.
        let open = state.is_some_and(|s| s.visible && !s.minimised);
        MAIN_OPEN.store(open || (!on && MAIN_OPEN.load(Ordering::Relaxed)), Ordering::Relaxed);
        if on {
            COVERED.store(0, Ordering::Relaxed);
            with_window_now(&handle, "overlay", raise);
        }
        if ACCESSORY.load(Ordering::Relaxed) {
            be_accessory(&handle, on);
        }
    });
    keep_main(app);
}

/// Turns the app into an accessory or back into one with a Dock icon; the menu
/// bar has an icon meanwhile. macOS hides an app's windows when it becomes an
/// accessory, unless they say they cannot be hidden. Main thread only.
fn be_accessory(app: &AppHandle, on: bool) {
    with_window_now(app, "overlay", |w| w.setCanHide(false));
    with_window_now(app, "main", |w| w.setCanHide(!on));
    let policy = if on { ActivationPolicy::Accessory } else { ActivationPolicy::Regular };
    if let Err(e) = app.set_activation_policy(policy) {
        log::warn!("Overlay: could not change the activation policy: {e}");
    }
    crate::tray::set_visible(app, on);
    log::info!("Overlay: the app is {}", if on { "an accessory" } else { "a regular one again" });
}

/// Whether the main window was open when the game started or ended.
static MAIN_OPEN: AtomicBool = AtomicBool::new(false);

/// The user closed the main window: do not bring it back.
pub fn main_closed() {
    MAIN_OPEN.store(false, Ordering::Relaxed);
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct MainState {
    visible: bool,
    minimised: bool,
    app_hidden: bool,
    this_space: bool,
}

/// How the main window is right now. Main thread only.
fn main_state(app: &AppHandle) -> Option<MainState> {
    let app_hidden = NSApplication::sharedApplication(objc2::MainThreadMarker::new()?).isHidden();
    with_window_now(app, "main", |w| MainState {
        visible: w.isVisible(),
        minimised: w.isMiniaturized(),
        app_hidden,
        this_space: w.isOnActiveSpace(),
    })
}

/// Looks at the main window in the first seconds after a game starts or ends and
/// after the app changed its kind, and brings it back if it went away without
/// the user closing it. It stays behind the window in use, and the game keeps
/// the keyboard. Every change is logged.
fn keep_main(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for ms in [500, 1500, 3000, 5000] {
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || look_at_main(&handle));
        }
    });
}

fn look_at_main(app: &AppHandle) {
    static LAST: std::sync::Mutex<Option<MainState>> = std::sync::Mutex::new(None);
    let Some(now) = main_state(app) else { return };
    if LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(now) != Some(now) {
        log::info!("Main window: {now:?}");
    }
    if !MAIN_OPEN.load(Ordering::Relaxed) || (now.visible && !now.minimised && !now.app_hidden) {
        return;
    }
    log::warn!("The main window went away by itself: showing it again");
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).unhideWithoutActivation();
    }
    with_window_now(app, "main", |w| {
        if now.minimised {
            w.deminiaturize(None);
        }
        w.orderFront(None);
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

/// Whether AppKit was behind when last asked; readable from any thread.
static LAGS: AtomicBool = AtomicBool::new(false);

/// How many points higher the display is than AppKit believes. It counts from
/// the bottom of the screen and is told late when a fullscreen game changes the
/// resolution, while Tauri counts with the real height: a window then lands
/// this much too high. 0 when they agree. Main thread only.
pub fn screen_lag() -> f64 {
    let real = objc2_core_graphics::CGDisplayPixelsHigh(objc2_core_graphics::CGMainDisplayID()) as f64;
    let lag = objc2::MainThreadMarker::new()
        .and_then(|mtm| NSScreen::screens(mtm).firstObject())
        .map_or(0.0, |s| real - s.frame().size.height);
    LAGS.store(lag != 0.0, Ordering::Relaxed);
    lag
}

pub fn screen_lags() -> bool {
    LAGS.load(Ordering::Relaxed)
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
    let handle = app.clone();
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
        let before = COVERED.fetch_add(u8::from(!seen), Ordering::Relaxed);
        if seen || before >= 3 {
            done.store(true, Ordering::Relaxed);
            return;
        }
        // Above a captured display its level is enough, once the shield is up.
        // Otherwise, or if that did not help, only an accessory gets there.
        let level_should_do = display_captured() == Some(true) && before == 0;
        if !level_should_do && PLAYING.load(Ordering::Relaxed) && !ACCESSORY.swap(true, Ordering::Relaxed) {
            be_accessory(&handle, true);
            keep_main(&handle);
        }
        raise(w);
        w.orderOut(None);
        w.orderFrontRegardless();
    });
}
