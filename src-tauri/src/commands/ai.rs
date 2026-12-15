use crate::db::{ai_repo, settings_repo};
use crate::error::{AppError, CommandError};
use crate::models::{AiHistoryMessage, BookAiMessage, BookAiRecap, SaveBookAiRecapPayload};
use crate::state::AppState;
use crate::system::ai::{self, StreamChatParams};
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn list_book_ai_messages(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<BookAiMessage>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || ai_repo::list_book_ai_messages(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn clear_book_ai_messages(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<usize, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || ai_repo::clear_book_ai_messages(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_chat_stream(
    app: AppHandle,
    state: State<'_, AppState>,
    request_id: String,
    book_id: String,
    chapter_index: i64,
    quote_text: String,
    user_prompt: String,
    context_text: String,
    history_messages: Vec<AiHistoryMessage>,
) -> Result<BookAiMessage, CommandError> {
    let clean_request_id = request_id.trim().to_string();
    let clean_book_id = book_id.trim().to_string();
    let clean_prompt = user_prompt.trim().to_string();
    let clean_quote = quote_text.trim().to_string();

    if clean_request_id.is_empty() {
        return Err(AppError::InvalidArgument("请求标识不能为空".to_string()).into());
    }
    if clean_book_id.is_empty() {
        return Err(AppError::InvalidArgument("书籍 ID 不能为空".to_string()).into());
    }
    if clean_prompt.is_empty() {
        return Err(AppError::InvalidArgument("提问内容不能为空".to_string()).into());
    }

    let db = Arc::clone(&state.db);
    let db_for_prepare = Arc::clone(&db);
    let book_id_for_insert = clean_book_id.clone();
    let prompt_for_insert = clean_prompt.clone();
    let quote_for_insert = clean_quote.clone();

    let (settings, user_message) = tokio::task::spawn_blocking(move || {
        let settings = settings_repo::get_app_settings(&db_for_prepare)?;
        ai::validate_ai_settings(&settings)?;
        let saved_user = ai_repo::insert_book_ai_message(
            &db_for_prepare,
            &book_id_for_insert,
            chapter_index,
            "user",
            &prompt_for_insert,
            &quote_for_insert,
        )?;
        Ok::<_, AppError>((settings, saved_user))
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;

    let manager = Arc::clone(&state.ai_streams);
    let token = manager.register(&clean_request_id);
    let params = StreamChatParams {
        request_id: clean_request_id,
        book_id: clean_book_id,
        chapter_index,
        quote_text: clean_quote,
        user_prompt: clean_prompt,
        context_text,
        history_messages,
    };

    tokio::spawn(async move {
        let _ = ai::run_chat_stream(Some(app), db, manager, settings, params, token).await;
    });

    Ok(user_message)
}

#[tauri::command]
pub fn ai_cancel_stream(state: State<'_, AppState>, request_id: String) -> bool {
    state.ai_streams.cancel(request_id.trim())
}

#[tauri::command]
pub async fn test_ai_connection(state: State<'_, AppState>) -> Result<String, CommandError> {
    let db = Arc::clone(&state.db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    ai::test_connection(&settings).await.map_err(Into::into)
}

#[tauri::command]
pub async fn get_book_ai_recap(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Option<BookAiRecap>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || ai_repo::get_book_ai_recap(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn save_book_ai_recap(
    state: State<'_, AppState>,
    payload: SaveBookAiRecapPayload,
) -> Result<BookAiRecap, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || ai_repo::save_book_ai_recap(&db, &payload))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn generate_book_ai_recap(
    state: State<'_, AppState>,
    request_id: String,
    book_id: String,
    current_chapter_index: i64,
) -> Result<BookAiRecap, CommandError> {
    let clean_request_id = request_id.trim().to_string();
    let clean_book_id = book_id.trim().to_string();
    if clean_request_id.is_empty() {
        return Err(AppError::InvalidArgument("请求标识不能为空".to_string()).into());
    }
    if clean_book_id.is_empty() {
        return Err(AppError::InvalidArgument("书籍 ID 不能为空".to_string()).into());
    }

    let db = Arc::clone(&state.db);
    let db_settings = Arc::clone(&db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db_settings))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;

    let manager = Arc::clone(&state.ai_streams);
    let token = manager.register(&clean_request_id);
    let data_dir = state.data_dir.clone();

    ai::generate_book_ai_recap(
        db,
        &data_dir,
        manager,
        settings,
        ai::RecapGenerateParams {
            request_id: clean_request_id,
            book_id: clean_book_id,
            current_chapter_index,
        },
        token,
    )
    .await
    .map_err(Into::into)
}
