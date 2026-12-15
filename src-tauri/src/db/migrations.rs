use crate::error::AppResult;
use crate::models::now_millis;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

pub const CURRENT_SCHEMA_VERSION: i32 = 7;

pub const REQUIRED_TABLES: &[&str] = &[
    "books",
    "tags",
    "book_tags",
    "chapters",
    "reading_progress",
    "bookmarks",
    "purify_rules",
    "app_settings",
];

const SCHEMA_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS books (
    id                    TEXT PRIMARY KEY,
    title                 TEXT NOT NULL,
    author                TEXT NOT NULL DEFAULT '',
    description           TEXT NOT NULL DEFAULT '',
    format                TEXT NOT NULL CHECK (format IN ('txt', 'epub')),
    file_hash             TEXT NOT NULL UNIQUE,
    source_path           TEXT NOT NULL,
    source_encoding       TEXT NOT NULL DEFAULT 'UTF-8',
    cache_path            TEXT NOT NULL,
    cover_path            TEXT,
    file_size             INTEGER NOT NULL DEFAULT 0,
    total_chars           INTEGER NOT NULL DEFAULT 0,
    total_chapters        INTEGER NOT NULL DEFAULT 0,
    chapter_rule_override TEXT,
    zh_convert_override   TEXT CHECK (zh_convert_override IN ('none', 't2s', 's2t')),
    reading_status        TEXT NOT NULL DEFAULT 'unread' CHECK (reading_status IN ('unread', 'reading', 'finished')),
    is_pinned             INTEGER NOT NULL DEFAULT 0 CHECK (is_pinned IN (0, 1)),
    last_read_at          INTEGER,
    added_at              INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_books_shelf_order
    ON books (is_pinned DESC, COALESCE(last_read_at, added_at) DESC);
CREATE INDEX IF NOT EXISTS idx_books_status
    ON books (reading_status);

CREATE TABLE IF NOT EXISTS tags (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS book_tags (
    book_id     TEXT NOT NULL,
    tag_id      INTEGER NOT NULL,
    PRIMARY KEY (book_id, tag_id),
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE,
    FOREIGN KEY (tag_id)  REFERENCES tags(id)  ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_book_tags_tag
    ON book_tags (tag_id);

CREATE TABLE IF NOT EXISTS chapters (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id        TEXT NOT NULL,
    chapter_index  INTEGER NOT NULL,
    title          TEXT NOT NULL,
    level          INTEGER NOT NULL DEFAULT 0,
    byte_start     INTEGER NOT NULL DEFAULT 0,
    byte_end       INTEGER NOT NULL DEFAULT 0,
    href           TEXT,
    fragment       TEXT,
    char_count     INTEGER NOT NULL DEFAULT 0,
    UNIQUE (book_id, chapter_index),
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_chapters_book_index
    ON chapters (book_id, chapter_index);

CREATE TABLE IF NOT EXISTS reading_progress (
    book_id         TEXT PRIMARY KEY,
    chapter_index   INTEGER NOT NULL DEFAULT 0,
    scroll_ratio    REAL NOT NULL DEFAULT 0.0 CHECK (scroll_ratio >= 0.0 AND scroll_ratio <= 1.0),
    read_percent    REAL NOT NULL DEFAULT 0.0 CHECK (read_percent >= 0.0 AND read_percent <= 1.0),
    anchor_snippet  TEXT NOT NULL DEFAULT '',
    updated_at      INTEGER NOT NULL,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS bookmarks (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id        TEXT NOT NULL,
    chapter_index  INTEGER NOT NULL,
    chapter_title  TEXT NOT NULL,
    scroll_ratio   REAL NOT NULL CHECK (scroll_ratio >= 0.0 AND scroll_ratio <= 1.0),
    excerpt        TEXT NOT NULL,
    note           TEXT NOT NULL DEFAULT '',
    created_at     INTEGER NOT NULL,
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_bookmarks_book_order
    ON bookmarks (book_id, chapter_index ASC, scroll_ratio ASC);

CREATE TABLE IF NOT EXISTS purify_rules (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL,
    pattern      TEXT NOT NULL,
    replacement  TEXT NOT NULL DEFAULT '',
    is_regex     INTEGER NOT NULL DEFAULT 1 CHECK (is_regex IN (0, 1)),
    is_enabled   INTEGER NOT NULL DEFAULT 1 CHECK (is_enabled IN (0, 1)),
    scope        TEXT NOT NULL DEFAULT 'global' CHECK (scope IN ('global', 'book')),
    book_id      TEXT,
    priority     INTEGER NOT NULL DEFAULT 100,
    is_builtin   INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    CHECK ((scope = 'global' AND book_id IS NULL) OR (scope = 'book' AND book_id IS NOT NULL)),
    FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_purify_scope_book
    ON purify_rules (scope, book_id, priority ASC);

CREATE TABLE IF NOT EXISTS app_settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL,
    updated_at  INTEGER NOT NULL
);
"#;

const BUILTIN_PURIFY_RULES: &[(&str, &str, i64)] = &[
    (
        "常见网文网址推广行",
        r"(?i)^\s*(?:请记住本书首发域名|本书首发|最新网址|手机版阅读网址|天才一秒记住|一秒记住|笔趣阁|手机阅读)[:：]?.*(?:https?://|www\.|\.(?:com|net|org|cn|cc|la|tw|xyz|info)).*$",
        10,
    ),
    (
        "常见收藏与无弹窗提示",
        r"^\s*(?:【[^】]*(?:无弹窗|手机站|最新章节|首发)[^】]*】|\([^)]*(?:无弹窗|笔趣阁|请收藏本站)[^)]*\)|（[^）]*(?:无弹窗|笔趣阁|请收藏本站)[^）]*）|请收藏本站[：:。！!]*|本章未完[，,]?点击下一页继续阅读[。！!…]*)\s*$",
        20,
    ),
    (
        "网页下载版权尾注",
        r"(?i)^\s*(?:附[:：]?本作品来自互联网|严禁任何形式转载|内容版权归作者所有|更多精彩(?:电子书|小说)请访问).*$",
        30,
    ),
];

pub fn run_migrations(conn: &mut Connection) -> AppResult<()> {
    let version: i32 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= CURRENT_SCHEMA_VERSION {
        return Ok(());
    }

    let tx = conn.transaction()?;
    if version < 1 {
        tx.execute_batch(SCHEMA_V1_SQL)?;

        let existing_builtins: i64 = tx.query_row(
            "SELECT COUNT(1) FROM purify_rules WHERE is_builtin = 1;",
            [],
            |row| row.get(0),
        )?;
        if existing_builtins == 0 {
            let now = now_millis();
            for (name, pattern, priority) in BUILTIN_PURIFY_RULES {
                tx.execute(
                    "INSERT INTO purify_rules
                        (name, pattern, replacement, is_regex, is_enabled, scope, book_id, priority, is_builtin, created_at, updated_at)
                     VALUES (?1, ?2, '', 1, 1, 'global', NULL, ?3, 1, ?4, ?4);",
                    params![name, pattern, priority, now],
                )?;
            }
        }

        tx.pragma_update(None, "user_version", 1)?;
    }

    if version < 2 {
        if !column_exists(&tx, "books", "external_source_key")? {
            tx.execute_batch("ALTER TABLE books ADD COLUMN external_source_key TEXT;")?;
        }
        tx.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_books_external_source_key
             ON books (external_source_key)
             WHERE external_source_key IS NOT NULL;",
        )?;
        tx.pragma_update(None, "user_version", 2)?;
    }

    if version < 3 {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS book_highlights (
                 id              TEXT PRIMARY KEY,
                 book_id         TEXT NOT NULL,
                 chapter_index   INTEGER NOT NULL,
                 quote_text      TEXT NOT NULL,
                 prefix_context  TEXT NOT NULL DEFAULT '',
                 suffix_context  TEXT NOT NULL DEFAULT '',
                 color           TEXT NOT NULL DEFAULT 'amber' CHECK (color IN ('amber', 'sage', 'rose')),
                 note            TEXT NOT NULL DEFAULT '',
                 created_at      INTEGER NOT NULL,
                 updated_at      INTEGER NOT NULL,
                 FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
             );

             CREATE INDEX IF NOT EXISTS idx_book_highlights_book_chapter
                 ON book_highlights (book_id, chapter_index);

             CREATE TABLE IF NOT EXISTS daily_reading_stats (
                 stat_date         TEXT PRIMARY KEY,
                 duration_seconds  INTEGER NOT NULL DEFAULT 0,
                 chapters_read     INTEGER NOT NULL DEFAULT 0,
                 updated_at        INTEGER NOT NULL
             );",
        )?;
        tx.pragma_update(None, "user_version", 3)?;
    }

    if version < 4 {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS book_ai_messages (
                 id             TEXT PRIMARY KEY,
                 book_id        TEXT NOT NULL,
                 chapter_index  INTEGER NOT NULL,
                 role           TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
                 content        TEXT NOT NULL,
                 quote_text     TEXT NOT NULL DEFAULT '',
                 created_at     INTEGER NOT NULL,
                 FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
             );

             CREATE INDEX IF NOT EXISTS idx_book_ai_messages_book_created
                 ON book_ai_messages (book_id, created_at);",
        )?;
        tx.pragma_update(None, "user_version", 4)?;
    }

    if version < 5 {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS sync_tombstones (
                 entity_type TEXT NOT NULL CHECK (entity_type IN ('bookmark', 'highlight', 'ai_message', 'purify_rule')),
                 entity_id   TEXT NOT NULL,
                 deleted_at  INTEGER NOT NULL,
                 PRIMARY KEY (entity_type, entity_id)
             );

             CREATE INDEX IF NOT EXISTS idx_sync_tombstones_deleted_at
                 ON sync_tombstones (deleted_at);",
        )?;

        if table_exists(&tx, "bookmarks")? {
            if !column_exists(&tx, "bookmarks", "sync_id")? {
                tx.execute_batch("ALTER TABLE bookmarks ADD COLUMN sync_id TEXT;")?;
            }
            if !column_exists(&tx, "bookmarks", "updated_at")? {
                tx.execute_batch(
                    "ALTER TABLE bookmarks ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;",
                )?;
                tx.execute(
                    "UPDATE bookmarks SET updated_at = created_at WHERE updated_at = 0;",
                    [],
                )?;
            }
            backfill_bookmark_sync_ids(&tx)?;
            tx.execute_batch(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_bookmarks_sync_id
                 ON bookmarks (sync_id)
                 WHERE sync_id IS NOT NULL;",
            )?;
        }

        if table_exists(&tx, "purify_rules")? {
            if !column_exists(&tx, "purify_rules", "sync_id")? {
                tx.execute_batch("ALTER TABLE purify_rules ADD COLUMN sync_id TEXT;")?;
            }
            backfill_purify_rule_sync_ids(&tx)?;
            tx.execute_batch(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_purify_rules_sync_id
                 ON purify_rules (sync_id)
                 WHERE sync_id IS NOT NULL;",
            )?;
        }

        tx.pragma_update(None, "user_version", 5)?;
    }

    if version < 6 {
        if table_exists(&tx, "books")? {
            if !column_exists(&tx, "books", "group_name")? {
                tx.execute_batch(
                    "ALTER TABLE books ADD COLUMN group_name TEXT NOT NULL DEFAULT '';",
                )?;
            }
            if !column_exists(&tx, "books", "group_updated_at")? {
                tx.execute_batch(
                    "ALTER TABLE books ADD COLUMN group_updated_at INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
            tx.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_books_group_name
                 ON books (group_name);",
            )?;
        }

        tx.pragma_update(None, "user_version", 6)?;
    }

    if version < 7 {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS book_ai_recaps (
                 book_id             TEXT PRIMARY KEY,
                 up_to_chapter_index INTEGER NOT NULL DEFAULT 0,
                 summary_text        TEXT NOT NULL DEFAULT '',
                 characters_json     TEXT NOT NULL DEFAULT '[]',
                 updated_at          INTEGER NOT NULL,
                 FOREIGN KEY (book_id) REFERENCES books(id) ON DELETE CASCADE
             );",
        )?;
        tx.pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION)?;
    }

    tx.commit()?;
    Ok(())
}

pub fn builtin_purify_rule_sync_id(name: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"builtin-purify:");
    hasher.update(name.as_bytes());
    let digest = hasher.finalize();
    format!("builtin-{}", hex_prefix(&digest, 8))
}

fn hex_prefix(digest: &[u8], byte_len: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(byte_len * 2);
    for &b in digest.iter().take(byte_len) {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn backfill_bookmark_sync_ids(conn: &Connection) -> AppResult<()> {
    let rows: Vec<(i64, String, i64, i64, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, book_id, chapter_index, created_at, excerpt
             FROM bookmarks
             WHERE sync_id IS NULL OR sync_id = '';",
        )?;
        let iter = stmt.query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?;
        iter.collect::<Result<Vec<_>, _>>()?
    };
    for (id, book_id, chapter_index, created_at, excerpt) in rows {
        let mut hasher = Sha256::new();
        hasher.update(b"bm-mig:");
        hasher.update(id.to_le_bytes());
        hasher.update(b":");
        hasher.update(book_id.as_bytes());
        hasher.update(b":");
        hasher.update(chapter_index.to_le_bytes());
        hasher.update(b":");
        hasher.update(created_at.to_le_bytes());
        hasher.update(b":");
        hasher.update(excerpt.as_bytes());
        let sync_id = hex_prefix(&hasher.finalize(), 12);
        conn.execute(
            "UPDATE bookmarks SET sync_id = ?1 WHERE id = ?2;",
            params![sync_id, id],
        )?;
    }
    Ok(())
}

fn backfill_purify_rule_sync_ids(conn: &Connection) -> AppResult<()> {
    let rows: Vec<(i64, String, String, i64, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT id, name, pattern, is_builtin, created_at
             FROM purify_rules
             WHERE sync_id IS NULL OR sync_id = '';",
        )?;
        let iter = stmt.query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?;
        iter.collect::<Result<Vec<_>, _>>()?
    };
    for (id, name, pattern, is_builtin, created_at) in rows {
        let sync_id = if is_builtin != 0 {
            builtin_purify_rule_sync_id(&name)
        } else {
            let mut hasher = Sha256::new();
            hasher.update(b"pr-mig:");
            hasher.update(id.to_le_bytes());
            hasher.update(b":");
            hasher.update(name.as_bytes());
            hasher.update(b":");
            hasher.update(pattern.as_bytes());
            hasher.update(b":");
            hasher.update(created_at.to_le_bytes());
            hex_prefix(&hasher.finalize(), 12)
        };
        conn.execute(
            "UPDATE purify_rules SET sync_id = ?1 WHERE id = ?2;",
            params![sync_id, id],
        )?;
    }
    Ok(())
}

fn table_exists(conn: &Connection, table: &str) -> AppResult<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(1) FROM sqlite_master WHERE type = 'table' AND name = ?1;",
        params![table],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> AppResult<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table});"))?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for name in rows {
        if name?.eq_ignore_ascii_case(column) {
            return Ok(true);
        }
    }
    Ok(false)
}
