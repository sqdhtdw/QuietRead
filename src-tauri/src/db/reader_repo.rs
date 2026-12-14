use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{
    now_millis, BookHighlight, BookmarkItem, CreateBookmarkPayload, CreateHighlightPayload,
    DailyReadingStat, ReadingProgress, ReadingStatsSummary, SaveProgressPayload,
};
use crate::system::startup_log::civil_from_days;
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

static HIGHLIGHT_ID_SEQ: AtomicU64 = AtomicU64::new(1);
static BOOKMARK_SYNC_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn generate_bookmark_sync_id(book_id: &str, chapter_index: i64, excerpt: &str, now: i64) -> String {
    let seq = BOOKMARK_SYNC_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut rand_buf = [0u8; 8];
    let _ = getrandom::fill(&mut rand_buf);
    let mut hasher = Sha256::new();
    hasher.update(b"bm:");
    hasher.update(book_id.as_bytes());
    hasher.update(b":");
    hasher.update(chapter_index.to_le_bytes());
    hasher.update(b":");
    hasher.update(now.to_le_bytes());
    hasher.update(b":");
    hasher.update(seq.to_le_bytes());
    hasher.update(rand_buf);
    hasher.update(b":");
    hasher.update(excerpt.as_bytes());
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(24);
    for &byte in &digest[..12] {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.trim().chars().take(max_chars).collect()
}

fn truncate_raw_prefix(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn truncate_raw_suffix(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        text.to_string()
    } else {
        text.chars().skip(total - max_chars).collect()
    }
}

fn is_valid_highlight_color(color: &str) -> bool {
    matches!(color, "amber" | "sage" | "rose")
}

fn generate_highlight_id(book_id: &str, chapter_index: i64, quote_text: &str, now: i64) -> String {
    let seq = HIGHLIGHT_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(book_id.as_bytes());
    hasher.update(b":");
    hasher.update(chapter_index.to_le_bytes());
    hasher.update(b":");
    hasher.update(now.to_le_bytes());
    hasher.update(b":");
    hasher.update(seq.to_le_bytes());
    hasher.update(b":");
    hasher.update(quote_text.as_bytes());
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(24);
    for &byte in &digest[..12] {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn map_highlight_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BookHighlight> {
    Ok(BookHighlight {
        id: row.get(0)?,
        book_id: row.get(1)?,
        chapter_index: row.get(2)?,
        quote_text: row.get(3)?,
        prefix_context: row.get(4)?,
        suffix_context: row.get(5)?,
        color: row.get(6)?,
        note: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn get_reading_progress(db: &DbManager, book_id: &str) -> AppResult<ReadingProgress> {
    db.with_read(|conn| {
        let existing = conn
            .query_row(
                "SELECT book_id, chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at
                 FROM reading_progress
                 WHERE book_id = ?1;",
                params![book_id],
                |row| {
                    Ok(ReadingProgress {
                        book_id: row.get(0)?,
                        chapter_index: row.get(1)?,
                        scroll_ratio: row.get(2)?,
                        read_percent: row.get(3)?,
                        anchor_snippet: row.get(4)?,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .optional()?;

        match existing {
            Some(progress) => Ok(progress),
            None => {
                let exists: i64 = conn.query_row(
                    "SELECT COUNT(1) FROM books WHERE id = ?1;",
                    params![book_id],
                    |r| r.get(0),
                )?;
                if exists == 0 {
                    return Err(AppError::NotFound(format!("未找到书籍：{book_id}")));
                }
                Ok(ReadingProgress {
                    book_id: book_id.to_string(),
                    chapter_index: 0,
                    scroll_ratio: 0.0,
                    read_percent: 0.0,
                    anchor_snippet: String::new(),
                    updated_at: 0,
                })
            }
        }
    })
}

pub fn save_reading_progress(
    db: &DbManager,
    payload: &SaveProgressPayload,
) -> AppResult<ReadingProgress> {
    if !payload.scroll_ratio.is_finite() {
        return Err(AppError::InvalidArgument("滚动比例无效".to_string()));
    }
    let ratio = payload.scroll_ratio.clamp(0.0, 1.0);
    let anchor = truncate_chars(&payload.anchor_snippet, 40);
    let now = now_millis();

    db.with_transaction(|tx| {
        let total_chapters: i64 = tx
            .query_row(
                "SELECT total_chapters FROM books WHERE id = ?1;",
                params![payload.book_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("未找到书籍：{}", payload.book_id)))?;

        let max_index = (total_chapters - 1).max(0);
        let chapter_index = payload.chapter_index.clamp(0, max_index);
        let read_percent = if total_chapters <= 0 {
            0.0
        } else {
            ((chapter_index as f64 + ratio) / total_chapters as f64).clamp(0.0, 1.0)
        };
        let status = if total_chapters > 0 && chapter_index >= max_index && ratio >= 0.98 {
            "finished"
        } else {
            "reading"
        };

        tx.execute(
            "INSERT INTO reading_progress (book_id, chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(book_id) DO UPDATE SET
                chapter_index = excluded.chapter_index,
                scroll_ratio = excluded.scroll_ratio,
                read_percent = excluded.read_percent,
                anchor_snippet = excluded.anchor_snippet,
                updated_at = excluded.updated_at;",
            params![payload.book_id, chapter_index, ratio, read_percent, anchor, now],
        )?;

        tx.execute(
            "UPDATE books SET reading_status = ?1, last_read_at = ?2, updated_at = ?2 WHERE id = ?3;",
            params![status, now, payload.book_id],
        )?;

        Ok(ReadingProgress {
            book_id: payload.book_id.clone(),
            chapter_index,
            scroll_ratio: ratio,
            read_percent,
            anchor_snippet: anchor,
            updated_at: now,
        })
    })
}

pub fn list_bookmarks(db: &DbManager, book_id: &str) -> AppResult<Vec<BookmarkItem>> {
    db.with_read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, book_id, chapter_index, chapter_title, scroll_ratio, excerpt, note, created_at
             FROM bookmarks
             WHERE book_id = ?1
             ORDER BY chapter_index ASC, scroll_ratio ASC, id ASC;",
        )?;
        let rows = stmt.query_map(params![book_id], |row| {
            Ok(BookmarkItem {
                id: row.get(0)?,
                book_id: row.get(1)?,
                chapter_index: row.get(2)?,
                chapter_title: row.get(3)?,
                scroll_ratio: row.get(4)?,
                excerpt: row.get(5)?,
                note: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    })
}

pub fn create_bookmark(
    db: &DbManager,
    payload: &CreateBookmarkPayload,
) -> AppResult<BookmarkItem> {
    if !payload.scroll_ratio.is_finite() {
        return Err(AppError::InvalidArgument("书签滚动比例无效".to_string()));
    }
    let ratio = payload.scroll_ratio.clamp(0.0, 1.0);
    let excerpt = truncate_chars(&payload.excerpt, 120);
    let note = payload
        .note
        .as_deref()
        .map(|s| truncate_chars(s, 300))
        .unwrap_or_default();
    let now = now_millis();

    db.with_write(|conn| {
        let chapter_title: String = conn
            .query_row(
                "SELECT title FROM chapters WHERE book_id = ?1 AND chapter_index = ?2;",
                params![payload.book_id, payload.chapter_index],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("书签目标章节不存在".to_string()))?;

        let final_excerpt = if excerpt.is_empty() {
            chapter_title.clone()
        } else {
            excerpt
        };
        let sync_id =
            generate_bookmark_sync_id(&payload.book_id, payload.chapter_index, &final_excerpt, now);

        conn.execute(
            "INSERT INTO bookmarks (book_id, chapter_index, chapter_title, scroll_ratio, excerpt, note, created_at, sync_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7);",
            params![
                payload.book_id,
                payload.chapter_index,
                chapter_title,
                ratio,
                final_excerpt,
                note,
                now,
                sync_id
            ],
        )?;
        let id = conn.last_insert_rowid();
        Ok(BookmarkItem {
            id,
            book_id: payload.book_id.clone(),
            chapter_index: payload.chapter_index,
            chapter_title,
            scroll_ratio: ratio,
            excerpt: final_excerpt,
            note,
            created_at: now,
        })
    })
}

pub fn update_bookmark_note(
    db: &DbManager,
    bookmark_id: i64,
    note: &str,
) -> AppResult<BookmarkItem> {
    let trimmed = truncate_chars(note, 300);
    let now = now_millis();
    db.with_write(|conn| {
        let affected = conn.execute(
            "UPDATE bookmarks SET note = ?1, updated_at = ?2 WHERE id = ?3;",
            params![trimmed, now, bookmark_id],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到书签：{bookmark_id}")));
        }
        let item = conn.query_row(
            "SELECT id, book_id, chapter_index, chapter_title, scroll_ratio, excerpt, note, created_at
             FROM bookmarks WHERE id = ?1;",
            params![bookmark_id],
            |row| {
                Ok(BookmarkItem {
                    id: row.get(0)?,
                    book_id: row.get(1)?,
                    chapter_index: row.get(2)?,
                    chapter_title: row.get(3)?,
                    scroll_ratio: row.get(4)?,
                    excerpt: row.get(5)?,
                    note: row.get(6)?,
                    created_at: row.get(7)?,
                })
            },
        )?;
        Ok(item)
    })
}

pub fn delete_bookmark(db: &DbManager, bookmark_id: i64) -> AppResult<()> {
    let now = now_millis();
    db.with_transaction(|tx| {
        let sync_id: Option<String> = tx
            .query_row(
                "SELECT sync_id FROM bookmarks WHERE id = ?1;",
                params![bookmark_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let affected =
            tx.execute("DELETE FROM bookmarks WHERE id = ?1;", params![bookmark_id])?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到书签：{bookmark_id}")));
        }
        if let Some(sid) = sync_id.as_deref() {
            crate::db::record_sync_tombstone(tx, "bookmark", sid, now)?;
        }
        Ok(())
    })
}

pub fn list_book_highlights(db: &DbManager, book_id: &str) -> AppResult<Vec<BookHighlight>> {
    db.with_read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, book_id, chapter_index, quote_text, prefix_context, suffix_context, color, note, created_at, updated_at
             FROM book_highlights
             WHERE book_id = ?1
             ORDER BY chapter_index ASC, created_at ASC, id ASC;",
        )?;
        let rows = stmt.query_map(params![book_id], map_highlight_row)?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    })
}

pub fn create_book_highlight(
    db: &DbManager,
    payload: &CreateHighlightPayload,
) -> AppResult<BookHighlight> {
    if payload.quote_text.trim().is_empty() {
        return Err(AppError::InvalidArgument("高亮摘录文本不能为空".to_string()));
    }
    if !is_valid_highlight_color(&payload.color) {
        return Err(AppError::InvalidArgument(format!(
            "不支持的高亮颜色：{}",
            payload.color
        )));
    }
    let quote_text = truncate_raw_prefix(&payload.quote_text, 2000);
    let prefix_context = truncate_raw_suffix(&payload.prefix_context, 64);
    let suffix_context = truncate_raw_prefix(&payload.suffix_context, 64);
    let note = payload
        .note
        .as_deref()
        .map(|s| truncate_chars(s, 500))
        .unwrap_or_default();
    let now = now_millis();
    let id = generate_highlight_id(&payload.book_id, payload.chapter_index, &quote_text, now);

    db.with_write(|conn| {
        let exists: i64 = conn.query_row(
            "SELECT COUNT(1) FROM chapters WHERE book_id = ?1 AND chapter_index = ?2;",
            params![payload.book_id, payload.chapter_index],
            |row| row.get(0),
        )?;
        if exists == 0 {
            return Err(AppError::NotFound("高亮目标章节不存在".to_string()));
        }

        conn.execute(
            "INSERT INTO book_highlights
                (id, book_id, chapter_index, quote_text, prefix_context, suffix_context, color, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9);",
            params![
                id,
                payload.book_id,
                payload.chapter_index,
                quote_text,
                prefix_context,
                suffix_context,
                payload.color,
                note,
                now
            ],
        )?;

        Ok(BookHighlight {
            id,
            book_id: payload.book_id.clone(),
            chapter_index: payload.chapter_index,
            quote_text,
            prefix_context,
            suffix_context,
            color: payload.color.clone(),
            note,
            created_at: now,
            updated_at: now,
        })
    })
}

pub fn update_book_highlight(
    db: &DbManager,
    highlight_id: &str,
    color: Option<&str>,
    note: Option<&str>,
) -> AppResult<BookHighlight> {
    if let Some(c) = color {
        if !is_valid_highlight_color(c) {
            return Err(AppError::InvalidArgument(format!("不支持的高亮颜色：{c}")));
        }
    }
    let normalized_note = note.map(|s| truncate_chars(s, 500));
    let now = now_millis();

    db.with_transaction(|tx| {
        let current = tx
            .query_row(
                "SELECT id, book_id, chapter_index, quote_text, prefix_context, suffix_context, color, note, created_at, updated_at
                 FROM book_highlights WHERE id = ?1;",
                params![highlight_id],
                map_highlight_row,
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound(format!("未找到高亮标注：{highlight_id}")))?;

        let next_color = color.unwrap_or(&current.color).to_string();
        let next_note = normalized_note.unwrap_or(current.note);

        tx.execute(
            "UPDATE book_highlights SET color = ?1, note = ?2, updated_at = ?3 WHERE id = ?4;",
            params![next_color, next_note, now, highlight_id],
        )?;

        Ok(BookHighlight {
            color: next_color,
            note: next_note,
            updated_at: now,
            ..current
        })
    })
}

pub fn delete_book_highlight(db: &DbManager, highlight_id: &str) -> AppResult<()> {
    let now = now_millis();
    db.with_transaction(|tx| {
        let affected = tx.execute(
            "DELETE FROM book_highlights WHERE id = ?1;",
            params![highlight_id],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到高亮标注：{highlight_id}")));
        }
        crate::db::record_sync_tombstone(tx, "highlight", highlight_id, now)?;
        Ok(())
    })
}

/// Howard Hinnant 公历日期转 Unix 纪元天数（1970-01-01 为 0）
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

pub(crate) fn format_date_from_days(days_since_epoch: i64) -> String {
    let (year, month, day) = civil_from_days(days_since_epoch);
    format!("{year:04}-{month:02}-{day:02}")
}

fn parse_date_to_days(raw: &str) -> Option<i64> {
    let mut parts = raw.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

#[cfg(windows)]
fn local_today_days() -> i64 {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;

    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    days_from_civil(st.wYear as i64, st.wMonth as u32, st.wDay as u32)
}

#[cfg(not(windows))]
fn local_today_days() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (secs / 86_400) as i64
}

pub fn record_reading_heartbeat(
    db: &DbManager,
    delta_seconds: i64,
    chapters_delta: i64,
) -> AppResult<()> {
    let stat_date = format_date_from_days(local_today_days());
    record_reading_heartbeat_on_date(db, &stat_date, delta_seconds, chapters_delta)
}

pub(crate) fn record_reading_heartbeat_on_date(
    db: &DbManager,
    stat_date: &str,
    delta_seconds: i64,
    chapters_delta: i64,
) -> AppResult<()> {
    if parse_date_to_days(stat_date).is_none() {
        return Err(AppError::InvalidArgument("统计日期格式无效".to_string()));
    }
    let clamped_secs = delta_seconds.clamp(0, 300);
    let clamped_chapters = chapters_delta.clamp(0, 50);
    if clamped_secs == 0 && clamped_chapters == 0 {
        return Ok(());
    }
    let now = now_millis();
    db.with_write(|conn| {
        conn.execute(
            "INSERT INTO daily_reading_stats (stat_date, duration_seconds, chapters_read, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(stat_date) DO UPDATE SET
                 duration_seconds = duration_seconds + excluded.duration_seconds,
                 chapters_read = chapters_read + excluded.chapters_read,
                 updated_at = excluded.updated_at;",
            params![stat_date, clamped_secs, clamped_chapters, now],
        )?;
        Ok(())
    })
}

pub fn get_reading_stats(db: &DbManager) -> AppResult<ReadingStatsSummary> {
    get_reading_stats_as_of(db, local_today_days())
}

pub(crate) fn get_reading_stats_as_of(
    db: &DbManager,
    today_days: i64,
) -> AppResult<ReadingStatsSummary> {
    let start_days = today_days - 13;
    let start_date = format_date_from_days(start_days);
    let today_date = format_date_from_days(today_days);

    db.with_read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT stat_date, duration_seconds, chapters_read
             FROM daily_reading_stats
             WHERE stat_date >= ?1 AND stat_date <= ?2;",
        )?;
        let rows = stmt.query_map(params![start_date, today_date], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        let mut recent_map: HashMap<String, (i64, i64)> = HashMap::new();
        for row in rows {
            let (date, secs, chs) = row?;
            recent_map.insert(date, (secs.max(0), chs.max(0)));
        }

        let mut last_14_days = Vec::with_capacity(14);
        for offset in 0..14 {
            let date = format_date_from_days(start_days + offset);
            let (duration_seconds, chapters_read) = recent_map.get(&date).copied().unwrap_or((0, 0));
            last_14_days.push(DailyReadingStat {
                date,
                duration_seconds,
                chapters_read,
            });
        }
        let today_seconds = last_14_days.last().map(|d| d.duration_seconds).unwrap_or(0);

        let total_seconds: i64 = conn.query_row(
            "SELECT COALESCE(SUM(duration_seconds), 0) FROM daily_reading_stats;",
            [],
            |row| row.get(0),
        )?;

        let mut streak_stmt = conn.prepare(
            "SELECT stat_date
             FROM daily_reading_stats
             WHERE duration_seconds > 0 AND stat_date <= ?1
             ORDER BY stat_date DESC;",
        )?;
        let active_dates = streak_stmt.query_map(params![today_date], |row| row.get::<_, String>(0))?;
        let mut current_streak_days: i64 = 0;
        let mut expected_day: Option<i64> = None;
        for row in active_dates {
            let date_str = row?;
            let Some(day_num) = parse_date_to_days(&date_str) else {
                continue;
            };
            match expected_day {
                None => {
                    // 今日未读但昨日已读时保留昨日连续天数，不提前清零
                    if day_num == today_days || day_num == today_days - 1 {
                        current_streak_days = 1;
                        expected_day = Some(day_num - 1);
                    } else {
                        break;
                    }
                }
                Some(exp) => {
                    if day_num == exp {
                        current_streak_days += 1;
                        expected_day = Some(exp - 1);
                    } else if day_num < exp {
                        break;
                    }
                }
            }
        }

        let finished_books_count: i64 = conn.query_row(
            "SELECT COUNT(1) FROM books WHERE reading_status = 'finished';",
            [],
            |row| row.get(0),
        )?;

        Ok(ReadingStatsSummary {
            today_seconds,
            total_seconds: total_seconds.max(0),
            current_streak_days,
            finished_books_count: finished_books_count.max(0),
            last_14_days,
        })
    })
}
