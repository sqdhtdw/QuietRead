pub mod ai;
pub mod fonts;
pub mod mini_window;
pub mod opacity;
pub mod secret;
pub mod shortcut;
pub mod single_instance;
pub mod startup_log;
pub mod tray;
pub mod tts;
pub mod watcher;
pub mod webdav;

use crate::state::AppState;
use tauri::{AppHandle, Manager};

pub fn show_and_focus_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        startup_log::mark_main_window_shown();
        if let Some(state) = app.try_state::<AppState>() {
            state.mini_window.reassert_constraints_if_active(&window);
        }
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn toggle_main_visibility(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        startup_log::mark_main_window_shown();
        let visible = window.is_visible().unwrap_or(false);
        let minimized = window.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let _ = window.hide();
        } else {
            if let Some(state) = app.try_state::<AppState>() {
                state.mini_window.reassert_constraints_if_active(&window);
            }
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }
}
