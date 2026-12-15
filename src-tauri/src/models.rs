use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 严格校验 book_id 仅由 24 位小写十六进制字符组成，防止路径穿越
pub fn is_valid_book_id(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn cover_url_for(book_id: &str, cover_path: Option<&str>) -> Option<String> {
    cover_path
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|rel| {
            let version = rel.rsplit('/').next().unwrap_or(rel);
            format!(
                "{}/cover/{book_id}?v={version}",
                crate::protocol::QUIETREAD_PROTOCOL_ORIGIN
            )
        })
}

#[derive(Debug, Clone)]
pub struct BookRecord {
    pub id: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub format: String,
    pub file_hash: String,
    pub source_path: String,
    pub source_encoding: String,
    pub cache_path: String,
    pub cover_path: Option<String>,
    pub file_size: i64,
    pub total_chars: i64,
    pub total_chapters: i64,
    pub chapter_rule_override: Option<String>,
    pub zh_convert_override: Option<String>,
    pub reading_status: String,
    pub is_pinned: bool,
    pub last_read_at: Option<i64>,
    pub added_at: i64,
    pub updated_at: i64,
    pub external_source_key: Option<String>,
    pub group_name: String,
    pub group_updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewBookRecord {
    pub id: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub format: String,
    pub file_hash: String,
    pub source_path: String,
    pub source_encoding: String,
    pub cache_path: String,
    pub cover_path: Option<String>,
    pub file_size: i64,
    pub total_chars: i64,
    pub total_chapters: i64,
    pub external_source_key: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookQuery {
    pub status: Option<String>,
    pub tag_id: Option<i64>,
    pub keyword: Option<String>,
    pub sort_by: Option<String>,
    pub group_name: Option<String>,
    pub ungrouped_only: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShelfGroupItem {
    pub name: String,
    pub book_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookStatusCounts {
    pub all: i64,
    pub reading: i64,
    pub unread: i64,
    pub finished: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookSummary {
    pub id: String,
    pub title: String,
    pub author: String,
    pub format: String,
    pub cover_url: Option<String>,
    pub total_chars: i64,
    pub total_chapters: i64,
    pub reading_status: String,
    pub is_pinned: bool,
    pub current_chapter_index: i64,
    pub read_percent: f64,
    pub tag_ids: Vec<i64>,
    pub last_read_at: Option<i64>,
    pub added_at: i64,
    pub external_source_key: Option<String>,
    pub group_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookDetail {
    pub summary: BookSummary,
    pub description: String,
    pub source_path: String,
    pub source_encoding: String,
    pub file_size: i64,
    pub chapter_rule_override: Option<String>,
    pub zh_convert_override: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportItemResult {
    pub source_path: String,
    pub status: String,
    pub book: Option<BookSummary>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookMetaPatch {
    pub title: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub reading_status: Option<String>,
    pub group_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub chapter_rule_override: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub zh_convert_override: Option<Option<String>>,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReparseResult {
    pub book: BookDetail,
    pub used_source_file: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagItem {
    pub id: i64,
    pub name: String,
    pub sort_order: i64,
    pub book_count: i64,
}

#[derive(Debug, Clone)]
pub struct NewChapter {
    pub chapter_index: i64,
    pub title: String,
    pub level: i64,
    pub byte_start: i64,
    pub byte_end: i64,
    pub href: Option<String>,
    pub fragment: Option<String>,
    pub char_count: i64,
}

#[derive(Debug, Clone)]
pub struct ChapterRecord {
    pub chapter_index: i64,
    pub title: String,
    pub level: i64,
    pub byte_start: i64,
    pub byte_end: i64,
    pub href: Option<String>,
    pub fragment: Option<String>,
    pub char_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterMeta {
    pub chapter_index: i64,
    pub title: String,
    pub level: i64,
    pub char_count: i64,
    pub fragment: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterContent {
    pub book_id: String,
    pub format: String,
    pub chapter_index: i64,
    pub title: String,
    pub total_chapters: i64,
    pub char_count: i64,
    pub paragraphs: Option<Vec<String>>,
    pub html: Option<String>,
    pub anchor_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedEpubTarget {
    pub chapter_index: i64,
    pub fragment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingProgress {
    pub book_id: String,
    pub chapter_index: i64,
    pub scroll_ratio: f64,
    pub read_percent: f64,
    pub anchor_snippet: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProgressPayload {
    pub book_id: String,
    pub chapter_index: i64,
    pub scroll_ratio: f64,
    pub anchor_snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    pub id: i64,
    pub book_id: String,
    pub chapter_index: i64,
    pub chapter_title: String,
    pub scroll_ratio: f64,
    pub excerpt: String,
    pub note: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBookmarkPayload {
    pub book_id: String,
    pub chapter_index: i64,
    pub scroll_ratio: f64,
    pub excerpt: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookHighlight {
    pub id: String,
    pub book_id: String,
    pub chapter_index: i64,
    pub quote_text: String,
    pub prefix_context: String,
    pub suffix_context: String,
    pub color: String,
    pub note: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateHighlightPayload {
    pub book_id: String,
    pub chapter_index: i64,
    pub quote_text: String,
    #[serde(default)]
    pub prefix_context: String,
    #[serde(default)]
    pub suffix_context: String,
    #[serde(default = "default_highlight_color")]
    pub color: String,
    pub note: Option<String>,
}

fn default_highlight_color() -> String {
    "amber".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DailyReadingStat {
    pub date: String,
    pub duration_seconds: i64,
    pub chapters_read: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReadingStatsSummary {
    pub today_seconds: i64,
    pub total_seconds: i64,
    pub current_streak_days: i64,
    pub finished_books_count: i64,
    #[serde(rename = "last14Days")]
    pub last_14_days: Vec<DailyReadingStat>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub book_id: String,
    pub keyword: String,
    #[serde(default)]
    pub is_regex: bool,
    #[serde(default)]
    pub case_sensitive: bool,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
    pub chapter_index: i64,
    pub chapter_title: String,
    pub match_index_in_chapter: usize,
    pub snippet: String,
    /// Unicode 标量值起始索引，前端使用 Array.from(snippet).slice 切分
    pub highlight_start: usize,
    /// Unicode 标量值结束索引（不含）
    pub highlight_end: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub book_id: String,
    pub keyword: String,
    pub matches: Vec<SearchMatch>,
    pub truncated: bool,
    pub cancelled: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurifyRule {
    pub id: i64,
    pub name: String,
    pub pattern: String,
    pub replacement: String,
    pub is_regex: bool,
    pub is_enabled: bool,
    pub scope: String,
    pub book_id: Option<String>,
    pub priority: i64,
    pub is_builtin: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurifyRuleInput {
    pub id: Option<i64>,
    pub name: String,
    pub pattern: String,
    #[serde(default)]
    pub replacement: String,
    #[serde(default = "default_true")]
    pub is_regex: bool,
    #[serde(default = "default_true")]
    pub is_enabled: bool,
    #[serde(default = "default_global_scope")]
    pub scope: String,
    pub book_id: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: i64,
}

fn default_true() -> bool {
    true
}

fn default_global_scope() -> String {
    "global".to_string()
}

fn default_priority() -> i64 {
    100
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PurifyTestResult {
    pub output: String,
    pub match_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookAiMessage {
    pub id: String,
    pub book_id: String,
    pub chapter_index: i64,
    pub role: String,
    pub content: String,
    pub quote_text: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookAiCharacter {
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub relations: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BookAiRecap {
    pub book_id: String,
    pub up_to_chapter_index: i64,
    pub summary_text: String,
    pub characters_json: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveBookAiRecapPayload {
    pub book_id: String,
    pub up_to_chapter_index: i64,
    pub summary_text: String,
    pub characters_json: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiHistoryMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamChunkEvent {
    pub request_id: String,
    pub book_id: String,
    pub delta: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamDoneEvent {
    pub request_id: String,
    pub book_id: String,
    pub canceled: bool,
    pub message: Option<BookAiMessage>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamErrorEvent {
    pub request_id: String,
    pub book_id: String,
    pub message: String,
    pub partial_message: Option<BookAiMessage>,
}

pub const DEFAULT_AI_SYSTEM_PROMPT: &str = "你是 QuietRead 的安静阅读助手。请严格依据用户提供的正文或引用片段客观回答，不捏造未出现的情节，不剧透后续内容。表达克制简洁、条理清晰；如所给片段信息不足，请直接说明。";

pub fn default_reading_mode() -> String {
    #[cfg(target_os = "ios")]
    {
        "paginated-single".to_string()
    }
    #[cfg(not(target_os = "ios"))]
    {
        "scroll".to_string()
    }
}

pub fn default_page_turn_mode() -> String {
    #[cfg(target_os = "ios")]
    {
        "curl".to_string()
    }
    #[cfg(not(target_os = "ios"))]
    {
        "scroll".to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub font_family: String,
    pub font_size: f64,
    pub font_weight: i64,
    pub line_height: f64,
    pub paragraph_spacing: f64,
    pub first_line_indent: f64,
    pub content_width: f64,
    pub page_padding_x: f64,
    pub zh_convert: String,
    pub fix_line_breaks: bool,
    pub reading_mode: String,
    #[serde(default = "default_page_turn_mode")]
    pub page_turn_mode: String,
    pub auto_scroll_speed: f64,
    pub auto_flip_interval_sec: i64,
    pub follow_system_theme: bool,
    pub day_theme: String,
    pub night_theme: String,
    pub mini_window_width: i64,
    pub mini_window_height: i64,
    pub mini_window_opacity: i64,
    pub mini_window_always_on_top: bool,
    pub mini_auto_fade: bool,
    pub mini_idle_opacity: f64,
    pub mini_stealth_code_mode: bool,
    pub window_opacity: f64,
    pub always_on_top: bool,
    pub close_behavior: String,
    pub boss_key_enabled: bool,
    pub boss_key_shortcut: String,
    pub auto_restore_last_book: bool,
    pub last_book_id: Option<String>,
    pub ignored_update_version: String,
    pub watch_folder_enabled: bool,
    pub watch_folder_path: String,
    pub tomato_bridge_mode: String,
    pub tomato_exe_path: String,
    pub tomato_server_url: String,
    pub tomato_password: String,
    pub tomato_output_format: String,
    pub opds_base_url: String,
    pub opds_username: String,
    pub opds_password: String,
    pub tts_engine: String,
    pub tts_edge_voice: String,
    pub tts_custom_url: String,
    pub tts_custom_key: String,
    pub tts_custom_model: String,
    pub tts_custom_voice: String,
    pub ai_base_url: String,
    pub ai_api_key: String,
    pub ai_model: String,
    pub ai_system_prompt: String,
    pub webdav_enabled: bool,
    pub webdav_url: String,
    pub webdav_username: String,
    pub webdav_password: String,
    pub webdav_sync_books: bool,
    pub webdav_last_sync_at: i64,
    pub shelf_groups: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "paper".to_string(),
            font_family: String::new(),
            font_size: 19.0,
            font_weight: 400,
            line_height: 1.85,
            paragraph_spacing: 14.0,
            first_line_indent: 2.0,
            content_width: 760.0,
            page_padding_x: 48.0,
            zh_convert: "none".to_string(),
            fix_line_breaks: false,
            reading_mode: default_reading_mode(),
            page_turn_mode: default_page_turn_mode(),
            auto_scroll_speed: 48.0,
            auto_flip_interval_sec: 8,
            follow_system_theme: false,
            day_theme: "paper".to_string(),
            night_theme: "ink".to_string(),
            mini_window_width: 420,
            mini_window_height: 260,
            mini_window_opacity: 90,
            mini_window_always_on_top: true,
            mini_auto_fade: false,
            mini_idle_opacity: 0.25,
            mini_stealth_code_mode: false,
            window_opacity: 1.0,
            always_on_top: false,
            close_behavior: "exit".to_string(),
            boss_key_enabled: false,
            boss_key_shortcut: "Alt+Q".to_string(),
            auto_restore_last_book: false,
            last_book_id: None,
            ignored_update_version: String::new(),
            watch_folder_enabled: false,
            watch_folder_path: String::new(),
            tomato_bridge_mode: "managed".to_string(),
            tomato_exe_path: String::new(),
            tomato_server_url: "http://127.0.0.1:18423".to_string(),
            tomato_password: String::new(),
            tomato_output_format: "epub".to_string(),
            opds_base_url: String::new(),
            opds_username: String::new(),
            opds_password: String::new(),
            tts_engine: "local".to_string(),
            tts_edge_voice: "zh-CN-XiaoxiaoNeural".to_string(),
            tts_custom_url: String::new(),
            tts_custom_key: String::new(),
            tts_custom_model: String::new(),
            tts_custom_voice: String::new(),
            ai_base_url: String::new(),
            ai_api_key: String::new(),
            ai_model: String::new(),
            ai_system_prompt: DEFAULT_AI_SYSTEM_PROMPT.to_string(),
            webdav_enabled: false,
            webdav_url: String::new(),
            webdav_username: String::new(),
            webdav_password: String::new(),
            webdav_sync_books: false,
            webdav_last_sync_at: 0,
            shelf_groups: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsPatch {
    pub theme: Option<String>,
    pub font_family: Option<String>,
    pub font_size: Option<f64>,
    pub font_weight: Option<i64>,
    pub line_height: Option<f64>,
    pub paragraph_spacing: Option<f64>,
    pub first_line_indent: Option<f64>,
    pub content_width: Option<f64>,
    pub page_padding_x: Option<f64>,
    pub zh_convert: Option<String>,
    pub fix_line_breaks: Option<bool>,
    pub reading_mode: Option<String>,
    pub page_turn_mode: Option<String>,
    pub auto_scroll_speed: Option<f64>,
    pub auto_flip_interval_sec: Option<i64>,
    pub follow_system_theme: Option<bool>,
    pub day_theme: Option<String>,
    pub night_theme: Option<String>,
    pub mini_window_width: Option<i64>,
    pub mini_window_height: Option<i64>,
    pub mini_window_opacity: Option<i64>,
    pub mini_window_always_on_top: Option<bool>,
    pub mini_auto_fade: Option<bool>,
    pub mini_idle_opacity: Option<f64>,
    pub mini_stealth_code_mode: Option<bool>,
    pub window_opacity: Option<f64>,
    pub always_on_top: Option<bool>,
    pub close_behavior: Option<String>,
    pub boss_key_enabled: Option<bool>,
    pub boss_key_shortcut: Option<String>,
    pub auto_restore_last_book: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub last_book_id: Option<Option<String>>,
    pub ignored_update_version: Option<String>,
    pub watch_folder_enabled: Option<bool>,
    pub watch_folder_path: Option<String>,
    pub tomato_bridge_mode: Option<String>,
    pub tomato_exe_path: Option<String>,
    pub tomato_server_url: Option<String>,
    pub tomato_password: Option<String>,
    pub tomato_output_format: Option<String>,
    pub opds_base_url: Option<String>,
    pub opds_username: Option<String>,
    pub opds_password: Option<String>,
    pub tts_engine: Option<String>,
    pub tts_edge_voice: Option<String>,
    pub tts_custom_url: Option<String>,
    pub tts_custom_key: Option<String>,
    pub tts_custom_model: Option<String>,
    pub tts_custom_voice: Option<String>,
    pub ai_base_url: Option<String>,
    pub ai_api_key: Option<String>,
    pub ai_model: Option<String>,
    pub ai_system_prompt: Option<String>,
    pub webdav_enabled: Option<bool>,
    pub webdav_url: Option<String>,
    pub webdav_username: Option<String>,
    pub webdav_password: Option<String>,
    pub webdav_sync_books: Option<bool>,
    pub webdav_last_sync_at: Option<i64>,
    pub shelf_groups: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemFont {
    pub family: String,
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub db_size_bytes: u64,
    pub cache_size_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedundantCacheScanResult {
    pub orphan_cover_count: usize,
    pub orphan_cover_bytes: u64,
    pub redundant_cache_count: usize,
    pub redundant_cache_bytes: u64,
    pub total_reclaimable_bytes: u64,
    pub skipped_recent_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RedundantCacheCleanResult {
    pub removed_cover_count: usize,
    pub removed_cache_count: usize,
    pub freed_bytes: u64,
    pub failed_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub path: String,
    pub size_bytes: u64,
    pub book_count: i64,
    pub bookmark_count: i64,
    pub tag_count: i64,
    pub rule_count: i64,
    pub exported_or_restored_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenFilesEvent {
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressEvent {
    pub current: usize,
    pub total: usize,
    pub file_name: String,
    pub stage: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryUpdatedEvent {
    pub book_id: String,
    pub title: String,
    pub action: String,
    pub total_chapters: i64,
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchScanSummary {
    pub scanned: usize,
    pub imported: usize,
    pub updated: usize,
    pub skipped: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WebDavProgressUpdate {
    pub book_id: String,
    pub title: String,
    pub chapter_index: i64,
    pub scroll_ratio: f64,
    pub anchor_snippet: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncSummary {
    pub synced_at: i64,
    pub books_matched: usize,
    pub books_imported: usize,
    pub books_uploaded: usize,
    pub progress_updated: Vec<WebDavProgressUpdate>,
    pub bookmarks_merged: usize,
    pub highlights_merged: usize,
    pub ai_messages_merged: usize,
    pub rules_merged: usize,
    pub stats_merged: usize,
    pub groups_updated: bool,
    pub remote_not_modified: bool,
    pub uploaded_snapshot: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavSyncCompletedEvent {
    pub synced_at: i64,
    pub silent: bool,
    pub updated_progress_books: Vec<WebDavProgressUpdate>,
    pub books_imported: usize,
    pub annotations_updated_book_ids: Vec<String>,
    pub rules_merged: usize,
    pub stats_merged: usize,
    pub groups_updated: bool,
}
