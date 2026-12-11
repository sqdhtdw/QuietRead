use crate::db::settings_repo;
use crate::error::{AppError, CommandError};
use crate::models::WatchScanSummary;
use crate::provider::{BookDetailPreview, DownloadJob, ProviderInfo, ProviderStatus, SearchBookItem};
use crate::state::AppState;
use crate::system::watcher;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn scan_watch_folder(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WatchScanSummary, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let settings = settings_repo::get_app_settings(&db)?;
        watcher::scan_directory(&app, &db, &data_dir, &settings.watch_folder_path)
    })
    .await
    .map_err(|e| AppError::Internal(format!("扫描任务执行异常：{e}")).to_command_error())?
    .map_err(Into::into)
}

#[tauri::command]
pub fn provider_list(state: State<'_, AppState>) -> Vec<ProviderInfo> {
    state.providers.list_providers()
}

#[tauri::command]
pub async fn provider_check_status(
    state: State<'_, AppState>,
    provider_id: Option<String>,
) -> Result<ProviderStatus, CommandError> {
    let db = Arc::clone(&state.db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    let provider = state.providers.resolve_provider(provider_id.as_deref())?;
    provider.check_status(&settings).await.map_err(Into::into)
}

#[tauri::command]
pub async fn provider_search_books(
    state: State<'_, AppState>,
    provider_id: Option<String>,
    keyword: String,
) -> Result<Vec<SearchBookItem>, CommandError> {
    let db = Arc::clone(&state.db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    let provider = state.providers.resolve_provider(provider_id.as_deref())?;
    provider
        .search_books(&settings, &keyword)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn provider_get_book_preview(
    state: State<'_, AppState>,
    provider_id: Option<String>,
    book_id: String,
) -> Result<BookDetailPreview, CommandError> {
    let db = Arc::clone(&state.db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    let provider = state.providers.resolve_provider(provider_id.as_deref())?;
    provider
        .get_book_preview(&settings, &book_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn provider_start_download(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: Option<String>,
    book_id: String,
    title_hint: Option<String>,
    author_hint: Option<String>,
) -> Result<DownloadJob, CommandError> {
    let db = Arc::clone(&state.db);
    let db_for_settings = Arc::clone(&db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db_for_settings))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    state
        .providers
        .enqueue_download(
            app,
            db,
            state.data_dir.clone(),
            &settings,
            provider_id.as_deref(),
            &book_id,
            title_hint.as_deref(),
            author_hint.as_deref(),
        )
        .map_err(Into::into)
}

#[tauri::command]
pub async fn provider_cancel_download(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
) -> Result<(), CommandError> {
    state
        .providers
        .cancel_download(&app, &state.db, &job_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub fn provider_list_jobs(
    state: State<'_, AppState>,
    provider_id: Option<String>,
) -> Vec<DownloadJob> {
    state.providers.list_jobs(provider_id.as_deref())
}
