use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, BookAiMessage};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

static AI_MSG_SEQ: AtomicU64 = AtomicU64::new(0);

fn next_message_id(book_id: &str, role: &str, now: i64) -> String {
    let seq = AI_MSG_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut rand_buf = [0u8; 8];
    let _ = getrandom::fill(&mut rand_buf);
    let mut hasher = Sha256::new();
    hasher.update(book_id.as_bytes());
    hasher.update(b":");
    hasher.update(role.as_bytes());
    hasher.update(now.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(rand_buf);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(24);
    for byte in &digest[..12] {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub fn list_book_ai_messages(db: &DbManager, book_id: &str) -> AppResult<Vec<BookAiMessage>> {
    let clean_book_id = book_id.trim();
    if clean_book_id.is_empty() {
        return Err(AppError::InvalidArgument("书籍 ID 不能为空".to_string()));
    }
    db.with_read(|conn| {
        let mut stmt = conn.prepare(
            "SELECT id, book_id, chapter_index, role, content, quote_text, created_at
             FROM book_ai_messages
             WHERE book_id = ?1
             ORDER BY created_at ASC, rowid ASC;",
        )?;
        let rows = stmt.query_map(params![clean_book_id], |row| {
            Ok(BookAiMessage {
                id: row.get(0)?,
                book_id: row.get(1)?,
                chapter_index: row.get(2)?,
                role: row.get(3)?,
                content: row.get(4)?,
                quote_text: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    })
}

pub fn insert_book_ai_message(
    db: &DbManager,
    book_id: &str,
    chapter_index: i64,
    role: &str,
    content: &str,
    quote_text: &str,
) -> AppResult<BookAiMessage> {
    let clean_book_id = book_id.trim();
    if clean_book_id.is_empty() {
        return Err(AppError::InvalidArgument("书籍 ID 不能为空".to_string()));
    }
    if !matches!(role, "user" | "assistant") {
        return Err(AppError::InvalidArgument(format!("无效的消息角色：{role}")));
    }
    let clean_content = content.trim();
    if clean_content.is_empty() {
        return Err(AppError::InvalidArgument("消息内容不能为空".to_string()));
    }
    let safe_chapter = chapter_index.max(0);
    let clean_quote = quote_text.trim();
    let now = now_millis();
    let id = next_message_id(clean_book_id, role, now);

    db.with_write(|conn| {
        conn.execute(
            "INSERT INTO book_ai_messages (id, book_id, chapter_index, role, content, quote_text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7);",
            params![id, clean_book_id, safe_chapter, role, clean_content, clean_quote, now],
        )?;
        Ok(())
    })?;

    Ok(BookAiMessage {
        id,
        book_id: clean_book_id.to_string(),
        chapter_index: safe_chapter,
        role: role.to_string(),
        content: clean_content.to_string(),
        quote_text: clean_quote.to_string(),
        created_at: now,
    })
}

pub fn clear_book_ai_messages(db: &DbManager, book_id: &str) -> AppResult<usize> {
    let clean_book_id = book_id.trim();
    if clean_book_id.is_empty() {
        return Err(AppError::InvalidArgument("书籍 ID 不能为空".to_string()));
    }
    let now = now_millis();
    db.with_transaction(|tx| {
        let ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM book_ai_messages WHERE book_id = ?1;")?;
            let rows = stmt.query_map(params![clean_book_id], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let affected = tx.execute(
            "DELETE FROM book_ai_messages WHERE book_id = ?1;",
            params![clean_book_id],
        )?;
        for id in ids {
            crate::db::record_sync_tombstone(tx, "ai_message", &id, now)?;
        }
        Ok(affected)
    })
}
