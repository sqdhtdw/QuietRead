use crate::db::DbManager;
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, AppSettings, AppSettingsPatch, DEFAULT_AI_SYSTEM_PROMPT};
use crate::system::secret;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

pub const MAX_SHELF_GROUP_NAME_CHARS: usize = 30;

pub fn normalize_shelf_group_name(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    let char_len = trimmed.chars().count();
    if char_len == 0 || char_len > MAX_SHELF_GROUP_NAME_CHARS {
        return Err(AppError::InvalidArgument(format!(
            "分组名称需为 1～{MAX_SHELF_GROUP_NAME_CHARS} 个字符"
        )));
    }
    Ok(trimmed.to_string())
}

pub fn normalize_shelf_groups_list(raw: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        let len = trimmed.chars().count();
        if len == 0 || len > MAX_SHELF_GROUP_NAME_CHARS {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn get_shelf_groups_with_ts(conn: &Connection) -> AppResult<(Vec<String>, i64)> {
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT value, updated_at FROM app_settings WHERE key = 'shelfGroups';",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((raw, ts)) = row else {
        return Ok((Vec::new(), 0));
    };
    let parsed: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
    Ok((normalize_shelf_groups_list(&parsed), ts.max(0)))
}

pub fn set_shelf_groups_with_ts(
    conn: &Connection,
    groups: &[String],
    ts: i64,
) -> AppResult<Vec<String>> {
    let normalized = normalize_shelf_groups_list(groups);
    upsert_json(conn, "shelfGroups", &normalized, ts.max(0))?;
    Ok(normalized)
}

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
    let has_reading_mode_key = map.contains_key("readingMode");
    let resolved_reading_mode = {
        let mode = parse_key(&map, "readingMode", d.reading_mode.clone());
        if is_valid_reading_mode(&mode) {
            mode
        } else {
            d.reading_mode.clone()
        }
    };
    let resolved_page_turn_mode = {
        if let Some(raw) = map.get("pageTurnMode") {
            let parsed = serde_json::from_str::<String>(raw).unwrap_or_default();
            if is_valid_page_turn_mode(&parsed) {
                parsed
            } else {
                d.page_turn_mode.clone()
            }
        } else if has_reading_mode_key {
            // 兼容旧版数据库缺失 pageTurnMode 字段：根据已有 readingMode 平滑推导
            if resolved_reading_mode == "scroll" {
                "scroll".to_string()
            } else {
                "slide".to_string()
            }
        } else {
            d.page_turn_mode.clone()
        }
    };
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
        reading_mode: resolved_reading_mode,
        page_turn_mode: resolved_page_turn_mode,
        auto_scroll_speed: {
            let speed = parse_key(&map, "autoScrollSpeed", d.auto_scroll_speed);
            if speed.is_finite() {
                speed.clamp(15.0, 240.0)
            } else {
                d.auto_scroll_speed
            }
        },
        auto_flip_interval_sec: parse_key(&map, "autoFlipIntervalSec", d.auto_flip_interval_sec)
            .clamp(2, 60),
        follow_system_theme: parse_key(&map, "followSystemTheme", d.follow_system_theme),
        day_theme: {
            let t = parse_key(&map, "dayTheme", d.day_theme.clone());
            if is_valid_day_theme(&t) {
                t
            } else {
                d.day_theme
            }
        },
        night_theme: {
            let t = parse_key(&map, "nightTheme", d.night_theme.clone());
            if is_valid_theme(&t) {
                t
            } else {
                d.night_theme
            }
        },
        mini_window_width: parse_key(&map, "miniWindowWidth", d.mini_window_width).clamp(280, 900),
        mini_window_height: parse_key(&map, "miniWindowHeight", d.mini_window_height)
            .clamp(160, 720),
        mini_window_opacity: parse_key(&map, "miniWindowOpacity", d.mini_window_opacity)
            .clamp(30, 100),
        mini_window_always_on_top: parse_key(
            &map,
            "miniWindowAlwaysOnTop",
            d.mini_window_always_on_top,
        ),
        mini_auto_fade: parse_key(&map, "miniAutoFade", d.mini_auto_fade),
        mini_idle_opacity: {
            let v = parse_key(&map, "miniIdleOpacity", d.mini_idle_opacity);
            if v.is_finite() {
                v.clamp(0.15, 0.60)
            } else {
                d.mini_idle_opacity
            }
        },
        mini_stealth_code_mode: parse_key(&map, "miniStealthCodeMode", d.mini_stealth_code_mode),
        window_opacity: parse_key(&map, "windowOpacity", d.window_opacity).clamp(0.35, 1.0),
        always_on_top: parse_key(&map, "alwaysOnTop", d.always_on_top),
        close_behavior: parse_key(&map, "closeBehavior", d.close_behavior),
        boss_key_enabled: parse_key(&map, "bossKeyEnabled", d.boss_key_enabled),
        boss_key_shortcut: parse_key(&map, "bossKeyShortcut", d.boss_key_shortcut),
        auto_restore_last_book: parse_key(&map, "autoRestoreLastBook", d.auto_restore_last_book),
        last_book_id: parse_key(&map, "lastBookId", d.last_book_id),
        ignored_update_version: parse_key(&map, "ignoredUpdateVersion", d.ignored_update_version),
        watch_folder_enabled: parse_key(&map, "watchFolderEnabled", d.watch_folder_enabled),
        watch_folder_path: parse_key(&map, "watchFolderPath", d.watch_folder_path),
        tomato_bridge_mode: parse_key(&map, "tomatoBridgeMode", d.tomato_bridge_mode),
        tomato_exe_path: parse_key(&map, "tomatoExePath", d.tomato_exe_path),
        tomato_server_url: parse_key(&map, "tomatoServerUrl", d.tomato_server_url),
        tomato_password: secret::decrypt_secret(&parse_key(
            &map,
            "tomatoPassword",
            d.tomato_password,
        )),
        tomato_output_format: parse_key(&map, "tomatoOutputFormat", d.tomato_output_format),
        opds_base_url: parse_key(&map, "opdsBaseUrl", d.opds_base_url),
        opds_username: parse_key(&map, "opdsUsername", d.opds_username),
        opds_password: secret::decrypt_secret(&parse_key(
            &map,
            "opdsPassword",
            d.opds_password,
        )),
        tts_engine: {
            let engine = parse_key(&map, "ttsEngine", d.tts_engine.clone());
            if is_valid_tts_engine(&engine) {
                engine
            } else {
                d.tts_engine
            }
        },
        tts_edge_voice: {
            let voice = parse_key(&map, "ttsEdgeVoice", d.tts_edge_voice.clone());
            let trimmed = voice.trim();
            if trimmed.is_empty() {
                d.tts_edge_voice
            } else {
                trimmed.to_string()
            }
        },
        tts_custom_url: parse_key(&map, "ttsCustomUrl", d.tts_custom_url),
        tts_custom_key: secret::decrypt_secret(&parse_key(
            &map,
            "ttsCustomKey",
            d.tts_custom_key,
        )),
        tts_custom_model: parse_key(&map, "ttsCustomModel", d.tts_custom_model),
        tts_custom_voice: parse_key(&map, "ttsCustomVoice", d.tts_custom_voice),
        ai_base_url: parse_key(&map, "aiBaseUrl", d.ai_base_url),
        ai_api_key: secret::decrypt_secret(&parse_key(&map, "aiApiKey", d.ai_api_key)),
        ai_model: parse_key(&map, "aiModel", d.ai_model),
        ai_system_prompt: {
            let prompt = parse_key(&map, "aiSystemPrompt", d.ai_system_prompt);
            if prompt.trim().is_empty() {
                DEFAULT_AI_SYSTEM_PROMPT.to_string()
            } else {
                prompt
            }
        },
        webdav_enabled: parse_key(&map, "webdavEnabled", d.webdav_enabled),
        webdav_url: parse_key(&map, "webdavUrl", d.webdav_url),
        webdav_username: parse_key(&map, "webdavUsername", d.webdav_username),
        webdav_password: secret::decrypt_secret(&parse_key(
            &map,
            "webdavPassword",
            d.webdav_password,
        )),
        webdav_sync_books: parse_key(&map, "webdavSyncBooks", d.webdav_sync_books),
        webdav_last_sync_at: parse_key(&map, "webdavLastSyncAt", d.webdav_last_sync_at).max(0),
        shelf_groups: normalize_shelf_groups_list(&parse_key(
            &map,
            "shelfGroups",
            d.shelf_groups,
        )),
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
        if !is_valid_theme(theme) {
            return Err(AppError::InvalidArgument(format!("不支持的主题：{theme}")));
        }
    }
    if let Some(day_theme) = patch.day_theme.as_deref() {
        if !is_valid_day_theme(day_theme) {
            return Err(AppError::InvalidArgument(format!(
                "不支持的日间主题：{day_theme}"
            )));
        }
    }
    if let Some(night_theme) = patch.night_theme.as_deref() {
        if !is_valid_theme(night_theme) {
            return Err(AppError::InvalidArgument(format!(
                "不支持的夜间主题：{night_theme}"
            )));
        }
    }
    if let Some(zh) = patch.zh_convert.as_deref() {
        if !matches!(zh, "none" | "t2s" | "s2t") {
            return Err(AppError::InvalidArgument(format!("无效的繁简模式：{zh}")));
        }
    }
    if let Some(mode) = patch.reading_mode.as_deref() {
        if !is_valid_reading_mode(mode) {
            return Err(AppError::InvalidArgument(format!("无效的阅读模式：{mode}")));
        }
    }
    if let Some(mode) = patch.page_turn_mode.as_deref() {
        if !is_valid_page_turn_mode(mode) {
            return Err(AppError::InvalidArgument(format!("无效的翻页模式：{mode}")));
        }
    }
    if let Some(speed) = patch.auto_scroll_speed {
        if !speed.is_finite() {
            return Err(AppError::InvalidArgument("自动滚屏速度无效".to_string()));
        }
    }
    if let Some(idle_op) = patch.mini_idle_opacity {
        if !idle_op.is_finite() {
            return Err(AppError::InvalidArgument("小窗失焦透明度无效".to_string()));
        }
    }
    if let Some(cb) = patch.close_behavior.as_deref() {
        if !matches!(cb, "exit" | "tray") {
            return Err(AppError::InvalidArgument(format!("无效的关闭行为：{cb}")));
        }
    }
    if let Some(mode) = patch.tomato_bridge_mode.as_deref() {
        if !matches!(mode, "managed" | "external") {
            return Err(AppError::InvalidArgument(format!("无效的桥接模式：{mode}")));
        }
    }
    if let Some(fmt) = patch.tomato_output_format.as_deref() {
        if !matches!(fmt, "epub" | "txt") {
            return Err(AppError::InvalidArgument(format!("无效的下载格式：{fmt}")));
        }
    }
    if let Some(url) = patch.tomato_server_url.as_deref() {
        let trimmed = url.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with("http://")
            && !trimmed.starts_with("https://")
        {
            return Err(AppError::InvalidArgument(
                "服务地址需以 http:// 或 https:// 开头".to_string(),
            ));
        }
    }
    if let Some(url) = patch.opds_base_url.as_deref() {
        let trimmed = url.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with("http://")
            && !trimmed.starts_with("https://")
        {
            return Err(AppError::InvalidArgument(
                "OPDS 目录地址需以 http:// 或 https:// 开头".to_string(),
            ));
        }
    }
    if let Some(engine) = patch.tts_engine.as_deref() {
        if !is_valid_tts_engine(engine) {
            return Err(AppError::InvalidArgument(format!("无效的听书引擎：{engine}")));
        }
    }
    if let Some(url) = patch.tts_custom_url.as_deref() {
        let trimmed = url.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with("http://")
            && !trimmed.starts_with("https://")
        {
            return Err(AppError::InvalidArgument(
                "自定义 TTS 接口地址需以 http:// 或 https:// 开头".to_string(),
            ));
        }
    }
    if let Some(url) = patch.ai_base_url.as_deref() {
        let trimmed = url.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with("http://")
            && !trimmed.starts_with("https://")
        {
            return Err(AppError::InvalidArgument(
                "AI 接口地址需以 http:// 或 https:// 开头".to_string(),
            ));
        }
    }
    if let Some(url) = patch.webdav_url.as_deref() {
        let trimmed = url.trim();
        if !trimmed.is_empty()
            && !trimmed.starts_with("http://")
            && !trimmed.starts_with("https://")
        {
            return Err(AppError::InvalidArgument(
                "WebDAV 服务器地址需以 http:// 或 https:// 开头".to_string(),
            ));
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
        if let Some(v) = &patch.reading_mode {
            upsert_json(tx, "readingMode", v, now)?;
        }
        if let Some(v) = &patch.page_turn_mode {
            upsert_json(tx, "pageTurnMode", v, now)?;
        }
        if let Some(v) = patch.auto_scroll_speed {
            upsert_json(tx, "autoScrollSpeed", &v.clamp(15.0, 240.0), now)?;
        }
        if let Some(v) = patch.auto_flip_interval_sec {
            upsert_json(tx, "autoFlipIntervalSec", &v.clamp(2, 60), now)?;
        }
        if let Some(v) = patch.follow_system_theme {
            upsert_json(tx, "followSystemTheme", &v, now)?;
        }
        if let Some(v) = &patch.day_theme {
            upsert_json(tx, "dayTheme", v, now)?;
        }
        if let Some(v) = &patch.night_theme {
            upsert_json(tx, "nightTheme", v, now)?;
        }
        if let Some(v) = patch.mini_window_width {
            upsert_json(tx, "miniWindowWidth", &v.clamp(280, 900), now)?;
        }
        if let Some(v) = patch.mini_window_height {
            upsert_json(tx, "miniWindowHeight", &v.clamp(160, 720), now)?;
        }
        if let Some(v) = patch.mini_window_opacity {
            upsert_json(tx, "miniWindowOpacity", &v.clamp(30, 100), now)?;
        }
        if let Some(v) = patch.mini_window_always_on_top {
            upsert_json(tx, "miniWindowAlwaysOnTop", &v, now)?;
        }
        if let Some(v) = patch.mini_auto_fade {
            upsert_json(tx, "miniAutoFade", &v, now)?;
        }
        if let Some(v) = patch.mini_idle_opacity {
            upsert_json(tx, "miniIdleOpacity", &v.clamp(0.15, 0.60), now)?;
        }
        if let Some(v) = patch.mini_stealth_code_mode {
            upsert_json(tx, "miniStealthCodeMode", &v, now)?;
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
        if let Some(v) = patch.watch_folder_enabled {
            upsert_json(tx, "watchFolderEnabled", &v, now)?;
        }
        if let Some(v) = &patch.watch_folder_path {
            upsert_json(tx, "watchFolderPath", &v.trim(), now)?;
        }
        if let Some(v) = &patch.tomato_bridge_mode {
            upsert_json(tx, "tomatoBridgeMode", v, now)?;
        }
        if let Some(v) = &patch.tomato_exe_path {
            upsert_json(tx, "tomatoExePath", &v.trim(), now)?;
        }
        if let Some(v) = &patch.tomato_server_url {
            let trimmed = v.trim().trim_end_matches('/');
            let normalized = if trimmed.is_empty() {
                "http://127.0.0.1:18423"
            } else {
                trimmed
            };
            upsert_json(tx, "tomatoServerUrl", &normalized, now)?;
        }
        if let Some(v) = &patch.tomato_password {
            let protected = secret::encrypt_secret(v)?;
            upsert_json(tx, "tomatoPassword", &protected, now)?;
        }
        if let Some(v) = &patch.tomato_output_format {
            upsert_json(tx, "tomatoOutputFormat", v, now)?;
        }
        if let Some(v) = &patch.opds_base_url {
            let trimmed = v.trim();
            upsert_json(tx, "opdsBaseUrl", &trimmed, now)?;
        }
        if let Some(v) = &patch.opds_username {
            upsert_json(tx, "opdsUsername", &v.trim(), now)?;
        }
        if let Some(v) = &patch.opds_password {
            let protected = secret::encrypt_secret(v)?;
            upsert_json(tx, "opdsPassword", &protected, now)?;
        }
        if let Some(v) = &patch.tts_engine {
            upsert_json(tx, "ttsEngine", v, now)?;
        }
        if let Some(v) = &patch.tts_edge_voice {
            let trimmed = v.trim();
            let normalized = if trimmed.is_empty() {
                "zh-CN-XiaoxiaoNeural"
            } else {
                trimmed
            };
            upsert_json(tx, "ttsEdgeVoice", &normalized, now)?;
        }
        if let Some(v) = &patch.tts_custom_url {
            upsert_json(tx, "ttsCustomUrl", &v.trim(), now)?;
        }
        if let Some(v) = &patch.tts_custom_key {
            let protected = secret::encrypt_secret(v)?;
            upsert_json(tx, "ttsCustomKey", &protected, now)?;
        }
        if let Some(v) = &patch.tts_custom_model {
            upsert_json(tx, "ttsCustomModel", &v.trim(), now)?;
        }
        if let Some(v) = &patch.tts_custom_voice {
            upsert_json(tx, "ttsCustomVoice", &v.trim(), now)?;
        }
        if let Some(v) = &patch.ai_base_url {
            upsert_json(tx, "aiBaseUrl", &v.trim(), now)?;
        }
        if let Some(v) = &patch.ai_api_key {
            let protected = secret::encrypt_secret(v.trim())?;
            upsert_json(tx, "aiApiKey", &protected, now)?;
        }
        if let Some(v) = &patch.ai_model {
            upsert_json(tx, "aiModel", &v.trim(), now)?;
        }
        if let Some(v) = &patch.ai_system_prompt {
            let trimmed = v.trim();
            let normalized = if trimmed.is_empty() {
                DEFAULT_AI_SYSTEM_PROMPT
            } else {
                trimmed
            };
            upsert_json(tx, "aiSystemPrompt", &normalized, now)?;
        }
        if let Some(v) = patch.webdav_enabled {
            upsert_json(tx, "webdavEnabled", &v, now)?;
        }
        if let Some(v) = &patch.webdav_url {
            upsert_json(tx, "webdavUrl", &v.trim(), now)?;
        }
        if let Some(v) = &patch.webdav_username {
            upsert_json(tx, "webdavUsername", &v.trim(), now)?;
        }
        if let Some(v) = &patch.webdav_password {
            let protected = secret::encrypt_secret(v)?;
            upsert_json(tx, "webdavPassword", &protected, now)?;
        }
        if let Some(v) = patch.webdav_sync_books {
            upsert_json(tx, "webdavSyncBooks", &v, now)?;
        }
        if let Some(v) = patch.webdav_last_sync_at {
            upsert_json(tx, "webdavLastSyncAt", &v.max(0), now)?;
        }
        if let Some(v) = &patch.shelf_groups {
            let normalized = normalize_shelf_groups_list(v);
            upsert_json(tx, "shelfGroups", &normalized, now)?;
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
        reading_mode: Some(d.reading_mode),
        page_turn_mode: Some(d.page_turn_mode),
        follow_system_theme: Some(false),
        ..Default::default()
    };
    update_app_settings(db, &patch)
}

fn is_valid_theme(theme: &str) -> bool {
    matches!(theme, "paper" | "sepia" | "sage" | "ink")
}

fn is_valid_day_theme(theme: &str) -> bool {
    matches!(theme, "paper" | "sepia" | "sage")
}

fn is_valid_reading_mode(mode: &str) -> bool {
    matches!(mode, "scroll" | "paginated-single" | "paginated-dual")
}

fn is_valid_page_turn_mode(mode: &str) -> bool {
    matches!(mode, "scroll" | "slide" | "curl")
}

fn is_valid_tts_engine(engine: &str) -> bool {
    matches!(engine, "local" | "edge" | "custom")
}
