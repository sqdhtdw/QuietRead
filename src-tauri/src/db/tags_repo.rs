use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, TagItem};
use rusqlite::{params, OptionalExtension};

pub fn list_tags(db: &DbManager) -> AppResult<Vec<TagItem>> {
    db.with_read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT t.id, t.name, t.sort_order, COUNT(bt.book_id) AS book_count
             FROM tags t
             LEFT JOIN book_tags bt ON bt.tag_id = t.id
             GROUP BY t.id
             ORDER BY t.sort_order ASC, t.id ASC;",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(TagItem {
                id: row.get(0)?,
                name: row.get(1)?,
                sort_order: row.get(2)?,
                book_count: row.get(3)?,
            })
        })?;
        let mut tags = Vec::new();
        for row in rows {
            tags.push(row?);
        }
        Ok(tags)
    })
}

pub fn create_tag(db: &DbManager, name: &str) -> AppResult<TagItem> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 24 {
        return Err(AppError::InvalidArgument(
            "标签名称需为 1～24 个字符".to_string(),
        ));
    }
    let now = now_millis();
    db.with_write(|conn| {
        let exists: Option<i64> = conn
            .query_row(
                "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE;",
                params![trimmed],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Err(AppError::InvalidArgument(format!(
                "标签「{trimmed}」已存在"
            )));
        }
        let max_order: i64 =
            conn.query_row("SELECT COALESCE(MAX(sort_order), -1) FROM tags;", [], |r| {
                r.get(0)
            })?;
        let sort_order = max_order + 1;
        conn.execute(
            "INSERT INTO tags (name, sort_order, created_at) VALUES (?1, ?2, ?3);",
            params![trimmed, sort_order, now],
        )?;
        let id = conn.last_insert_rowid();
        Ok(TagItem {
            id,
            name: trimmed.to_string(),
            sort_order,
            book_count: 0,
        })
    })
}

pub fn rename_tag(db: &DbManager, tag_id: i64, name: &str) -> AppResult<TagItem> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 24 {
        return Err(AppError::InvalidArgument(
            "标签名称需为 1～24 个字符".to_string(),
        ));
    }
    db.with_write(|conn| {
        let conflict: Option<i64> = conn
            .query_row(
                "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE AND id != ?2;",
                params![trimmed, tag_id],
                |row| row.get(0),
            )
            .optional()?;
        if conflict.is_some() {
            return Err(AppError::InvalidArgument(format!(
                "标签「{trimmed}」已存在"
            )));
        }
        let affected = conn.execute(
            "UPDATE tags SET name = ?1 WHERE id = ?2;",
            params![trimmed, tag_id],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到标签：{tag_id}")));
        }
        let item = conn.query_row(
            "SELECT t.id, t.name, t.sort_order, COUNT(bt.book_id)
             FROM tags t
             LEFT JOIN book_tags bt ON bt.tag_id = t.id
             WHERE t.id = ?1
             GROUP BY t.id;",
            params![tag_id],
            |row| {
                Ok(TagItem {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    sort_order: row.get(2)?,
                    book_count: row.get(3)?,
                })
            },
        )?;
        Ok(item)
    })
}

pub fn delete_tag(db: &DbManager, tag_id: i64) -> AppResult<()> {
    db.with_write(|conn| {
        let affected = conn.execute("DELETE FROM tags WHERE id = ?1;", params![tag_id])?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到标签：{tag_id}")));
        }
        Ok(())
    })
}

pub fn set_book_tags(db: &DbManager, book_id: &str, tag_ids: &[i64]) -> AppResult<()> {
    db.with_transaction(|tx| {
        let book_exists: i64 = tx.query_row(
            "SELECT COUNT(1) FROM books WHERE id = ?1;",
            params![book_id],
            |r| r.get(0),
        )?;
        if book_exists == 0 {
            return Err(AppError::NotFound(format!("未找到书籍：{book_id}")));
        }

        tx.execute("DELETE FROM book_tags WHERE book_id = ?1;", params![book_id])?;
        let mut stmt = tx.prepare_cached(
            "INSERT OR IGNORE INTO book_tags (book_id, tag_id) VALUES (?1, ?2);",
        )?;
        for &tag_id in tag_ids {
            stmt.execute(params![book_id, tag_id])?;
        }
        Ok(())
    })
}
