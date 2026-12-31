//! The icon in the Windows notification area or the macOS menu bar, and what
//! closing the window does.
//!
//! Closing used to leave the app running with no window to bring back: the
//! hidden overlay window kept it alive. Now the window is hidden. On Windows the
//! icon brings it back, or, with the setting off, the app really quits. On a Mac
//! the Dock icon does, and during a game, when there is none (overlay_macos.rs),
//! the icon in the menu bar.

#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window, WindowEvent};

/// The setting: closing the window keeps the app in the tray.
#[cfg(target_os = "windows")]
static KEEP: AtomicBool = AtomicBool::new(true);
/// The icon exists. Without it a hidden window could not be reached.
#[cfg(target_os = "windows")]
static READY: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
pub fn set_keep(keep: bool) {
    KEEP.store(keep, Ordering::Relaxed);
}

const ID: &str = "fogchamp";

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open FogChamp", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let Some(icon) = app.default_window_icon().cloned() else {
        log::warn!("tray: no icon to show");
        return Ok(());
    };
    TrayIconBuilder::with_id(ID)
        .icon(icon)
        .tooltip("FogChamp")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "quit" => {
                log::info!("quit from the tray");
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    #[cfg(target_os = "windows")]
    READY.store(true, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    set_visible(app, false);
    Ok(())
}

/// The menu bar icon is there only while the app has none in the Dock.
#[cfg(target_os = "macos")]
pub fn set_visible(app: &AppHandle, visible: bool) {
    if let Some(Err(e)) = app.tray_by_id(ID).map(|t| t.set_visible(visible)) {
        log::warn!("menu bar icon: {e}");
    }
}

/// Closing the main window on a Mac only puts it away, as usual there.
#[cfg(target_os = "macos")]
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    if window.label() != "main" {
        return;
    }
    // Hidden while it has a Space to itself, it would leave that one black.
    if window.is_fullscreen().unwrap_or(false) {
        api.prevent_close();
        let _ = window.set_fullscreen(false);
    } else if window.hide().is_ok() {
        api.prevent_close();
        crate::overlay_macos::main_closed();
        log::info!("main window closed; the app goes on");
    }
}

/// Handles the main window being closed. `hidden` runs when it went to the tray.
#[cfg(target_os = "windows")]
pub fn on_window_event(window: &Window, event: &WindowEvent, hidden: impl FnOnce(&AppHandle)) {
    let WindowEvent::CloseRequested { api, .. } = event else { return };
    if window.label() != "main" {
        return;
    }
    if KEEP.load(Ordering::Relaxed) && READY.load(Ordering::Relaxed) && window.hide().is_ok() {
        api.prevent_close();
        hidden(window.app_handle());
    } else {
        log::info!("window closed: quitting");
        window.app_handle().exit(0);
    }
}
