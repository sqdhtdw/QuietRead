use crate::db::tags_repo;
use crate::error::{AppError, CommandError};
use crate::models::TagItem;
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn list_tags(state: State<'_, AppState>) -> Result<Vec<TagItem>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || tags_repo::list_tags(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn create_tag(state: State<'_, AppState>, name: String) -> Result<TagItem, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || tags_repo::create_tag(&db, &name))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn rename_tag(
    state: State<'_, AppState>,
    tag_id: i64,
    name: String,
) -> Result<TagItem, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || tags_repo::rename_tag(&db, tag_id, &name))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_tag(state: State<'_, AppState>, tag_id: i64) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || tags_repo::delete_tag(&db, tag_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn set_book_tags(
    state: State<'_, AppState>,
    book_id: String,
    tag_ids: Vec<i64>,
) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || tags_repo::set_book_tags(&db, &book_id, &tag_ids))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}
