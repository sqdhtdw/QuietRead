use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{
    cover_url_for, now_millis, BookDetail, BookMetaPatch, BookQuery, BookRecord, BookSummary,
    NewBookRecord, NewChapter,
};
use regex::Regex;
use rusqlite::{params, types::Value, Connection, OptionalExtension, Row};
use std::collections::HashMap;

fn map_book_record(row: &Row<'_>) -> rusqlite::Result<BookRecord> {
    Ok(BookRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        author: row.get(2)?,
        description: row.get(3)?,
        format: row.get(4)?,
        file_hash: row.get(5)?,
        source_path: row.get(6)?,
        source_encoding: row.get(7)?,
        cache_path: row.get(8)?,
        cover_path: row.get(9)?,
        file_size: row.get(10)?,
        total_chars: row.get(11)?,
        total_chapters: row.get(12)?,
        chapter_rule_override: row.get(13)?,
        zh_convert_override: row.get(14)?,
        reading_status: row.get(15)?,
        is_pinned: row.get::<_, i64>(16)? != 0,
        last_read_at: row.get(17)?,
        added_at: row.get(18)?,
        updated_at: row.get(19)?,
        external_source_key: row.get(20)?,
    })
}

const BOOK_SELECT_COLS: &str = "id, title, author, description, format, file_hash, source_path,
    source_encoding, cache_path, cover_path, file_size, total_chars, total_chapters,
    chapter_rule_override, zh_convert_override, reading_status, is_pinned,
    last_read_at, added_at, updated_at, external_source_key";

pub struct BookContentUpdate<'a> {
    pub book_id: &'a str,
    pub format: &'a str,
    pub file_hash: &'a str,
    pub source_path: &'a str,
    pub source_encoding: &'a str,
    pub cache_path: &'a str,
    pub cover_path: Option<&'a str>,
    pub file_size: i64,
    pub total_chars: i64,
    pub external_source_key: Option<&'a str>,
}

pub fn find_book_by_hash(db: &DbManager, file_hash: &str) -> AppResult<Option<BookSummary>> {
    db.with_read(|conn| {
        let id: Option<String> = conn
            .query_row(
                "SELECT id FROM books WHERE file_hash = ?1;",
                params![file_hash],
                |row| row.get(0),
            )
            .optional()?;
        match id {
            Some(book_id) => get_book_summary_with_conn(conn, &book_id).map(Some),
            None => Ok(None),
        }
    })
}

pub fn find_book_record_by_external_source_key(
    db: &DbManager,
    external_source_key: &str,
) -> AppResult<Option<BookRecord>> {
    let key = external_source_key.trim();
    if key.is_empty() {
        return Ok(None);
    }
    db.with_read(|conn| {
        let sql = format!("SELECT {BOOK_SELECT_COLS} FROM books WHERE external_source_key = ?1;");
        conn.query_row(&sql, params![key], map_book_record)
            .optional()
            .map_err(Into::into)
    })
}

pub fn find_book_record_by_source_path(
    db: &DbManager,
    source_path: &str,
) -> AppResult<Option<BookRecord>> {
    let normalized = source_path.trim().replace('/', "\\");
    if normalized.is_empty() {
        return Ok(None);
    }
    db.with_read(|conn| {
        let sql = format!(
            "SELECT {BOOK_SELECT_COLS} FROM books
             WHERE source_path != '' AND REPLACE(source_path, '/', '\\') = ?1 COLLATE NOCASE
             LIMIT 1;"
        );
        conn.query_row(&sql, params![normalized], map_book_record)
            .optional()
            .map_err(Into::into)
    })
}

pub fn get_book_summary(db: &DbManager, book_id: &str) -> AppResult<BookSummary> {
    db.with_read(|conn| get_book_summary_with_conn(conn, book_id))
}

pub fn bind_external_source_key(
    db: &DbManager,
    book_id: &str,
    external_source_key: &str,
) -> AppResult<BookSummary> {
    let now = now_millis();
    db.with_write(|conn| {
        conn.execute(
            "UPDATE books SET external_source_key = ?1, updated_at = ?2 WHERE id = ?3;",
            params![external_source_key, now, book_id],
        )?;
        Ok(())
    })?;
    get_book_summary(db, book_id)
}

pub fn get_book_record(db: &DbManager, book_id: &str) -> AppResult<BookRecord> {
    db.with_read(|conn| get_book_record_with_conn(conn, book_id))
}

pub fn get_book_record_with_conn(conn: &Connection, book_id: &str) -> AppResult<BookRecord> {
    let sql = format!("SELECT {BOOK_SELECT_COLS} FROM books WHERE id = ?1;");
    conn.query_row(&sql, params![book_id], map_book_record)
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("未找到书籍：{book_id}")))
}

fn load_tags_map(conn: &Connection) -> AppResult<HashMap<String, Vec<i64>>> {
    let mut stmt = conn.prepare("SELECT book_id, tag_id FROM book_tags ORDER BY tag_id ASC;")?;
    let mut map: HashMap<String, Vec<i64>> = HashMap::new();
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
    for row in rows {
        let (book_id, tag_id) = row?;
        map.entry(book_id).or_default().push(tag_id);
    }
    Ok(map)
}

fn load_book_tags(conn: &Connection, book_id: &str) -> AppResult<Vec<i64>> {
    let mut stmt =
        conn.prepare("SELECT tag_id FROM book_tags WHERE book_id = ?1 ORDER BY tag_id ASC;")?;
    let rows = stmt.query_map(params![book_id], |row| row.get::<_, i64>(0))?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row?);
    }
    Ok(ids)
}

fn get_book_summary_with_conn(conn: &Connection, book_id: &str) -> AppResult<BookSummary> {
    let sql = "SELECT b.id, b.title, b.author, b.format, b.cover_path, b.total_chars,
                      b.total_chapters, b.reading_status, b.is_pinned,
                      COALESCE(p.chapter_index, 0), COALESCE(p.read_percent, 0.0),
                      b.last_read_at, b.added_at, b.external_source_key
               FROM books b
               LEFT JOIN reading_progress p ON p.book_id = b.id
               WHERE b.id = ?1;";
    let mut summary = conn
        .query_row(sql, params![book_id], |row| {
            let id: String = row.get(0)?;
            let cover_path: Option<String> = row.get(4)?;
            Ok(BookSummary {
                cover_url: cover_url_for(&id, cover_path.as_deref()),
                id,
                title: row.get(1)?,
                author: row.get(2)?,
                format: row.get(3)?,
                total_chars: row.get(5)?,
                total_chapters: row.get(6)?,
                reading_status: row.get(7)?,
                is_pinned: row.get::<_, i64>(8)? != 0,
                current_chapter_index: row.get(9)?,
                read_percent: row.get(10)?,
                tag_ids: Vec::new(),
                last_read_at: row.get(11)?,
                added_at: row.get(12)?,
                external_source_key: row.get(13)?,
            })
        })
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("未找到书籍：{book_id}")))?;
    summary.tag_ids = load_book_tags(conn, book_id)?;
    Ok(summary)
}

pub fn get_books(db: &DbManager, query: &BookQuery) -> AppResult<Vec<BookSummary>> {
    db.with_read(|conn| {
        let mut conditions = Vec::new();
        let mut values: Vec<Value> = Vec::new();

        if let Some(status) = query.status.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
            if !matches!(status, "unread" | "reading" | "finished") {
                return Err(AppError::InvalidArgument(format!("无效的阅读状态：{status}")));
            }
            conditions.push("b.reading_status = ?".to_string());
            values.push(Value::Text(status.to_string()));
        }

        if let Some(tag_id) = query.tag_id {
            conditions.push(
                "EXISTS (SELECT 1 FROM book_tags bt WHERE bt.book_id = b.id AND bt.tag_id = ?)"
                    .to_string(),
            );
            values.push(Value::Integer(tag_id));
        }

        if let Some(kw) = query.keyword.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let escaped = kw.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            let pattern = format!("%{escaped}%");
            conditions.push(
                "(b.title LIKE ? ESCAPE '\\' COLLATE NOCASE OR b.author LIKE ? ESCAPE '\\' COLLATE NOCASE)"
                    .to_string(),
            );
            values.push(Value::Text(pattern.clone()));
            values.push(Value::Text(pattern));
        }

        let order_clause = match query.sort_by.as_deref().unwrap_or("recent") {
            "added" => "b.is_pinned DESC, b.added_at DESC",
            "title" => "b.is_pinned DESC, b.title COLLATE NOCASE ASC",
            _ => "b.is_pinned DESC, COALESCE(b.last_read_at, b.added_at) DESC",
        };

        let mut sql = String::from(
            "SELECT b.id, b.title, b.author, b.format, b.cover_path, b.total_chars,
                    b.total_chapters, b.reading_status, b.is_pinned,
                    COALESCE(p.chapter_index, 0), COALESCE(p.read_percent, 0.0),
                    b.last_read_at, b.added_at, b.external_source_key
             FROM books b
             LEFT JOIN reading_progress p ON p.book_id = b.id",
        );
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" ORDER BY ");
        sql.push_str(order_clause);
        sql.push(';');

        let tags_map = load_tags_map(conn)?;
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values), |row| {
            let id: String = row.get(0)?;
            let cover_path: Option<String> = row.get(4)?;
            Ok(BookSummary {
                cover_url: cover_url_for(&id, cover_path.as_deref()),
                id,
                title: row.get(1)?,
                author: row.get(2)?,
                format: row.get(3)?,
                total_chars: row.get(5)?,
                total_chapters: row.get(6)?,
                reading_status: row.get(7)?,
                is_pinned: row.get::<_, i64>(8)? != 0,
                current_chapter_index: row.get(9)?,
                read_percent: row.get(10)?,
                tag_ids: Vec::new(),
                last_read_at: row.get(11)?,
                added_at: row.get(12)?,
                external_source_key: row.get(13)?,
            })
        })?;

        let mut list = Vec::new();
        for row in rows {
            let mut item = row?;
            if let Some(ids) = tags_map.get(&item.id) {
                item.tag_ids = ids.clone();
            }
            list.push(item);
        }
        Ok(list)
    })
}

pub fn get_book_detail(db: &DbManager, book_id: &str) -> AppResult<BookDetail> {
    db.with_read(|conn| {
        let rec = get_book_record_with_conn(conn, book_id)?;
        let summary = get_book_summary_with_conn(conn, book_id)?;
        Ok(BookDetail {
            summary,
            description: rec.description,
            source_path: rec.source_path,
            source_encoding: rec.source_encoding,
            file_size: rec.file_size,
            chapter_rule_override: rec.chapter_rule_override,
            zh_convert_override: rec.zh_convert_override,
            updated_at: rec.updated_at,
        })
    })
}

pub fn insert_book_with_chapters(
    db: &DbManager,
    book: &NewBookRecord,
    chapters: &[NewChapter],
) -> AppResult<BookSummary> {
    let now = now_millis();
    db.with_transaction(|tx| {
        tx.execute(
            "INSERT INTO books (
                id, title, author, description, format, file_hash, source_path,
                source_encoding, cache_path, cover_path, file_size, total_chars,
                total_chapters, reading_status, is_pinned, last_read_at, added_at, updated_at,
                external_source_key
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12,
                ?13, 'unread', 0, NULL, ?14, ?14, ?15
             );",
            params![
                book.id,
                book.title,
                book.author,
                book.description,
                book.format,
                book.file_hash,
                book.source_path,
                book.source_encoding,
                book.cache_path,
                book.cover_path,
                book.file_size,
                book.total_chars,
                book.total_chapters,
                now,
                book.external_source_key
            ],
        )?;

        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO chapters (
                    book_id, chapter_index, title, level, byte_start, byte_end,
                    href, fragment, char_count
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9);",
            )?;
            for ch in chapters {
                stmt.execute(params![
                    book.id,
                    ch.chapter_index,
                    ch.title,
                    ch.level,
                    ch.byte_start,
                    ch.byte_end,
                    ch.href,
                    ch.fragment,
                    ch.char_count
                ])?;
            }
        }

        tx.execute(
            "INSERT INTO reading_progress (book_id, chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at)
             VALUES (?1, 0, 0.0, 0.0, '', ?2);",
            params![book.id, now],
        )?;

        Ok(BookSummary {
            id: book.id.clone(),
            title: book.title.clone(),
            author: book.author.clone(),
            format: book.format.clone(),
            cover_url: cover_url_for(&book.id, book.cover_path.as_deref()),
            total_chars: book.total_chars,
            total_chapters: book.total_chapters,
            reading_status: "unread".to_string(),
            is_pinned: false,
            current_chapter_index: 0,
            read_percent: 0.0,
            tag_ids: Vec::new(),
            last_read_at: None,
            added_at: now,
            external_source_key: book.external_source_key.clone(),
        })
    })
}

fn replace_chapters_and_remap_progress(
    tx: &Connection,
    book_id: &str,
    chapters: &[NewChapter],
    now: i64,
) -> AppResult<()> {
    let total_chapters = chapters.len() as i64;
    // 读取旧进度与旧章节标题以便重建索引后尽量保持位置
    let old_progress: Option<(i64, f64, f64, String)> = tx
        .query_row(
            "SELECT chapter_index, scroll_ratio, read_percent, anchor_snippet
             FROM reading_progress WHERE book_id = ?1;",
            params![book_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;

    let old_title: Option<String> = match &old_progress {
        Some((old_idx, _, _, _)) => tx
            .query_row(
                "SELECT title FROM chapters WHERE book_id = ?1 AND chapter_index = ?2;",
                params![book_id, old_idx],
                |row| row.get(0),
            )
            .optional()?,
        None => None,
    };

    tx.execute("DELETE FROM chapters WHERE book_id = ?1;", params![book_id])?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO chapters (
                book_id, chapter_index, title, level, byte_start, byte_end,
                href, fragment, char_count
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9);",
        )?;
        for ch in chapters {
            stmt.execute(params![
                book_id,
                ch.chapter_index,
                ch.title,
                ch.level,
                ch.byte_start,
                ch.byte_end,
                ch.href,
                ch.fragment,
                ch.char_count
            ])?;
        }
    }

    if let Some((_, old_ratio, old_percent, anchor)) = old_progress {
        let mapped_idx = old_title
            .as_deref()
            .and_then(|t| chapters.iter().find(|c| c.title == t).map(|c| c.chapter_index))
            .unwrap_or_else(|| {
                if total_chapters <= 1 {
                    0
                } else {
                    ((old_percent * total_chapters as f64).floor() as i64)
                        .clamp(0, total_chapters - 1)
                }
            });
        let new_percent = if total_chapters <= 0 {
            0.0
        } else {
            ((mapped_idx as f64 + old_ratio.clamp(0.0, 1.0)) / total_chapters as f64)
                .clamp(0.0, 1.0)
        };
        tx.execute(
            "UPDATE reading_progress
             SET chapter_index = ?1, read_percent = ?2, anchor_snippet = ?3, updated_at = ?4
             WHERE book_id = ?5;",
            params![mapped_idx, new_percent, anchor, now, book_id],
        )?;
    }

    Ok(())
}

pub fn replace_book_chapters_after_reparse(
    db: &DbManager,
    book_id: &str,
    source_encoding: &str,
    total_chars: i64,
    chapters: &[NewChapter],
) -> AppResult<BookDetail> {
    let now = now_millis();
    let total_chapters = chapters.len() as i64;

    db.with_transaction(|tx| {
        replace_chapters_and_remap_progress(tx, book_id, chapters, now)?;
        tx.execute(
            "UPDATE books
             SET source_encoding = ?1, total_chars = ?2, total_chapters = ?3, updated_at = ?4
             WHERE id = ?5;",
            params![source_encoding, total_chars, total_chapters, now, book_id],
        )?;
        Ok(())
    })?;

    get_book_detail(db, book_id)
}

/// 同书覆盖更新（保持主键、书签、标签、置顶、阅读状态、自定义元信息与既有封面不变）
pub fn replace_book_after_content_update(
    db: &DbManager,
    update: &BookContentUpdate<'_>,
    chapters: &[NewChapter],
) -> AppResult<BookSummary> {
    let now = now_millis();
    let total_chapters = chapters.len() as i64;

    db.with_transaction(|tx| {
        replace_chapters_and_remap_progress(tx, update.book_id, chapters, now)?;
        tx.execute(
            "UPDATE books
             SET format = ?1,
                 file_hash = ?2,
                 source_path = ?3,
                 source_encoding = ?4,
                 cache_path = ?5,
                 cover_path = ?6,
                 file_size = ?7,
                 total_chars = ?8,
                 total_chapters = ?9,
                 external_source_key = ?10,
                 updated_at = ?11
             WHERE id = ?12;",
            params![
                update.format,
                update.file_hash,
                update.source_path,
                update.source_encoding,
                update.cache_path,
                update.cover_path,
                update.file_size,
                update.total_chars,
                total_chapters,
                update.external_source_key,
                now,
                update.book_id,
            ],
        )?;
        Ok(())
    })?;

    get_book_summary(db, update.book_id)
}

pub fn update_book_meta(
    db: &DbManager,
    book_id: &str,
    patch: &BookMetaPatch,
) -> AppResult<BookDetail> {
    if let Some(status) = patch.reading_status.as_deref() {
        if !matches!(status, "unread" | "reading" | "finished") {
            return Err(AppError::InvalidArgument(format!("无效的阅读状态：{status}")));
        }
    }
    if let Some(Some(zh)) = patch.zh_convert_override.as_ref() {
        if !matches!(zh.as_str(), "none" | "t2s" | "s2t") {
            return Err(AppError::InvalidArgument(format!("无效的繁简模式：{zh}")));
        }
    }
    if let Some(Some(rule)) = patch.chapter_rule_override.as_ref() {
        let trimmed = rule.trim();
        if !trimmed.is_empty() {
            Regex::new(trimmed)
                .map_err(|e| AppError::InvalidRegex(format!("分章正则语法错误：{e}")))?;
        }
    }

    let now = now_millis();
    db.with_write(|conn| {
        let current = get_book_record_with_conn(conn, book_id)?;
        let title = match patch.title.as_deref() {
            Some(t) => {
                let trimmed = t.trim();
                if trimmed.is_empty() {
                    return Err(AppError::InvalidArgument("书名不能为空".to_string()));
                }
                trimmed.to_string()
            }
            None => current.title,
        };
        let author = patch
            .author
            .as_deref()
            .map(|s| s.trim().to_string())
            .unwrap_or(current.author);
        let description = patch
            .description
            .as_deref()
            .map(|s| s.trim().to_string())
            .unwrap_or(current.description);
        let reading_status = patch
            .reading_status
            .clone()
            .unwrap_or(current.reading_status);
        let chapter_rule_override = match &patch.chapter_rule_override {
            Some(Some(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            Some(_) => None,
            None => current.chapter_rule_override,
        };
        let zh_convert_override = match &patch.zh_convert_override {
            Some(opt) => opt.clone(),
            None => current.zh_convert_override,
        };

        conn.execute(
            "UPDATE books
             SET title = ?1, author = ?2, description = ?3, reading_status = ?4,
                 chapter_rule_override = ?5, zh_convert_override = ?6, updated_at = ?7
             WHERE id = ?8;",
            params![
                title,
                author,
                description,
                reading_status,
                chapter_rule_override,
                zh_convert_override,
                now,
                book_id
            ],
        )?;
        Ok(())
    })?;

    get_book_detail(db, book_id)
}

pub fn toggle_book_pin(db: &DbManager, book_id: &str) -> AppResult<bool> {
    let now = now_millis();
    db.with_write(|conn| {
        let current: Option<i64> = conn
            .query_row(
                "SELECT is_pinned FROM books WHERE id = ?1;",
                params![book_id],
                |row| row.get(0),
            )
            .optional()?;
        let next = match current {
            Some(0) => 1i64,
            Some(_) => 0i64,
            None => return Err(AppError::NotFound(format!("未找到书籍：{book_id}"))),
        };
        conn.execute(
            "UPDATE books SET is_pinned = ?1, updated_at = ?2 WHERE id = ?3;",
            params![next, now, book_id],
        )?;
        Ok(next != 0)
    })
}

pub fn delete_book_record(db: &DbManager, book_id: &str) -> AppResult<BookRecord> {
    db.with_write(|conn| {
        let rec = get_book_record_with_conn(conn, book_id)?;
        conn.execute("DELETE FROM books WHERE id = ?1;", params![book_id])?;
        Ok(rec)
    })
}
