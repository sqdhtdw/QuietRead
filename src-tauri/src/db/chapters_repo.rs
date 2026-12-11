use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{ChapterMeta, ChapterRecord};
use rusqlite::{params, Connection, OptionalExtension};

pub fn list_chapter_records_with_conn(
    conn: &Connection,
    book_id: &str,
) -> AppResult<Vec<ChapterRecord>> {
    let mut stmt = conn.prepare(
        "SELECT chapter_index, title, level, byte_start, byte_end, href, fragment, char_count
         FROM chapters
         WHERE book_id = ?1
         ORDER BY chapter_index ASC;",
    )?;
    let rows = stmt.query_map(params![book_id], |row| {
        Ok(ChapterRecord {
            chapter_index: row.get(0)?,
            title: row.get(1)?,
            level: row.get(2)?,
            byte_start: row.get(3)?,
            byte_end: row.get(4)?,
            href: row.get(5)?,
            fragment: row.get(6)?,
            char_count: row.get(7)?,
        })
    })?;
    let mut chapters = Vec::new();
    for row in rows {
        chapters.push(row?);
    }
    Ok(chapters)
}

pub fn list_chapter_records(db: &DbManager, book_id: &str) -> AppResult<Vec<ChapterRecord>> {
    db.with_read(|conn| list_chapter_records_with_conn(conn, book_id))
}

pub fn list_chapters_meta(db: &DbManager, book_id: &str) -> AppResult<Vec<ChapterMeta>> {
    db.with_read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT chapter_index, title, level, char_count, fragment
             FROM chapters
             WHERE book_id = ?1
             ORDER BY chapter_index ASC;",
        )?;
        let rows = stmt.query_map(params![book_id], |row| {
            Ok(ChapterMeta {
                chapter_index: row.get(0)?,
                title: row.get(1)?,
                level: row.get(2)?,
                char_count: row.get(3)?,
                fragment: row.get(4)?,
            })
        })?;
        let mut list = Vec::new();
        for row in rows {
            list.push(row?);
        }
        Ok(list)
    })
}

pub fn get_chapter_record(
    db: &DbManager,
    book_id: &str,
    chapter_index: i64,
) -> AppResult<ChapterRecord> {
    db.with_read(|conn| {
        conn.query_row(
            "SELECT chapter_index, title, level, byte_start, byte_end, href, fragment, char_count
             FROM chapters
             WHERE book_id = ?1 AND chapter_index = ?2;",
            params![book_id, chapter_index],
            |row| {
                Ok(ChapterRecord {
                    chapter_index: row.get(0)?,
                    title: row.get(1)?,
                    level: row.get(2)?,
                    byte_start: row.get(3)?,
                    byte_end: row.get(4)?,
                    href: row.get(5)?,
                    fragment: row.get(6)?,
                    char_count: row.get(7)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("未找到第 {} 章", chapter_index + 1)))
    })
}
