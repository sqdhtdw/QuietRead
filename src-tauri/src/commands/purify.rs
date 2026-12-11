use crate::db::purify_repo;
use crate::engine;
use crate::engine::purifier::test_single_rule;
use crate::error::{AppError, CommandError};
use crate::models::{PurifyRule, PurifyRuleInput, PurifyTestResult, ReparseResult};
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn list_purify_rules(
    state: State<'_, AppState>,
    book_id: Option<String>,
) -> Result<Vec<PurifyRule>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || purify_repo::list_purify_rules(&db, book_id.as_deref()))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn save_purify_rule(
    state: State<'_, AppState>,
    input: PurifyRuleInput,
) -> Result<PurifyRule, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || purify_repo::save_purify_rule(&db, &input))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn toggle_purify_rule(
    state: State<'_, AppState>,
    rule_id: i64,
    is_enabled: bool,
) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || purify_repo::toggle_purify_rule(&db, rule_id, is_enabled))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_purify_rule(
    state: State<'_, AppState>,
    rule_id: i64,
) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || purify_repo::delete_purify_rule(&db, rule_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn test_purify_rule(
    pattern: String,
    replacement: String,
    is_regex: bool,
    sample_text: String,
) -> Result<PurifyTestResult, CommandError> {
    test_single_rule(&pattern, &replacement, is_regex, &sample_text).map_err(Into::into)
}

#[tauri::command]
pub async fn apply_purify_rules_to_book(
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
