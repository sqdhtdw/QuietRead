use tauri::AppHandle;

#[cfg(target_os = "windows")]
mod imp {
    use crate::db::settings_repo;
    use crate::models::AppSettingsPatch;
    use crate::state::AppState;
    use crate::system::{toggle_main_visibility, webdav};
    use std::sync::Arc;
    use std::time::Duration;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::{AppHandle, Emitter, Manager};

    const TRAY_ID: &str = "quietread-tray";
    const MENU_TOGGLE: &str = "tray_toggle";
    const MENU_PIN: &str = "tray_pin";
    const MENU_QUIT: &str = "tray_quit";

    #[derive(Clone, serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct TrayPinEvent {
        always_on_top: bool,
    }

    pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
        let toggle_item = MenuItem::with_id(app, MENU_TOGGLE, "显示 / 隐藏", true, None::<&str>)?;
        let pin_item = MenuItem::with_id(app, MENU_PIN, "置顶窗口", true, None::<&str>)?;
        let sep = PredefinedMenuItem::separator(app)?;
        let quit_item = MenuItem::with_id(app, MENU_QUIT, "退出", true, None::<&str>)?;

        let menu = Menu::with_items(app, &[&toggle_item, &pin_item, &sep, &quit_item])?;

        let mut builder = TrayIconBuilder::with_id(TRAY_ID)
            .tooltip("QuietRead")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app_handle, event| match event.id().as_ref() {
                MENU_TOGGLE => toggle_main_visibility(app_handle),
                MENU_PIN => {
                    if let Some(window) = app_handle.get_webview_window("main") {
                        let next = !window.is_always_on_top().unwrap_or(false);
                        if window.set_always_on_top(next).is_ok() {
                            let state = app_handle.state::<AppState>();
                            let patch = if state.mini_window.is_active() {
                                AppSettingsPatch {
                                    mini_window_always_on_top: Some(next),
                                    ..Default::default()
                                }
                            } else {
                                AppSettingsPatch {
                                    always_on_top: Some(next),
                                    ..Default::default()
                                }
                            };
                            let _ = settings_repo::update_app_settings(&state.db, &patch);
                            if !state.mini_window.is_active() {
                                let _ = app_handle.emit_to(
                                    "main",
                                    "app://tray-toggle-pin",
                                    TrayPinEvent {
                                        always_on_top: next,
                                    },
                                );
                            }
                        }
                    }
                }
                MENU_QUIT => {
                    let state = app_handle.state::<AppState>();
                    let webdav_ready = settings_repo::get_app_settings(&state.db)
                        .ok()
                        .is_some_and(|s| webdav::is_auto_sync_ready(&s));
                    if webdav_ready && !state.webdav.is_exit_sync_done() {
                        if state.webdav.try_begin_exit_sync() {
                            let handle = app_handle.clone();
                            let db = Arc::clone(&state.db);
                            let data_dir = state.data_dir.clone();
                            let lock = state.webdav.lock();
                            tauri::async_runtime::spawn(async move {
                                let _ = tokio::time::timeout(
                                    Duration::from_secs(4),
                                    webdav::run_sync(None, db, data_dir, lock, true),
                                )
                                .await;
                                if let Some(st) = handle.try_state::<AppState>() {
                                    st.webdav.mark_exit_sync_done();
                                    st.shutdown_background_services();
                                }
                                handle.exit(0);
                            });
                        }
                    } else {
                        state.shutdown_background_services();
                        app_handle.exit(0);
                    }
                }
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    toggle_main_visibility(tray.app_handle());
                }
            });

        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }

        builder.build(app)?;
        Ok(())
    }
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(target_os = "windows")]
    {
        imp::setup_tray(app)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        Ok(())
    }
}
