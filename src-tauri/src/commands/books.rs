use crate::db::books_repo;
use crate::engine;
use crate::error::{AppError, CommandError};
use crate::models::{
    BookDetail, BookMetaPatch, BookQuery, BookSummary, ImportItemResult, ImportProgressEvent,
    ReparseResult,
};
use crate::state::AppState;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn import_books(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<ImportItemResult>, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    let total = paths.len();

    tokio::task::spawn_blocking(move || {
        let mut results = Vec::with_capacity(total);
        for (idx, path) in paths.into_iter().enumerate() {
            let file_name = Path::new(&path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&path)
                .to_string();
            let item = engine::import_single_book(&db, &data_dir, &path, |stage| {
                let _ = app.emit_to(
                    "main",
                    "app://import-progress",
                    ImportProgressEvent {
                        current: idx + 1,
                        total,
                        file_name: file_name.clone(),
                        stage: stage.to_string(),
                    },
                );
            });
            results.push(item);
        }
        results
    })
    .await
    .map_err(|e| AppError::Internal(format!("导入任务执行异常：{e}")).to_command_error())
}

#[tauri::command]
pub async fn import_or_update_book(
    state: State<'_, AppState>,
    path: String,
    external_source_key: Option<String>,
    match_by_source_path: Option<bool>,
) -> Result<ImportItemResult, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    let match_path = match_by_source_path.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        engine::import_or_update_book(
            &db,
            &data_dir,
            &path,
            engine::ImportOrUpdateOptions {
                external_source_key: external_source_key.as_deref(),
                match_by_source_path: match_path,
                source_path_override: None,
            },
            |_| {},
        )
    })
    .await
    .map_err(|e| AppError::Internal(format!("导入或更新任务执行异常：{e}")).to_command_error())
}

#[tauri::command]
pub async fn get_books(
    state: State<'_, AppState>,
    query: BookQuery,
) -> Result<Vec<BookSummary>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || books_repo::get_books(&db, &query))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_book_detail(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<BookDetail, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || books_repo::get_book_detail(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_book_meta(
    state: State<'_, AppState>,
    book_id: String,
    patch: BookMetaPatch,
) -> Result<BookDetail, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || books_repo::update_book_meta(&db, &book_id, &patch))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn toggle_book_pin(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<bool, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || books_repo::toggle_book_pin(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_book(state: State<'_, AppState>, book_id: String) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || engine::delete_book_and_assets(&db, &data_dir, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn reparse_book(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<ReparseResult, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || engine::reparse_book(&db, &data_dir, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_pending_open_files(state: State<'_, AppState>) -> Result<Vec<String>, CommandError> {
    Ok(state.take_pending_files())
}

#[tauri::command]
pub async fn reveal_book_in_explorer(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<(), CommandError> {
    let record = books_repo::get_book_record(&state.db, &book_id)?;
    let source = Path::new(&record.source_path);
    if !source.exists() {
        return Err(AppError::NotFound("原始书籍文件已被移动或删除".to_string()).into());
    }
    let path_str = record.source_path;
    if path_str.contains('"') || path_str.contains('\0') || path_str.contains('\n') || path_str.contains('\r') {
        return Err(AppError::InvalidArgument("源文件路径包含非法字符".to_string()).into());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{path_str}\""))
            .spawn()
            .map_err(AppError::from)?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = path_str;
        Err(AppError::Internal("当前平台不支持打开资源管理器".to_string()).into())
    }
}
