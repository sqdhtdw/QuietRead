use crate::db::settings_repo;
use crate::error::{AppError, CommandError};
use crate::models::{AppInfo, AppSettings, AppSettingsPatch, BackupSummary, SystemFont};
use crate::state::AppState;
use crate::system::{fonts, opacity as win_opacity, shortcut as boss_shortcut};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State, WebviewWindow};

#[tauri::command]
pub async fn get_app_settings(state: State<'_, AppState>) -> Result<AppSettings, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_app_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: AppSettingsPatch,
) -> Result<AppSettings, CommandError> {
    let db = Arc::clone(&state.db);
    let pin_patch = patch.always_on_top;
    let opacity_patch = patch.window_opacity;
    let mini_pin_patch = patch.mini_window_always_on_top;
    let mini_opacity_patch = patch.mini_window_opacity;
    let watch_touched = patch.watch_folder_enabled.is_some() || patch.watch_folder_path.is_some();
    let provider_touched = patch.tomato_bridge_mode.is_some()
        || patch.tomato_exe_path.is_some()
        || patch.tomato_server_url.is_some()
        || patch.tomato_password.is_some()
        || patch.opds_base_url.is_some()
        || patch.opds_username.is_some()
        || patch.opds_password.is_some();
    let updated = tokio::task::spawn_blocking(move || settings_repo::update_app_settings(&db, &patch))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;

    if let Some(window) = app.get_webview_window("main") {
        if state.mini_window.is_active() {
            state
                .mini_window
                .apply_live_preferences_if_active(&window, mini_opacity_patch, mini_pin_patch);
        } else {
            if let Some(pin) = pin_patch {
                let _ = window.set_always_on_top(pin);
            }
            if let Some(op) = opacity_patch {
                let _ = win_opacity::apply_window_opacity(&window, op);
            }
        }
    }
    if watch_touched {
        let _ = state.watch_folder.reconfigure(
            app.clone(),
            Arc::clone(&state.db),
            state.data_dir.clone(),
            updated.watch_folder_enabled,
            &updated.watch_folder_path,
        );
    }
    if provider_touched {
        state.providers.on_settings_changed(&updated);
    }
    Ok(updated)
}

#[tauri::command]
pub async fn reset_reader_settings(state: State<'_, AppState>) -> Result<AppSettings, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || settings_repo::reset_reader_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_system_fonts() -> Result<Vec<SystemFont>, CommandError> {
    tokio::task::spawn_blocking(fonts::enumerate_system_fonts)
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())
}

#[tauri::command]
pub async fn set_window_opacity(
    window: WebviewWindow,
    state: State<'_, AppState>,
    opacity: f64,
) -> Result<f64, CommandError> {
    let applied = if state.mini_window.is_active() {
        if !opacity.is_finite() {
            return Err(AppError::InvalidArgument("透明度数值无效".to_string()).into());
        }
        opacity.clamp(win_opacity::MIN_OPACITY, 1.0)
    } else {
        win_opacity::apply_window_opacity(&window, opacity)?
    };
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        settings_repo::update_app_settings(
            &db,
            &AppSettingsPatch {
                window_opacity: Some(applied),
                ..Default::default()
            },
        )
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    Ok(applied)
}

#[tauri::command]
pub async fn set_boss_key(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    shortcut: String,
) -> Result<(), CommandError> {
    let normalized = boss_shortcut::configure_boss_key(&app, enabled, &shortcut)?;
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        settings_repo::update_app_settings(
            &db,
            &AppSettingsPatch {
                boss_key_enabled: Some(enabled),
                boss_key_shortcut: if normalized.is_empty() {
                    None
                } else {
                    Some(normalized)
                },
                ..Default::default()
            },
        )
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    Ok(())
}

#[tauri::command]
pub async fn get_app_info(state: State<'_, AppState>) -> Result<AppInfo, CommandError> {
    let data_dir = state.data_dir.clone();
    let db_path = state.db.db_path().to_path_buf();
    tokio::task::spawn_blocking(move || {
        let db_size_bytes = fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
        let cache_size_bytes = dir_size(&data_dir.join("cache")) + dir_size(&data_dir.join("covers"));
        AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            data_dir: data_dir.to_string_lossy().to_string(),
            db_size_bytes,
            cache_size_bytes,
        }
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())
}

#[tauri::command]
pub async fn open_data_dir(state: State<'_, AppState>) -> Result<(), CommandError> {
    let dir = state.data_dir.clone();
    if !dir.is_dir() {
        fs::create_dir_all(&dir).map_err(AppError::from)?;
    }

    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map_err(AppError::from)?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = dir;
        Err(AppError::Internal("当前平台不支持打开数据目录".to_string()).into())
    }
}

#[tauri::command]
pub async fn export_backup(
    state: State<'_, AppState>,
    dest_path: String,
) -> Result<BackupSummary, CommandError> {
    let db = Arc::clone(&state.db);
    let dest = PathBuf::from(dest_path.trim());
    tokio::task::spawn_blocking(move || db.export_backup(&dest))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    src_path: String,
) -> Result<BackupSummary, CommandError> {
    state.cancel_active_search();
    let db = Arc::clone(&state.db);
    let src = PathBuf::from(src_path.trim());
    let summary = tokio::task::spawn_blocking(move || db.import_backup(&src))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;

    // 恢复后同步窗口置顶、透明度与老板键偏好
    if let Ok(settings) = settings_repo::get_app_settings(&state.db) {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_always_on_top(settings.always_on_top);
            let _ = win_opacity::apply_window_opacity(&window, settings.window_opacity);
        }
        let _ = boss_shortcut::configure_boss_key(&app, settings.boss_key_enabled, &settings.boss_key_shortcut);
        let _ = state.watch_folder.reconfigure(
            app.clone(),
            Arc::clone(&state.db),
            state.data_dir.clone(),
            settings.watch_folder_enabled,
            &settings.watch_folder_path,
        );
        state.providers.on_settings_changed(&settings);
    }

    Ok(summary)
}

#[tauri::command]
pub fn set_mini_window_mode(
    window: WebviewWindow,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<bool, CommandError> {
    state
        .mini_window
        .set_mode(&window, &state.db, enabled)
        .map_err(Into::into)
}

#[tauri::command]
pub fn restart_app(app: AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.shutdown_background_services();
    }
    app.restart();
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += dir_size(&p);
        } else if let Ok(meta) = entry.metadata() {
            total += meta.len();
        }
    }
    total
}
