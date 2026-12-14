use crate::db::settings_repo;
use crate::error::{AppError, CommandError};
use crate::models::WebDavSyncSummary;
use crate::state::AppState;
use crate::system::webdav;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn test_webdav_connection(state: State<'_, AppState>) -> Result<String, CommandError> {
    let db = Arc::clone(&state.db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    webdav::test_connection(&settings).await.map_err(Into::into)
}

#[tauri::command]
pub async fn sync_webdav_now(
    app: AppHandle,
    state: State<'_, AppState>,
    silent: Option<bool>,
) -> Result<WebDavSyncSummary, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    let sync_lock = state.webdav.lock();
    webdav::run_sync(Some(&app), db, data_dir, sync_lock, silent.unwrap_or(false))
        .await
        .map_err(Into::into)
}
