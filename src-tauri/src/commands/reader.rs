use crate::db::{books_repo, chapters_repo, purify_repo, reader_repo, settings_repo};
use crate::engine::converter::ZhConvertMode;
use crate::engine::epub::{read_epub_chapter_html, resolve_epub_relative_target};
use crate::engine::html_sanitizer::sanitize_anchor_id;
use crate::engine::purifier::TextPurifier;
use crate::engine::search::execute_book_search;
use crate::engine::txt::read_txt_chapter_paragraphs;
use crate::error::{AppError, CommandError};
use crate::models::{
    BookHighlight, BookmarkItem, ChapterContent, ChapterMeta, CreateBookmarkPayload,
    CreateHighlightPayload, ReadingProgress, ReadingStatsSummary, ResolvedEpubTarget,
    SaveProgressPayload, SearchQuery, SearchResult,
};
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn get_chapters(
    state: State<'_, AppState>,
    book_id: String,
    zh_convert: Option<String>,
) -> Result<Vec<ChapterMeta>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let book = books_repo::get_book_record(&db, &book_id)?;
        let settings = settings_repo::get_app_settings(&db)?;
        let mode = ZhConvertMode::resolve(
            zh_convert.as_deref(),
            book.zh_convert_override.as_deref(),
            &settings.zh_convert,
        )?;
        let mut chapters = chapters_repo::list_chapters_meta(&db, &book_id)?;
        if mode != ZhConvertMode::None {
            for ch in &mut chapters {
                ch.title = mode.convert(&ch.title).into_owned();
            }
        }
        Ok::<_, AppError>(chapters)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn get_chapter_content(
    state: State<'_, AppState>,
    book_id: String,
    chapter_index: i64,
    zh_convert: Option<String>,
) -> Result<ChapterContent, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let book = books_repo::get_book_record(&db, &book_id)?;
        let chapter = chapters_repo::get_chapter_record(&db, &book_id, chapter_index)?;
        let settings = settings_repo::get_app_settings(&db)?;
        let mode = ZhConvertMode::resolve(
            zh_convert.as_deref(),
            book.zh_convert_override.as_deref(),
            &settings.zh_convert,
        )?;
        let cache_abs = data_dir.join(&book.cache_path);
        let display_title = mode.convert(&chapter.title).into_owned();

        if book.format == "txt" {
            let paragraphs = read_txt_chapter_paragraphs(
                &cache_abs,
                &chapter.title,
                chapter.byte_start,
                chapter.byte_end,
                mode,
            )?;
            Ok::<_, AppError>(ChapterContent {
                book_id,
                format: "txt".to_string(),
                chapter_index: chapter.chapter_index,
                title: display_title,
                total_chapters: book.total_chapters,
                char_count: chapter.char_count,
                paragraphs: Some(paragraphs),
                html: None,
                anchor_id: None,
            })
        } else {
            let href = chapter
                .href
                .as_deref()
                .ok_or_else(|| AppError::CacheCorrupted("EPUB 章节路径索引缺失".to_string()))?;
            let rules = purify_repo::list_active_rules(&db, Some(&book_id))?;
            let purifier = TextPurifier::compile(&rules)?;
            let html = read_epub_chapter_html(&cache_abs, &book_id, href, &purifier, mode)?;
            let anchor_id = chapter
                .fragment
                .as_deref()
                .map(sanitize_anchor_id)
                .filter(|s| !s.is_empty());
            Ok(ChapterContent {
                book_id,
                format: "epub".to_string(),
                chapter_index: chapter.chapter_index,
                title: display_title,
                total_chapters: book.total_chapters,
                char_count: chapter.char_count,
                paragraphs: None,
                html: Some(html),
                anchor_id,
            })
        }
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn resolve_epub_href(
    state: State<'_, AppState>,
    book_id: String,
    current_chapter_index: i64,
    target_href: String,
) -> Result<Option<ResolvedEpubTarget>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let current = chapters_repo::get_chapter_record(&db, &book_id, current_chapter_index)?;
        let Some(current_href) = current.href.as_deref() else {
            return Ok::<_, AppError>(None);
        };
        let all = chapters_repo::list_chapter_records(&db, &book_id)?;
        let resolved = resolve_epub_relative_target(current_href, &target_href, &all).map(|t| {
            ResolvedEpubTarget {
                chapter_index: t.chapter_index,
                fragment: t
                    .fragment
                    .as_deref()
                    .map(sanitize_anchor_id)
                    .filter(|s| !s.is_empty()),
            }
        });
        Ok(resolved)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn get_reading_progress(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<ReadingProgress, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::get_reading_progress(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn save_reading_progress(
    state: State<'_, AppState>,
    payload: SaveProgressPayload,
) -> Result<ReadingProgress, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::save_reading_progress(&db, &payload))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_bookmarks(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<BookmarkItem>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::list_bookmarks(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn create_bookmark(
    state: State<'_, AppState>,
    payload: CreateBookmarkPayload,
) -> Result<BookmarkItem, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::create_bookmark(&db, &payload))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_bookmark_note(
    state: State<'_, AppState>,
    bookmark_id: i64,
    note: String,
) -> Result<BookmarkItem, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::update_bookmark_note(&db, bookmark_id, &note))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_bookmark(
    state: State<'_, AppState>,
    bookmark_id: i64,
) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::delete_bookmark(&db, bookmark_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_book_highlights(
    state: State<'_, AppState>,
    book_id: String,
) -> Result<Vec<BookHighlight>, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::list_book_highlights(&db, &book_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn create_book_highlight(
    state: State<'_, AppState>,
    payload: CreateHighlightPayload,
) -> Result<BookHighlight, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::create_book_highlight(&db, &payload))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_book_highlight(
    state: State<'_, AppState>,
    highlight_id: String,
    color: Option<String>,
    note: Option<String>,
) -> Result<BookHighlight, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        reader_repo::update_book_highlight(&db, &highlight_id, color.as_deref(), note.as_deref())
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_book_highlight(
    state: State<'_, AppState>,
    highlight_id: String,
) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::delete_book_highlight(&db, &highlight_id))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn search_book(
    state: State<'_, AppState>,
    query: SearchQuery,
) -> Result<SearchResult, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    let cancel_token = state.reset_search_cancel();

    tokio::task::spawn_blocking(move || {
        let conn = db.open_detached_readonly()?;
        execute_book_search(&conn, &data_dir, &query, &cancel_token)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn cancel_book_search(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.cancel_active_search();
    Ok(())
}

#[tauri::command]
pub async fn record_reading_heartbeat(
    state: State<'_, AppState>,
    delta_seconds: i64,
    chapters_delta: i64,
) -> Result<(), CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        reader_repo::record_reading_heartbeat(&db, delta_seconds, chapters_delta)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
    .map_err(Into::into)
}

#[tauri::command]
pub async fn get_reading_stats(
    state: State<'_, AppState>,
) -> Result<ReadingStatsSummary, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || reader_repo::get_reading_stats(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}
