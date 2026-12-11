use crate::error::AppResult;
use crate::models::now_millis;
use rusqlite::{params, Connection};

pub const CURRENT_SCHEMA_VERSION: i32 = 4;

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
        tx.pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION)?;
    }

    tx.commit()?;
    Ok(())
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
