use crate::error::AppResult;
use tauri::AppHandle;

/// 原子切换全局老板键：新键注册失败时保留旧键不变（非 Windows 平台为安全空操作）
#[cfg(target_os = "windows")]
pub fn configure_boss_key(app: &AppHandle, enabled: bool, shortcut_raw: &str) -> AppResult<String> {
    use crate::error::AppError;
    use crate::state::AppState;
    use crate::system::toggle_main_visibility;
    use tauri::Manager;
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

    let trimmed = shortcut_raw.trim().to_string();
    let state = app.state::<AppState>();
    let mut active_guard = state
        .active_boss_key
        .lock()
        .map_err(|_| AppError::Internal("快捷键状态锁异常".to_string()))?;

    let gs = app.global_shortcut();

    if !enabled {
        if let Some(prev_str) = active_guard.take() {
            if let Ok(prev) = prev_str.parse::<Shortcut>() {
                let _ = gs.unregister(prev);
            }
        }
        return Ok(trimmed);
    }

    if trimmed.is_empty() {
        return Err(AppError::InvalidArgument("快捷键不能为空".to_string()));
    }

    let next_shortcut = trimmed
        .parse::<Shortcut>()
        .map_err(|e| AppError::InvalidArgument(format!("无效的快捷键组合「{trimmed}」：{e}")))?;

    if active_guard
        .as_deref()
        .map(|prev| prev.eq_ignore_ascii_case(&trimmed))
        .unwrap_or(false)
        && gs.is_registered(next_shortcut)
    {
        return Ok(trimmed);
    }

    gs.on_shortcut(next_shortcut, |app_handle, _shortcut, event| {
        if event.state() == ShortcutState::Pressed {
            toggle_main_visibility(app_handle);
        }
    })
    .map_err(|e| {
        AppError::ShortcutConflict(format!("全局快捷键「{trimmed}」注册失败或已被占用：{e}"))
    })?;

    if let Some(prev_str) = active_guard.replace(trimmed.clone()) {
        if !prev_str.eq_ignore_ascii_case(&trimmed) {
            if let Ok(prev) = prev_str.parse::<Shortcut>() {
                let _ = gs.unregister(prev);
            }
        }
    }

    Ok(trimmed)
}

#[cfg(not(target_os = "windows"))]
pub fn configure_boss_key(_app: &AppHandle, _enabled: bool, shortcut_raw: &str) -> AppResult<String> {
    Ok(shortcut_raw.trim().to_string())
}
