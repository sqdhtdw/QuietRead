use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{
    now_millis, BookmarkItem, CreateBookmarkPayload, ReadingProgress, SaveProgressPayload,
};
use rusqlite::{params, OptionalExtension};

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.trim().chars().take(max_chars).collect()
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

        conn.execute(
            "INSERT INTO bookmarks (book_id, chapter_index, chapter_title, scroll_ratio, excerpt, note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7);",
            params![
                payload.book_id,
                payload.chapter_index,
                chapter_title,
                ratio,
                final_excerpt,
                note,
                now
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
    db.with_write(|conn| {
        let affected = conn.execute(
            "UPDATE bookmarks SET note = ?1 WHERE id = ?2;",
            params![trimmed, bookmark_id],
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
    db.with_write(|conn| {
        let affected =
            conn.execute("DELETE FROM bookmarks WHERE id = ?1;", params![bookmark_id])?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到书签：{bookmark_id}")));
        }
        Ok(())
    })
}
