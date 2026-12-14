use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, PurifyRule, PurifyRuleInput};
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension, Row};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

static PURIFY_SYNC_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn generate_purify_sync_id(scope: &str, name: &str, pattern: &str, now: i64) -> String {
    let seq = PURIFY_SYNC_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut rand_buf = [0u8; 8];
    let _ = getrandom::fill(&mut rand_buf);
    let mut hasher = Sha256::new();
    hasher.update(b"pr:");
    hasher.update(scope.as_bytes());
    hasher.update(b":");
    hasher.update(name.as_bytes());
    hasher.update(b":");
    hasher.update(pattern.as_bytes());
    hasher.update(b":");
    hasher.update(now.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(rand_buf);
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(24);
    for &byte in &digest[..12] {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn map_rule(row: &Row<'_>) -> rusqlite::Result<PurifyRule> {
    Ok(PurifyRule {
        id: row.get(0)?,
        name: row.get(1)?,
        pattern: row.get(2)?,
        replacement: row.get(3)?,
        is_regex: row.get::<_, i64>(4)? != 0,
        is_enabled: row.get::<_, i64>(5)? != 0,
        scope: row.get(6)?,
        book_id: row.get(7)?,
        priority: row.get(8)?,
        is_builtin: row.get::<_, i64>(9)? != 0,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

const RULE_SELECT_COLS: &str = "id, name, pattern, replacement, is_regex, is_enabled, scope, book_id, priority, is_builtin, created_at, updated_at";

pub fn list_purify_rules(db: &DbManager, book_id: Option<&str>) -> AppResult<Vec<PurifyRule>> {
    db.with_read(|conn| match book_id {
        Some(bid) => {
            let sql = format!(
                "SELECT {RULE_SELECT_COLS} FROM purify_rules
                 WHERE scope = 'global' OR (scope = 'book' AND book_id = ?1)
                 ORDER BY priority ASC, id ASC;"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![bid], map_rule)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }
        None => {
            let sql = format!(
                "SELECT {RULE_SELECT_COLS} FROM purify_rules
                 WHERE scope = 'global'
                 ORDER BY priority ASC, id ASC;"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], map_rule)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }
    })
}

pub fn list_active_rules_with_conn(
    conn: &Connection,
    book_id: Option<&str>,
) -> AppResult<Vec<PurifyRule>> {
    match book_id {
        Some(bid) => {
            let sql = format!(
                "SELECT {RULE_SELECT_COLS} FROM purify_rules
                 WHERE is_enabled = 1 AND (scope = 'global' OR (scope = 'book' AND book_id = ?1))
                 ORDER BY priority ASC, id ASC;"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![bid], map_rule)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }
        None => {
            let sql = format!(
                "SELECT {RULE_SELECT_COLS} FROM purify_rules
                 WHERE is_enabled = 1 AND scope = 'global'
                 ORDER BY priority ASC, id ASC;"
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], map_rule)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }
    }
}

pub fn list_active_rules(db: &DbManager, book_id: Option<&str>) -> AppResult<Vec<PurifyRule>> {
    db.with_read(|conn| list_active_rules_with_conn(conn, book_id))
}

pub fn save_purify_rule(db: &DbManager, input: &PurifyRuleInput) -> AppResult<PurifyRule> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::InvalidArgument(
            "规则名称需为 1～60 个字符".to_string(),
        ));
    }
    if input.pattern.is_empty() {
        return Err(AppError::InvalidArgument("匹配表达式不能为空".to_string()));
    }
    if input.is_regex {
        Regex::new(&input.pattern)
            .map_err(|e| AppError::InvalidRegex(format!("净化正则语法错误：{e}")))?;
    }
    let scope = input.scope.as_str();
    let book_id = match scope {
        "global" => None,
        "book" => {
            let bid = input
                .book_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::InvalidArgument("单书净化规则必须指定 bookId".to_string())
                })?;
            Some(bid.to_string())
        }
        _ => {
            return Err(AppError::InvalidArgument(format!(
                "无效的规则作用域：{scope}"
            )))
        }
    };

    let now = now_millis();
    db.with_write(|conn| {
        let id = match input.id {
            Some(rule_id) => {
                let affected = conn.execute(
                    "UPDATE purify_rules
                     SET name = ?1, pattern = ?2, replacement = ?3, is_regex = ?4,
                         is_enabled = ?5, scope = ?6, book_id = ?7, priority = ?8, updated_at = ?9
                     WHERE id = ?10;",
                    params![
                        name,
                        input.pattern,
                        input.replacement,
                        if input.is_regex { 1 } else { 0 },
                        if input.is_enabled { 1 } else { 0 },
                        scope,
                        book_id,
                        input.priority,
                        now,
                        rule_id
                    ],
                )?;
                if affected == 0 {
                    return Err(AppError::NotFound(format!("未找到净化规则：{rule_id}")));
                }
                rule_id
            }
            None => {
                let sync_id = generate_purify_sync_id(scope, name, &input.pattern, now);
                conn.execute(
                    "INSERT INTO purify_rules
                        (name, pattern, replacement, is_regex, is_enabled, scope, book_id, priority, is_builtin, created_at, updated_at, sync_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?9, ?10);",
                    params![
                        name,
                        input.pattern,
                        input.replacement,
                        if input.is_regex { 1 } else { 0 },
                        if input.is_enabled { 1 } else { 0 },
                        scope,
                        book_id,
                        input.priority,
                        now,
                        sync_id
                    ],
                )?;
                conn.last_insert_rowid()
            }
        };

        let sql = format!("SELECT {RULE_SELECT_COLS} FROM purify_rules WHERE id = ?1;");
        let rule = conn.query_row(&sql, params![id], map_rule)?;
        Ok(rule)
    })
}

pub fn toggle_purify_rule(db: &DbManager, rule_id: i64, is_enabled: bool) -> AppResult<()> {
    let now = now_millis();
    db.with_write(|conn| {
        let affected = conn.execute(
            "UPDATE purify_rules SET is_enabled = ?1, updated_at = ?2 WHERE id = ?3;",
            params![if is_enabled { 1 } else { 0 }, now, rule_id],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到净化规则：{rule_id}")));
        }
        Ok(())
    })
}

pub fn delete_purify_rule(db: &DbManager, rule_id: i64) -> AppResult<()> {
    let now = now_millis();
    db.with_transaction(|tx| {
        let sync_id: Option<String> = tx
            .query_row(
                "SELECT sync_id FROM purify_rules WHERE id = ?1;",
                params![rule_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let affected = tx.execute(
            "DELETE FROM purify_rules WHERE id = ?1;",
            params![rule_id],
        )?;
        if affected == 0 {
            return Err(AppError::NotFound(format!("未找到净化规则：{rule_id}")));
        }
        if let Some(sid) = sync_id.as_deref() {
            crate::db::record_sync_tombstone(tx, "purify_rule", sid, now)?;
        }
        Ok(())
    })
}
