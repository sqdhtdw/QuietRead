use crate::db::{settings_repo, DbManager};
use crate::error::{AppError, AppResult};
use crate::models::{
    cover_url_for, now_millis, BookDetail, BookMetaPatch, BookQuery, BookRecord, BookStatusCounts,
    BookSummary, NewBookRecord, NewChapter, ShelfGroupItem,
};
use regex::Regex;
use rusqlite::{params, types::Value, Connection, OptionalExtension, Row};
use std::collections::{HashMap, HashSet};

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
        group_name: row.get(21)?,
        group_updated_at: row.get(22)?,
    })
}

const BOOK_SELECT_COLS: &str = "id, title, author, description, format, file_hash, source_path,
    source_encoding, cache_path, cover_path, file_size, total_chars, total_chapters,
    chapter_rule_override, zh_convert_override, reading_status, is_pinned,
    last_read_at, added_at, updated_at, external_source_key, group_name, group_updated_at";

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
                      b.last_read_at, b.added_at, b.external_source_key, b.group_name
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
                group_name: row.get(14)?,
            })
        })
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("未找到书籍：{book_id}")))?;
    summary.tag_ids = load_book_tags(conn, book_id)?;
    Ok(summary)
}

fn build_book_filter_conditions(
    query: &BookQuery,
    include_status: bool,
) -> AppResult<(Vec<String>, Vec<Value>)> {
    let mut conditions = Vec::new();
    let mut values: Vec<Value> = Vec::new();

    if include_status {
        if let Some(status) = query
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all")
        {
            if !matches!(status, "unread" | "reading" | "finished") {
                return Err(AppError::InvalidArgument(format!("无效的阅读状态：{status}")));
            }
            conditions.push("b.reading_status = ?".to_string());
            values.push(Value::Text(status.to_string()));
        }
    }

    if query.ungrouped_only == Some(true) {
        conditions.push("b.group_name = ''".to_string());
    } else if let Some(group) = query
        .group_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        conditions.push("b.group_name = ?".to_string());
        values.push(Value::Text(group.to_string()));
    }

    if let Some(tag_id) = query.tag_id {
        conditions.push(
            "EXISTS (SELECT 1 FROM book_tags bt WHERE bt.book_id = b.id AND bt.tag_id = ?)"
                .to_string(),
        );
        values.push(Value::Integer(tag_id));
    }

    if let Some(kw) = query.keyword.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let escaped = kw
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        conditions.push(
            "(b.title LIKE ? ESCAPE '\\' COLLATE NOCASE OR b.author LIKE ? ESCAPE '\\' COLLATE NOCASE)"
                .to_string(),
        );
        values.push(Value::Text(pattern.clone()));
        values.push(Value::Text(pattern));
    }

    Ok((conditions, values))
}

pub fn get_books(db: &DbManager, query: &BookQuery) -> AppResult<Vec<BookSummary>> {
    db.with_read(|conn| {
        let (conditions, values) = build_book_filter_conditions(query, true)?;

        let order_clause = match query.sort_by.as_deref().unwrap_or("recent") {
            "added" => "b.is_pinned DESC, b.added_at DESC",
            "title" => "b.is_pinned DESC, b.title COLLATE NOCASE ASC",
            "progress" => {
                "b.is_pinned DESC, COALESCE(p.read_percent, 0.0) DESC, COALESCE(b.last_read_at, b.added_at) DESC"
            }
            _ => "b.is_pinned DESC, COALESCE(b.last_read_at, b.added_at) DESC",
        };

        let mut sql = String::from(
            "SELECT b.id, b.title, b.author, b.format, b.cover_path, b.total_chars,
                    b.total_chapters, b.reading_status, b.is_pinned,
                    COALESCE(p.chapter_index, 0), COALESCE(p.read_percent, 0.0),
                    b.last_read_at, b.added_at, b.external_source_key, b.group_name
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
                group_name: row.get(14)?,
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

pub fn get_book_status_counts(db: &DbManager, query: &BookQuery) -> AppResult<BookStatusCounts> {
    db.with_read(|conn| {
        let (conditions, values) = build_book_filter_conditions(query, false)?;
        let mut sql = String::from(
            "SELECT b.reading_status, COUNT(1) FROM books b",
        );
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" GROUP BY b.reading_status;");

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;

        let mut counts = BookStatusCounts::default();
        for row in rows {
            let (status, cnt) = row?;
            counts.all += cnt;
            match status.as_str() {
                "reading" => counts.reading = cnt,
                "unread" => counts.unread = cnt,
                "finished" => counts.finished = cnt,
                _ => {}
            }
        }
        Ok(counts)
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
            group_name: String::new(),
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

    let next_group_opt = match patch.group_name.as_deref() {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Some(String::new())
            } else {
                Some(settings_repo::normalize_shelf_group_name(trimmed)?)
            }
        }
        None => None,
    };

    let now = now_millis();
    db.with_transaction(|tx| {
        let current = get_book_record_with_conn(tx, book_id)?;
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
        let (group_name, group_updated_at) = match &next_group_opt {
            Some(next) if next != &current.group_name => (next.clone(), now),
            _ => (current.group_name.clone(), current.group_updated_at),
        };

        tx.execute(
            "UPDATE books
             SET title = ?1, author = ?2, description = ?3, reading_status = ?4,
                 chapter_rule_override = ?5, zh_convert_override = ?6,
                 group_name = ?7, group_updated_at = ?8, updated_at = ?9
             WHERE id = ?10;",
            params![
                title,
                author,
                description,
                reading_status,
                chapter_rule_override,
                zh_convert_override,
                group_name,
                group_updated_at,
                now,
                book_id
            ],
        )?;

        if !group_name.is_empty() {
            ensure_group_in_settings_tx(tx, &group_name, now)?;
        }
        Ok(())
    })?;

    get_book_detail(db, book_id)
}

fn ensure_group_in_settings_tx(conn: &Connection, name: &str, now: i64) -> AppResult<()> {
    let (mut groups, _) = settings_repo::get_shelf_groups_with_ts(conn)?;
    if !groups.iter().any(|g| g.eq_ignore_ascii_case(name)) {
        groups.push(name.to_string());
        settings_repo::set_shelf_groups_with_ts(conn, &groups, now)?;
    }
    Ok(())
}

pub fn list_shelf_groups(db: &DbManager) -> AppResult<Vec<ShelfGroupItem>> {
    db.with_read(|conn| {
        let (configured, _) = settings_repo::get_shelf_groups_with_ts(conn)?;
        let mut counts: HashMap<String, i64> = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT group_name, COUNT(1) FROM books WHERE group_name != '' GROUP BY group_name;",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (name, count) = row?;
                counts.insert(name, count);
            }
        }

        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for name in configured {
            let cnt = counts.get(&name).copied().unwrap_or(0);
            seen.insert(name.to_lowercase());
            result.push(ShelfGroupItem {
                name,
                book_count: cnt,
            });
        }
        let mut extras: Vec<(String, i64)> = counts
            .into_iter()
            .filter(|(name, _)| !seen.contains(&name.to_lowercase()))
            .collect();
        extras.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, count) in extras {
            result.push(ShelfGroupItem {
                name,
                book_count: count,
            });
        }
        Ok(result)
    })
}

pub fn create_shelf_group(db: &DbManager, name: &str) -> AppResult<Vec<String>> {
    let clean = settings_repo::normalize_shelf_group_name(name)?;
    let now = now_millis();
    db.with_transaction(|tx| {
        let (mut groups, _) = settings_repo::get_shelf_groups_with_ts(tx)?;
        if groups.iter().any(|g| g.eq_ignore_ascii_case(&clean)) {
            return Err(AppError::InvalidArgument(format!("分组「{clean}」已存在")));
        }
        groups.push(clean);
        settings_repo::set_shelf_groups_with_ts(tx, &groups, now)
    })
}

pub fn rename_shelf_group(
    db: &DbManager,
    old_name: &str,
    new_name: &str,
) -> AppResult<Vec<String>> {
    let old_clean = settings_repo::normalize_shelf_group_name(old_name)?;
    let new_clean = settings_repo::normalize_shelf_group_name(new_name)?;
    let now = now_millis();
    db.with_transaction(|tx| {
        let (mut groups, _) = settings_repo::get_shelf_groups_with_ts(tx)?;
        let same_ignore_case = old_clean.eq_ignore_ascii_case(&new_clean);
        if !same_ignore_case && groups.iter().any(|g| g.eq_ignore_ascii_case(&new_clean)) {
            return Err(AppError::InvalidArgument(format!("分组「{new_clean}」已存在")));
        }
        let mut found = false;
        for item in &mut groups {
            if item == &old_clean {
                *item = new_clean.clone();
                found = true;
            }
        }
        let affected = tx.execute(
            "UPDATE books
             SET group_name = ?1, group_updated_at = ?2, updated_at = ?2
             WHERE group_name = ?3;",
            params![new_clean, now, old_clean],
        )?;
        if !found && affected == 0 {
            return Err(AppError::NotFound(format!("未找到分组：{old_clean}")));
        }
        if !found {
            groups.push(new_clean);
        }
        settings_repo::set_shelf_groups_with_ts(tx, &groups, now)
    })
}

pub fn reorder_shelf_groups(db: &DbManager, ordered: &[String]) -> AppResult<Vec<String>> {
    let now = now_millis();
    db.with_transaction(|tx| {
        let (existing, _) = settings_repo::get_shelf_groups_with_ts(tx)?;
        let mut next = settings_repo::normalize_shelf_groups_list(ordered);
        let mut seen: HashSet<String> = next.iter().map(|s| s.to_lowercase()).collect();
        for old in existing {
            if seen.insert(old.to_lowercase()) {
                next.push(old);
            }
        }
        settings_repo::set_shelf_groups_with_ts(tx, &next, now)
    })
}

/// 删除分组（默认安全解散：原属该分组的书籍 group_name 置空归入「未分组」）
pub fn delete_shelf_group(db: &DbManager, name: &str) -> AppResult<Vec<String>> {
    let clean = settings_repo::normalize_shelf_group_name(name)?;
    let now = now_millis();
    db.with_transaction(|tx| {
        let (mut groups, _) = settings_repo::get_shelf_groups_with_ts(tx)?;
        groups.retain(|g| g != &clean);
        tx.execute(
            "UPDATE books
             SET group_name = '', group_updated_at = ?1, updated_at = ?1
             WHERE group_name = ?2;",
            params![now, clean],
        )?;
        settings_repo::set_shelf_groups_with_ts(tx, &groups, now)
    })
}

/// 单本或批量设置书籍所属分组（空串表示移至「未分组」）
pub fn set_books_group(
    db: &DbManager,
    book_ids: &[String],
    group_name: &str,
) -> AppResult<usize> {
    let trimmed = group_name.trim();
    let normalized = if trimmed.is_empty() {
        String::new()
    } else {
        settings_repo::normalize_shelf_group_name(trimmed)?
    };
    if book_ids.is_empty() {
        return Ok(0);
    }

    let now = now_millis();
    db.with_transaction(|tx| {
        if !normalized.is_empty() {
            ensure_group_in_settings_tx(tx, &normalized, now)?;
        }
        let mut updated = 0usize;
        for id in book_ids {
            let affected = tx.execute(
                "UPDATE books
                 SET group_name = ?1, group_updated_at = ?2, updated_at = ?2
                 WHERE id = ?3;",
                params![normalized, now, id],
            )?;
            updated += affected;
        }
        Ok(updated)
    })
}

/// 批量标记书籍阅读状态（标记为已读完 / 重置为未读 / 标记为在读）
pub fn batch_update_books_status(
    db: &DbManager,
    book_ids: &[String],
    reading_status: &str,
) -> AppResult<usize> {
    if !matches!(reading_status, "unread" | "reading" | "finished") {
        return Err(AppError::InvalidArgument(format!(
            "无效的阅读状态：{reading_status}"
        )));
    }
    if book_ids.is_empty() {
        return Ok(0);
    }

    let now = now_millis();
    db.with_transaction(|tx| {
        let mut updated = 0usize;
        for id in book_ids {
            let total_chapters: Option<i64> = tx
                .query_row(
                    "SELECT total_chapters FROM books WHERE id = ?1;",
                    params![id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(total) = total_chapters else {
                continue;
            };
            match reading_status {
                "finished" => {
                    let max_idx = (total - 1).max(0);
                    tx.execute(
                        "UPDATE books
                         SET reading_status = 'finished', last_read_at = ?1, updated_at = ?1
                         WHERE id = ?2;",
                        params![now, id],
                    )?;
                    tx.execute(
                        "INSERT INTO reading_progress (book_id, chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at)
                         VALUES (?1, ?2, 1.0, 1.0, '', ?3)
                         ON CONFLICT(book_id) DO UPDATE SET
                             chapter_index = excluded.chapter_index,
                             scroll_ratio = 1.0,
                             read_percent = 1.0,
                             updated_at = excluded.updated_at;",
                        params![id, max_idx, now],
                    )?;
                }
                "unread" => {
                    tx.execute(
                        "UPDATE books
                         SET reading_status = 'unread', last_read_at = NULL, updated_at = ?1
                         WHERE id = ?2;",
                        params![now, id],
                    )?;
                    tx.execute(
                        "INSERT INTO reading_progress (book_id, chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at)
                         VALUES (?1, 0, 0.0, 0.0, '', ?2)
                         ON CONFLICT(book_id) DO UPDATE SET
                             chapter_index = 0,
                             scroll_ratio = 0.0,
                             read_percent = 0.0,
                             anchor_snippet = '',
                             updated_at = excluded.updated_at;",
                        params![id, now],
                    )?;
                }
                _ => {
                    tx.execute(
                        "UPDATE books
                         SET reading_status = 'reading',
                             last_read_at = COALESCE(last_read_at, ?1),
                             updated_at = ?1
                         WHERE id = ?2;",
                        params![now, id],
                    )?;
                }
            }
            updated += 1;
        }
        Ok(updated)
    })
}

/// 更新单书封面相对路径并返回原封面相对路径与最新书籍详情
pub fn update_book_cover_path(
    db: &DbManager,
    book_id: &str,
    new_cover_path: Option<&str>,
) -> AppResult<(Option<String>, BookDetail)> {
    let now = now_millis();
    let old_cover = db.with_transaction(|tx| {
        let current = get_book_record_with_conn(tx, book_id)?;
        tx.execute(
            "UPDATE books SET cover_path = ?1, updated_at = ?2 WHERE id = ?3;",
            params![new_cover_path, now, book_id],
        )?;
        Ok(current.cover_path)
    })?;
    let detail = get_book_detail(db, book_id)?;
    Ok((old_cover, detail))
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
