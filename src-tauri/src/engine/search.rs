use crate::db::{books_repo, chapters_repo, purify_repo, settings_repo};
use crate::engine::converter::ZhConvertMode;
use crate::engine::epub::read_epub_chapter_plain_text;
use crate::engine::purifier::TextPurifier;
use crate::engine::txt::read_raw_chapter_utf8;
use crate::error::{AppError, AppResult};
use crate::models::{SearchMatch, SearchQuery, SearchResult};
use regex::RegexBuilder;
use rusqlite::Connection;
use std::collections::HashSet;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use zip::ZipArchive;

pub const MAX_SEARCH_LIMIT: usize = 200;
const CONTEXT_RADIUS_CHARS: usize = 30;

/// 全文流式关键词检索（硬上限 200 条，支持取消令牌，高亮偏移为 Unicode 标量值索引）
pub fn execute_book_search(
    conn: &Connection,
    data_dir: &Path,
    query: &SearchQuery,
    cancel_flag: &AtomicBool,
) -> AppResult<SearchResult> {
    let started = Instant::now();
    let keyword = query.keyword.as_str();
    if keyword.trim().is_empty() {
        return Ok(SearchResult {
            book_id: query.book_id.clone(),
            keyword: keyword.to_string(),
            matches: Vec::new(),
            truncated: false,
            cancelled: false,
            elapsed_ms: 0,
        });
    }

    let pattern = if query.is_regex {
        keyword.to_string()
    } else {
        regex::escape(keyword)
    };
    let regex = RegexBuilder::new(&pattern)
        .case_insensitive(!query.case_sensitive)
        .size_limit(10 * 1024 * 1024)
        .build()
        .map_err(|e| AppError::InvalidRegex(format!("搜索正则语法错误：{e}")))?;

    let limit = query.limit.unwrap_or(MAX_SEARCH_LIMIT).clamp(1, MAX_SEARCH_LIMIT);
    let book = books_repo::get_book_record_with_conn(conn, &query.book_id)?;
    let chapters = chapters_repo::list_chapter_records_with_conn(conn, &query.book_id)?;
    let settings = settings_repo::get_app_settings_with_conn(conn)?;
    let zh_mode = ZhConvertMode::resolve(
        None,
        book.zh_convert_override.as_deref(),
        &settings.zh_convert,
    )?;
    let cache_abs = data_dir.join(&book.cache_path);

    let mut matches = Vec::new();
    let mut truncated = false;
    let mut cancelled = false;

    if book.format == "txt" {
        for ch in &chapters {
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let raw = read_raw_chapter_utf8(&cache_abs, ch.byte_start, ch.byte_end)?;
            let text = zh_mode.convert(&raw);
            let ch_title = zh_mode.convert(&ch.title);
            if collect_matches_in_text(
                &text,
                ch.chapter_index,
                &ch_title,
                &regex,
                limit,
                cancel_flag,
                &mut matches,
                &mut cancelled,
            ) {
                truncated = true;
                break;
            }
            if cancelled {
                break;
            }
        }
    } else {
        let rules = purify_repo::list_active_rules_with_conn(conn, Some(&book.id))?;
        let purifier = TextPurifier::compile(&rules)?;
        let file = File::open(&cache_abs)?;
        let mut archive = ZipArchive::new(file)?;
        let mut visited_hrefs = HashSet::new();
        for ch in &chapters {
            if cancel_flag.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let Some(href) = ch.href.as_deref() else {
                continue;
            };
            if !visited_hrefs.insert(href.to_string()) {
                continue;
            }
            let Ok(text) = read_epub_chapter_plain_text(&mut archive, href, &purifier, zh_mode)
            else {
                continue;
            };
            let ch_title = zh_mode.convert(&ch.title);
            if collect_matches_in_text(
                &text,
                ch.chapter_index,
                &ch_title,
                &regex,
                limit,
                cancel_flag,
                &mut matches,
                &mut cancelled,
            ) {
                truncated = true;
                break;
            }
            if cancelled {
                break;
            }
        }
    }

    Ok(SearchResult {
        book_id: query.book_id.clone(),
        keyword: keyword.to_string(),
        matches,
        truncated,
        cancelled,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// 返回 true 表示命中数超出 limit 并触发早停截断
#[allow(clippy::too_many_arguments)]
pub fn collect_matches_in_text(
    text: &str,
    chapter_index: i64,
    chapter_title: &str,
    regex: &regex::Regex,
    limit: usize,
    cancel_flag: &AtomicBool,
    out: &mut Vec<SearchMatch>,
    cancelled: &mut bool,
) -> bool {
    let mut iter = regex.find_iter(text).peekable();
    if iter.peek().is_none() {
        return false;
    }

    let char_positions: Vec<(usize, char)> = text.char_indices().collect();
    let total_chars = char_positions.len();
    let mut match_index_in_chapter = 0usize;

    for m in iter {
        if cancel_flag.load(Ordering::Relaxed) {
            *cancelled = true;
            return false;
        }
        if m.start() == m.end() {
            continue;
        }
        if out.len() >= limit {
            return true;
        }
        let Some(start_ci) = byte_to_char_index(&char_positions, m.start(), total_chars) else {
            continue;
        };
        let Some(end_ci) = byte_to_char_index(&char_positions, m.end(), total_chars) else {
            continue;
        };
        let (snippet, highlight_start, highlight_end) =
            build_snippet(&char_positions, start_ci, end_ci, CONTEXT_RADIUS_CHARS);
        out.push(SearchMatch {
            chapter_index,
            chapter_title: chapter_title.to_string(),
            match_index_in_chapter,
            snippet,
            highlight_start,
            highlight_end,
        });
        match_index_in_chapter += 1;
    }

    false
}

fn byte_to_char_index(
    char_positions: &[(usize, char)],
    byte_offset: usize,
    total_chars: usize,
) -> Option<usize> {
    if let Some(&(last_byte, last_ch)) = char_positions.last() {
        if byte_offset == last_byte + last_ch.len_utf8() {
            return Some(total_chars);
        }
    } else if byte_offset == 0 {
        return Some(0);
    }
    char_positions
        .binary_search_by_key(&byte_offset, |&(b, _)| b)
        .ok()
}

pub fn build_snippet(
    char_positions: &[(usize, char)],
    match_start: usize,
    match_end: usize,
    radius: usize,
) -> (String, usize, usize) {
    let total = char_positions.len();
    let win_start = match_start.saturating_sub(radius);
    let win_end = (match_end + radius).min(total);

    let mut snippet = String::with_capacity((win_end - win_start + 2) * 3);
    let mut prefix_len = 0usize;
    if win_start > 0 {
        snippet.push('…');
        prefix_len = 1;
    }
    for &(_, ch) in &char_positions[win_start..win_end] {
        if matches!(ch, '\n' | '\r' | '\t') {
            snippet.push(' ');
        } else {
            snippet.push(ch);
        }
    }
    if win_end < total {
        snippet.push('…');
    }

    let highlight_start = prefix_len + (match_start - win_start);
    let highlight_end = prefix_len + (match_end - win_start);
    (snippet, highlight_start, highlight_end)
}
