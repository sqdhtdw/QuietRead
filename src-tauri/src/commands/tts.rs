use crate::db::settings_repo;
use crate::error::{AppError, CommandError};
use crate::state::AppState;
use crate::system::tts::{self, EdgeVoiceInfo, TtsSynthesizeResult};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn tts_list_edge_voices() -> Vec<EdgeVoiceInfo> {
    tts::list_edge_voices()
}

#[tauri::command]
pub async fn tts_synthesize(
    state: State<'_, AppState>,
    text: String,
    rate: f64,
    engine: Option<String>,
    voice: Option<String>,
) -> Result<TtsSynthesizeResult, CommandError> {
    let db = Arc::clone(&state.db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    tts::synthesize(&settings, &text, rate, engine.as_deref(), voice.as_deref())
        .await
        .map_err(Into::into)
}
