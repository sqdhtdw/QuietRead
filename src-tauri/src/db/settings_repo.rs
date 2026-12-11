use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, AppSettings, AppSettingsPatch};
use rusqlite::{params, Connection};
use std::collections::HashMap;

fn load_settings_map(conn: &Connection) -> AppResult<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT key, value FROM app_settings;")?;
    let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    let mut map = HashMap::new();
    for row in rows {
        let (k, v) = row?;
        map.insert(k, v);
    }
    Ok(map)
}

fn parse_key<T: serde::de::DeserializeOwned>(map: &HashMap<String, String>, key: &str, default: T) -> T {
    map.get(key)
        .and_then(|raw| serde_json::from_str::<T>(raw).ok())
        .unwrap_or(default)
}

pub fn get_app_settings(db: &DbManager) -> AppResult<AppSettings> {
    db.with_read(get_app_settings_with_conn)
}

pub fn get_app_settings_with_conn(conn: &Connection) -> AppResult<AppSettings> {
    let map = load_settings_map(conn)?;
    let d = AppSettings::default();
    Ok(AppSettings {
        theme: parse_key(&map, "theme", d.theme),
        font_family: parse_key(&map, "fontFamily", d.font_family),
        font_size: parse_key(&map, "fontSize", d.font_size).clamp(12.0, 36.0),
        font_weight: parse_key(&map, "fontWeight", d.font_weight).clamp(300, 700),
        line_height: parse_key(&map, "lineHeight", d.line_height).clamp(1.2, 2.8),
        paragraph_spacing: parse_key(&map, "paragraphSpacing", d.paragraph_spacing).clamp(0.0, 40.0),
        first_line_indent: parse_key(&map, "firstLineIndent", d.first_line_indent).clamp(0.0, 4.0),
        content_width: parse_key(&map, "contentWidth", d.content_width).clamp(480.0, 1200.0),
        page_padding_x: parse_key(&map, "pagePaddingX", d.page_padding_x).clamp(16.0, 120.0),
        zh_convert: parse_key(&map, "zhConvert", d.zh_convert),
        fix_line_breaks: parse_key(&map, "fixLineBreaks", d.fix_line_breaks),
        window_opacity: parse_key(&map, "windowOpacity", d.window_opacity).clamp(0.35, 1.0),
        always_on_top: parse_key(&map, "alwaysOnTop", d.always_on_top),
        close_behavior: parse_key(&map, "closeBehavior", d.close_behavior),
        boss_key_enabled: parse_key(&map, "bossKeyEnabled", d.boss_key_enabled),
        boss_key_shortcut: parse_key(&map, "bossKeyShortcut", d.boss_key_shortcut),
        auto_restore_last_book: parse_key(&map, "autoRestoreLastBook", d.auto_restore_last_book),
        last_book_id: parse_key(&map, "lastBookId", d.last_book_id),
        ignored_update_version: parse_key(&map, "ignoredUpdateVersion", d.ignored_update_version),
    })
}

fn upsert_json<T: serde::Serialize>(
    conn: &Connection,
    key: &str,
    val: &T,
    now: i64,
) -> AppResult<()> {
    let encoded = serde_json::to_string(val)?;
    conn.execute(
        "INSERT INTO app_settings (key, value, updated_at)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at;",
        params![key, encoded, now],
    )?;
    Ok(())
}

pub fn update_app_settings(db: &DbManager, patch: &AppSettingsPatch) -> AppResult<AppSettings> {
    if let Some(theme) = patch.theme.as_deref() {
        if !matches!(theme, "paper" | "sepia" | "sage" | "ink") {
            return Err(AppError::InvalidArgument(format!("不支持的主题：{theme}")));
        }
    }
    if let Some(zh) = patch.zh_convert.as_deref() {
        if !matches!(zh, "none" | "t2s" | "s2t") {
            return Err(AppError::InvalidArgument(format!("无效的繁简模式：{zh}")));
        }
    }
    if let Some(cb) = patch.close_behavior.as_deref() {
        if !matches!(cb, "exit" | "tray") {
            return Err(AppError::InvalidArgument(format!("无效的关闭行为：{cb}")));
        }
    }

    let now = now_millis();
    db.with_transaction(|tx| {
        if let Some(v) = &patch.theme {
            upsert_json(tx, "theme", v, now)?;
        }
        if let Some(v) = &patch.font_family {
            upsert_json(tx, "fontFamily", v, now)?;
        }
        if let Some(v) = patch.font_size {
            upsert_json(tx, "fontSize", &v.clamp(12.0, 36.0), now)?;
        }
        if let Some(v) = patch.font_weight {
            upsert_json(tx, "fontWeight", &v.clamp(300, 700), now)?;
        }
        if let Some(v) = patch.line_height {
            upsert_json(tx, "lineHeight", &v.clamp(1.2, 2.8), now)?;
        }
        if let Some(v) = patch.paragraph_spacing {
            upsert_json(tx, "paragraphSpacing", &v.clamp(0.0, 40.0), now)?;
        }
        if let Some(v) = patch.first_line_indent {
            upsert_json(tx, "firstLineIndent", &v.clamp(0.0, 4.0), now)?;
        }
        if let Some(v) = patch.content_width {
            upsert_json(tx, "contentWidth", &v.clamp(480.0, 1200.0), now)?;
        }
        if let Some(v) = patch.page_padding_x {
            upsert_json(tx, "pagePaddingX", &v.clamp(16.0, 120.0), now)?;
        }
        if let Some(v) = &patch.zh_convert {
            upsert_json(tx, "zhConvert", v, now)?;
        }
        if let Some(v) = patch.fix_line_breaks {
            upsert_json(tx, "fixLineBreaks", &v, now)?;
        }
        if let Some(v) = patch.window_opacity {
            upsert_json(tx, "windowOpacity", &v.clamp(0.35, 1.0), now)?;
        }
        if let Some(v) = patch.always_on_top {
            upsert_json(tx, "alwaysOnTop", &v, now)?;
        }
        if let Some(v) = &patch.close_behavior {
            upsert_json(tx, "closeBehavior", v, now)?;
        }
        if let Some(v) = patch.boss_key_enabled {
            upsert_json(tx, "bossKeyEnabled", &v, now)?;
        }
        if let Some(v) = &patch.boss_key_shortcut {
            upsert_json(tx, "bossKeyShortcut", v, now)?;
        }
        if let Some(v) = patch.auto_restore_last_book {
            upsert_json(tx, "autoRestoreLastBook", &v, now)?;
        }
        if let Some(v) = &patch.last_book_id {
            upsert_json(tx, "lastBookId", v, now)?;
        }
        if let Some(v) = &patch.ignored_update_version {
            upsert_json(tx, "ignoredUpdateVersion", &v.trim(), now)?;
        }
        get_app_settings_with_conn(tx)
    })
}

pub fn reset_reader_settings(db: &DbManager) -> AppResult<AppSettings> {
    let d = AppSettings::default();
    let patch = AppSettingsPatch {
        theme: Some(d.theme),
        font_family: Some(d.font_family),
        font_size: Some(d.font_size),
        font_weight: Some(d.font_weight),
        line_height: Some(d.line_height),
        paragraph_spacing: Some(d.paragraph_spacing),
        first_line_indent: Some(d.first_line_indent),
        content_width: Some(d.content_width),
        page_padding_x: Some(d.page_padding_x),
        zh_convert: Some(d.zh_convert),
        ..Default::default()
    };
    update_app_settings(db, &patch)
}
