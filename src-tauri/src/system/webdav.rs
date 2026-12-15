use crate::db::migrations::builtin_purify_rule_sync_id;
use crate::db::{books_repo, replace_file, settings_repo, DbManager};
use crate::engine::{self, ImportOrUpdateOptions};
use crate::error::{AppError, AppResult};
use crate::models::{
    now_millis, AppSettings, AppSettingsPatch, BookMetaPatch, LibraryUpdatedEvent,
    WebDavProgressUpdate, WebDavSyncCompletedEvent, WebDavSyncSummary,
};
use crate::system::ai::is_loopback_url_str;
use crate::system::startup_log;
use futures_util::StreamExt;
use regex::Regex;
use reqwest::header::{CONTENT_TYPE, ETAG, IF_NONE_MATCH, USER_AGENT};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex as AsyncMutex;
use url::Url;

pub const MAX_SYNC_BOOK_BYTES: u64 = 50 * 1024 * 1024;
const MAX_SYNC_STATE_BYTES: usize = 32 * 1024 * 1024;
pub const TOMBSTONE_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
pub const PRE_SYNC_BACKUP_FILE: &str = "pre-sync-backup.db";
const LOCAL_CACHE_FILE: &str = "webdav-sync-cache.json";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const JSON_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const BOOK_TRANSFER_TIMEOUT: Duration = Duration::from_secs(180);
const SNAPSHOT_SCHEMA_VERSION: u32 = 1;

pub struct WebDavSyncManager {
    sync_lock: Arc<AsyncMutex<()>>,
    exit_sync_started: AtomicBool,
    exit_sync_done: AtomicBool,
}

impl Default for WebDavSyncManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WebDavSyncManager {
    pub fn new() -> Self {
        Self {
            sync_lock: Arc::new(AsyncMutex::new(())),
            exit_sync_started: AtomicBool::new(false),
            exit_sync_done: AtomicBool::new(false),
        }
    }

    pub fn lock(&self) -> Arc<AsyncMutex<()>> {
        Arc::clone(&self.sync_lock)
    }

    pub fn is_exit_sync_done(&self) -> bool {
        self.exit_sync_done.load(Ordering::SeqCst)
    }

    pub fn try_begin_exit_sync(&self) -> bool {
        self.exit_sync_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn mark_exit_sync_done(&self) {
        self.exit_sync_done.store(true, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone)]
pub struct WebDavConfig {
    pub base_url: String,
    pub username: String,
    pub password: String,
    pub sync_books: bool,
    pub loopback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncReadingProgress {
    pub chapter_index: i64,
    pub scroll_ratio: f64,
    pub read_percent: f64,
    #[serde(default)]
    pub anchor_snippet: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncBookmark {
    pub id: String,
    pub chapter_index: i64,
    pub chapter_title: String,
    pub scroll_ratio: f64,
    pub excerpt: String,
    #[serde(default)]
    pub note: String,
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncHighlight {
    pub id: String,
    pub chapter_index: i64,
    pub quote_text: String,
    #[serde(default)]
    pub prefix_context: String,
    #[serde(default)]
    pub suffix_context: String,
    pub color: String,
    #[serde(default)]
    pub note: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncAiMessage {
    pub id: String,
    pub chapter_index: i64,
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub quote_text: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncPurifyRule {
    pub id: String,
    pub name: String,
    pub pattern: String,
    #[serde(default)]
    pub replacement: String,
    pub is_regex: bool,
    pub is_enabled: bool,
    pub priority: i64,
    #[serde(default)]
    pub is_builtin: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncDailyStat {
    pub stat_date: String,
    pub duration_seconds: i64,
    pub chapters_read: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncTombstone {
    pub id: String,
    pub deleted_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncDeletedIds {
    #[serde(default)]
    pub bookmarks: Vec<SyncTombstone>,
    #[serde(default)]
    pub highlights: Vec<SyncTombstone>,
    #[serde(default)]
    pub ai_messages: Vec<SyncTombstone>,
    #[serde(default)]
    pub purify_rules: Vec<SyncTombstone>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncBookEntry {
    pub sync_key: String,
    #[serde(default)]
    pub external_source_key: Option<String>,
    pub title: String,
    #[serde(default)]
    pub author: String,
    pub format: String,
    pub file_hash: String,
    #[serde(default)]
    pub file_size: i64,
    #[serde(default)]
    pub book_file_path: Option<String>,
    pub reading_status: String,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub group_updated_at: i64,
    #[serde(default)]
    pub last_read_at: Option<i64>,
    #[serde(default)]
    pub progress: Option<SyncReadingProgress>,
    #[serde(default)]
    pub bookmarks: Vec<SyncBookmark>,
    #[serde(default)]
    pub highlights: Vec<SyncHighlight>,
    #[serde(default)]
    pub ai_messages: Vec<SyncAiMessage>,
    #[serde(default)]
    pub purify_rules: Vec<SyncPurifyRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncStateSnapshot {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub books: Vec<SyncBookEntry>,
    #[serde(default)]
    pub global_purify_rules: Vec<SyncPurifyRule>,
    #[serde(default)]
    pub daily_reading_stats: Vec<SyncDailyStat>,
    #[serde(default)]
    pub deleted_ids: SyncDeletedIds,
    #[serde(default)]
    pub shelf_groups: Vec<String>,
    #[serde(default)]
    pub shelf_groups_updated_at: i64,
}

fn default_schema_version() -> u32 {
    SNAPSHOT_SCHEMA_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct LocalSyncCache {
    pub base_url: String,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_snapshot_hash: String,
    #[serde(default)]
    pub preserved_remote_books: Vec<SyncBookEntry>,
    #[serde(default)]
    pub known_book_paths: HashMap<String, String>,
}

enum RemoteFetchResult {
    Found {
        snapshot: Box<SyncStateSnapshot>,
        etag: Option<String>,
    },
    NotModified,
    NotFound,
}

#[derive(Debug, Clone)]
struct LocalBookRow {
    id: String,
    title: String,
    author: String,
    format: String,
    file_hash: String,
    source_path: String,
    cache_path: String,
    file_size: i64,
    total_chapters: i64,
    reading_status: String,
    is_pinned: bool,
    last_read_at: Option<i64>,
    external_source_key: Option<String>,
    group_name: String,
    group_updated_at: i64,
}

#[derive(Default)]
struct MergeOutcome {
    books_matched: usize,
    progress_updated: Vec<WebDavProgressUpdate>,
    annotations_updated_book_ids: Vec<String>,
    bookmarks_merged: usize,
    highlights_merged: usize,
    ai_messages_merged: usize,
    rules_merged: usize,
    stats_merged: usize,
    groups_updated: bool,
    preserved_remote_books: Vec<SyncBookEntry>,
    remote_book_paths: HashMap<String, String>,
}

pub fn normalize_webdav_base_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidArgument(
            "请先配置 WebDAV 服务器地址".to_string(),
        ));
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(AppError::InvalidArgument(
            "WebDAV 服务器地址需以 http:// 或 https:// 开头".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| AppError::InvalidArgument("WebDAV 服务器地址格式无效".to_string()))?;
    if parsed.host_str().is_none() {
        return Err(AppError::InvalidArgument(
            "WebDAV 服务器地址缺少有效主机名".to_string(),
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

pub fn validate_webdav_settings(settings: &AppSettings) -> AppResult<WebDavConfig> {
    let base_url = normalize_webdav_base_url(&settings.webdav_url)?;
    let loopback = is_loopback_url_str(&base_url);
    let username = settings.webdav_username.trim().to_string();
    let password = settings.webdav_password.clone();
    if !loopback && (username.is_empty() || password.is_empty()) {
        return Err(AppError::InvalidArgument(
            "请填写 WebDAV 账号与应用密码".to_string(),
        ));
    }
    Ok(WebDavConfig {
        base_url,
        username,
        password,
        sync_books: settings.webdav_sync_books,
        loopback,
    })
}

pub fn is_auto_sync_ready(settings: &AppSettings) -> bool {
    settings.webdav_enabled && validate_webdav_settings(settings).is_ok()
}

pub fn normalize_identity_part(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(|c| matches!(c, '《' | '》'));
    trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{3000}')
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn book_title_author_key(title: &str, author: &str) -> String {
    format!(
        "ta:{}|{}",
        normalize_identity_part(title),
        normalize_identity_part(author)
    )
}

pub fn compute_book_sync_key(
    external_source_key: Option<&str>,
    title: &str,
    author: &str,
) -> String {
    if let Some(ext) = external_source_key.map(str::trim).filter(|s| !s.is_empty()) {
        return format!("ext:{ext}");
    }
    book_title_author_key(title, author)
}

fn is_safe_remote_book_rel_path(rel: &str) -> bool {
    let Some(filename) = rel.strip_prefix("books/") else {
        return false;
    };
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return false;
    }
    let Some((stem, ext)) = filename.rsplit_once('.') else {
        return false;
    };
    let ext_ok = ext.eq_ignore_ascii_case("txt") || ext.eq_ignore_ascii_case("epub");
    let stem_ok = !stem.is_empty()
        && stem.len() <= 128
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ext_ok && stem_ok
}

fn http_client(loopback: bool) -> AppResult<&'static Client> {
    static LOCAL: OnceLock<Result<Client, String>> = OnceLock::new();
    static REMOTE: OnceLock<Result<Client, String>> = OnceLock::new();
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cell = if loopback {
        LOCAL.get_or_init(|| {
            Client::builder()
                .no_proxy()
                .connect_timeout(CONNECT_TIMEOUT)
                .build()
                .map_err(|e| format!("初始化本地 WebDAV 客户端失败：{e}"))
        })
    } else {
        REMOTE.get_or_init(|| {
            Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .build()
                .or_else(|err| {
                    startup_log::log_warn(
                        "webdav.remote_client",
                        &format!("按系统代理初始化 WebDAV 客户端失败，回退直连：{err}"),
                    );
                    Client::builder()
                        .no_proxy()
                        .connect_timeout(CONNECT_TIMEOUT)
                        .build()
                })
                .map_err(|e| format!("初始化 WebDAV 客户端失败：{e}"))
        })
    };
    cell.as_ref()
        .map_err(|msg| AppError::ProviderUnavailable(msg.clone()))
}

fn attach_common_headers(req: RequestBuilder, config: &WebDavConfig) -> RequestBuilder {
    let req = req.header(USER_AGENT, "QuietRead/1.2");
    if !config.username.is_empty() || !config.password.is_empty() {
        req.basic_auth(&config.username, Some(&config.password))
    } else {
        req
    }
}

fn map_webdav_status_error(action: &str, status: StatusCode) -> AppError {
    let code = status.as_u16();
    match code {
        401 | 403 => AppError::ProviderAuthFailed(format!(
            "WebDAV 认证失败（{code}），请检查账号、应用密码或目录权限"
        )),
        429 => AppError::ProviderRateLimited(format!(
            "WebDAV 请求过于频繁（429），请稍后重试（{action}）"
        )),
        _ => AppError::ProviderUnavailable(format!("WebDAV {action}失败（状态码 {code}）")),
    }
}

async fn ensure_remote_dir(client: &Client, config: &WebDavConfig, rel_dir: &str) -> AppResult<()> {
    let mkcol = Method::from_bytes(b"MKCOL")
        .map_err(|e| AppError::Internal(format!("构建 MKCOL 方法失败：{e}")))?;
    let clean_rel = rel_dir.trim_matches('/');
    let url = format!("{}/{clean_rel}/", config.base_url);
    let resp = attach_common_headers(client.request(mkcol, &url), config)
        .timeout(JSON_REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| AppError::ProviderUnavailable(format!("无法连接 WebDAV 服务器：{e}")))?;

    let status = resp.status();
    if matches!(status.as_u16(), 200 | 201 | 204 | 301 | 302 | 405) {
        return Ok(());
    }
    Err(map_webdav_status_error(&format!("创建目录 /{clean_rel}/ "), status))
}

async fn ensure_remote_dirs(
    client: &Client,
    config: &WebDavConfig,
    include_books: bool,
) -> AppResult<()> {
    ensure_remote_dir(client, config, "QuietRead").await?;
    if include_books {
        ensure_remote_dir(client, config, "QuietRead/books").await?;
    }
    Ok(())
}

async fn fetch_remote_state(
    client: &Client,
    config: &WebDavConfig,
    if_none_match: Option<&str>,
) -> AppResult<RemoteFetchResult> {
    let url = format!("{}/QuietRead/sync-state.json", config.base_url);
    let mut req = attach_common_headers(client.get(&url), config).timeout(JSON_REQUEST_TIMEOUT);
    if let Some(etag) = if_none_match.map(str::trim).filter(|s| !s.is_empty()) {
        req = req.header(IF_NONE_MATCH, etag);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| AppError::ProviderUnavailable(format!("拉取远端同步状态失败：{e}")))?;

    let status = resp.status();
    if status == StatusCode::NOT_MODIFIED {
        return Ok(RemoteFetchResult::NotModified);
    }
    if status == StatusCode::NOT_FOUND {
        return Ok(RemoteFetchResult::NotFound);
    }
    if !status.is_success() {
        return Err(map_webdav_status_error("读取 sync-state.json ", status));
    }

    let etag = resp
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk
            .map_err(|e| AppError::ProviderUnavailable(format!("读取远端同步数据中断：{e}")))?;
        if buf.len().saturating_add(bytes.len()) > MAX_SYNC_STATE_BYTES {
            return Err(AppError::ProviderError(
                "远端 sync-state.json 体积超过 32 MiB 上限".to_string(),
            ));
        }
        buf.extend_from_slice(&bytes);
    }

    if buf.is_empty() {
        return Ok(RemoteFetchResult::NotFound);
    }
    let snapshot: SyncStateSnapshot = serde_json::from_slice(&buf)
        .map_err(|e| AppError::ProviderError(format!("解析远端 sync-state.json 失败：{e}")))?;
    Ok(RemoteFetchResult::Found {
        snapshot: Box::new(snapshot),
        etag,
    })
}

async fn put_remote_state(
    client: &Client,
    config: &WebDavConfig,
    snapshot: &SyncStateSnapshot,
) -> AppResult<Option<String>> {
    let url = format!("{}/QuietRead/sync-state.json", config.base_url);
    let body = serde_json::to_vec(snapshot)?;
    let resp = attach_common_headers(client.put(&url), config)
        .timeout(JSON_REQUEST_TIMEOUT)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .body(body)
        .send()
        .await
        .map_err(|e| AppError::ProviderUnavailable(format!("上传同步状态失败：{e}")))?;

    let status = resp.status();
    if !matches!(status.as_u16(), 200 | 201 | 204) {
        return Err(map_webdav_status_error("写入 sync-state.json ", status));
    }
    let etag = resp
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(etag)
}

async fn remote_book_exists(
    client: &Client,
    config: &WebDavConfig,
    rel_path: &str,
) -> AppResult<bool> {
    let url = format!("{}/QuietRead/{}", config.base_url, rel_path.trim_start_matches('/'));
    let resp = attach_common_headers(client.head(&url), config)
        .timeout(JSON_REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| AppError::ProviderUnavailable(format!("检查远端书籍文件失败：{e}")))?;
    let status = resp.status();
    if status.is_success() {
        Ok(true)
    } else if status == StatusCode::NOT_FOUND || status == StatusCode::METHOD_NOT_ALLOWED {
        Ok(false)
    } else {
        Err(map_webdav_status_error("检查远端原书文件 ", status))
    }
}

async fn upload_remote_book(
    client: &Client,
    config: &WebDavConfig,
    rel_path: &str,
    local_path: &Path,
) -> AppResult<()> {
    let meta = fs::metadata(local_path)?;
    if meta.len() > MAX_SYNC_BOOK_BYTES {
        return Ok(());
    }
    let path_owned = local_path.to_path_buf();
    let bytes = tokio::task::spawn_blocking(move || fs::read(&path_owned))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))??;
    if bytes.len() as u64 > MAX_SYNC_BOOK_BYTES {
        return Ok(());
    }

    let url = format!("{}/QuietRead/{}", config.base_url, rel_path.trim_start_matches('/'));
    let resp = attach_common_headers(client.put(&url), config)
        .timeout(BOOK_TRANSFER_TIMEOUT)
        .header(CONTENT_TYPE, "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .map_err(|e| AppError::ProviderUnavailable(format!("上传原书文件失败：{e}")))?;

    let status = resp.status();
    if !matches!(status.as_u16(), 200 | 201 | 204) {
        return Err(map_webdav_status_error("上传原书文件 ", status));
    }
    Ok(())
}

async fn download_remote_book(
    client: &Client,
    config: &WebDavConfig,
    rel_path: &str,
    dest_path: &Path,
) -> AppResult<bool> {
    if !is_safe_remote_book_rel_path(rel_path) {
        return Ok(false);
    }
    let url = format!("{}/QuietRead/{}", config.base_url, rel_path.trim_start_matches('/'));
    let resp = attach_common_headers(client.get(&url), config)
        .timeout(BOOK_TRANSFER_TIMEOUT)
        .send()
        .await
        .map_err(|e| AppError::ProviderUnavailable(format!("下载远端原书文件失败：{e}")))?;

    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
        return Ok(false);
    }
    if !status.is_success() {
        return Err(map_webdav_status_error("下载远端原书文件 ", status));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_SYNC_BOOK_BYTES {
            return Ok(false);
        }
    }

    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = File::create(dest_path)?;
    let mut written: u64 = 0;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk
            .map_err(|e| AppError::ProviderUnavailable(format!("下载原书数据流中断：{e}")))?;
        written = written.saturating_add(bytes.len() as u64);
        if written > MAX_SYNC_BOOK_BYTES {
            drop(file);
            let _ = fs::remove_file(dest_path);
            return Ok(false);
        }
        file.write_all(&bytes)?;
    }
    file.flush()?;
    Ok(written > 0)
}

/// 测试 WebDAV 连通性与目录创建权限（不修改本地数据库）
pub async fn test_connection(settings: &AppSettings) -> AppResult<String> {
    let config = validate_webdav_settings(settings)?;
    let client = http_client(config.loopback)?;
    ensure_remote_dirs(client, &config, config.sync_books).await?;

    match fetch_remote_state(client, &config, None).await? {
        RemoteFetchResult::Found { snapshot, .. } => Ok(format!(
            "WebDAV 连接成功，已检测到远端同步记录（{} 本书）",
            snapshot.books.len()
        )),
        RemoteFetchResult::NotModified => Ok("WebDAV 连接成功，目录读写正常".to_string()),
        RemoteFetchResult::NotFound => {
            Ok("WebDAV 连接成功，已初始化 /QuietRead/ 同步目录".to_string())
        }
    }
}

fn load_local_cache(data_dir: &Path, base_url: &str) -> LocalSyncCache {
    let path = data_dir.join(LOCAL_CACHE_FILE);
    let Ok(raw) = fs::read(&path) else {
        return LocalSyncCache {
            base_url: base_url.to_string(),
            ..Default::default()
        };
    };
    let Ok(cache) = serde_json::from_slice::<LocalSyncCache>(&raw) else {
        return LocalSyncCache {
            base_url: base_url.to_string(),
            ..Default::default()
        };
    };
    if cache.base_url == base_url {
        cache
    } else {
        LocalSyncCache {
            base_url: base_url.to_string(),
            ..Default::default()
        }
    }
}

fn save_local_cache(data_dir: &Path, cache: &LocalSyncCache) {
    let path = data_dir.join(LOCAL_CACHE_FILE);
    let tmp = data_dir.join(format!("{LOCAL_CACHE_FILE}.tmp"));
    if let Ok(bytes) = serde_json::to_vec(cache) {
        if fs::write(&tmp, bytes).is_ok() {
            let _ = replace_file(&tmp, &path);
        } else {
            let _ = fs::remove_file(&tmp);
        }
    }
}

fn normalize_snapshot(snapshot: &mut SyncStateSnapshot) {
    snapshot.schema_version = SNAPSHOT_SCHEMA_VERSION;
    snapshot.books.sort_by(|a, b| a.sync_key.cmp(&b.sync_key));
    for book in &mut snapshot.books {
        book.bookmarks.sort_by(|a, b| a.id.cmp(&b.id));
        book.highlights.sort_by(|a, b| a.id.cmp(&b.id));
        book.ai_messages.sort_by(|a, b| a.id.cmp(&b.id));
        book.purify_rules.sort_by(|a, b| a.id.cmp(&b.id));
    }
    snapshot.global_purify_rules.sort_by(|a, b| a.id.cmp(&b.id));
    snapshot
        .daily_reading_stats
        .sort_by(|a, b| a.stat_date.cmp(&b.stat_date));
    snapshot.deleted_ids.bookmarks.sort_by(|a, b| a.id.cmp(&b.id));
    snapshot.deleted_ids.highlights.sort_by(|a, b| a.id.cmp(&b.id));
    snapshot
        .deleted_ids
        .ai_messages
        .sort_by(|a, b| a.id.cmp(&b.id));
    snapshot
        .deleted_ids
        .purify_rules
        .sort_by(|a, b| a.id.cmp(&b.id));
}

fn canonical_snapshot_hash(snapshot: &SyncStateSnapshot) -> AppResult<String> {
    let mut normalized = snapshot.clone();
    normalized.updated_at = 0;
    normalize_snapshot(&mut normalized);
    let encoded = serde_json::to_vec(&normalized)?;
    let mut hasher = Sha256::new();
    hasher.update(&encoded);
    Ok(format!("{:x}", hasher.finalize()))
}

fn load_local_books_with_conn(conn: &Connection) -> AppResult<Vec<LocalBookRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, title, author, format, file_hash, source_path, cache_path,
                file_size, total_chapters, reading_status, is_pinned, last_read_at,
                external_source_key, group_name, group_updated_at
         FROM books;",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(LocalBookRow {
            id: row.get(0)?,
            title: row.get(1)?,
            author: row.get(2)?,
            format: row.get(3)?,
            file_hash: row.get(4)?,
            source_path: row.get(5)?,
            cache_path: row.get(6)?,
            file_size: row.get(7)?,
            total_chapters: row.get(8)?,
            reading_status: row.get(9)?,
            is_pinned: row.get::<_, i64>(10)? != 0,
            last_read_at: row.get(11)?,
            external_source_key: row.get(12)?,
            group_name: row.get(13)?,
            group_updated_at: row.get(14)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn match_local_book_index(
    remote: &SyncBookEntry,
    local_books: &[LocalBookRow],
    ext_map: &HashMap<String, usize>,
    ta_map: &HashMap<String, usize>,
    hash_map: &HashMap<String, usize>,
) -> Option<usize> {
    // 1. 优先按 external_source_key 匹配
    if let Some(ext) = remote
        .external_source_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(&idx) = ext_map.get(ext) {
            return Some(idx);
        }
    }
    // 2. 缺失或未命中时按标准化 title + author 匹配
    let ta_key = book_title_author_key(&remote.title, &remote.author);
    if !normalize_identity_part(&remote.title).is_empty() {
        if let Some(&idx) = ta_map.get(&ta_key) {
            return Some(idx);
        }
    }
    // 3. 文件哈希兜底匹配
    let hash = remote.file_hash.trim();
    if !hash.is_empty() {
        if let Some(&idx) = hash_map.get(hash) {
            return Some(idx);
        }
    }
    let _ = local_books;
    None
}

fn build_local_lookup_maps(
    local_books: &[LocalBookRow],
) -> (
    HashMap<String, usize>,
    HashMap<String, usize>,
    HashMap<String, usize>,
) {
    let mut ext_map = HashMap::new();
    let mut ta_map = HashMap::new();
    let mut hash_map = HashMap::new();
    for (idx, b) in local_books.iter().enumerate() {
        if let Some(ext) = b
            .external_source_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            ext_map.entry(ext.to_string()).or_insert(idx);
        }
        let ta = book_title_author_key(&b.title, &b.author);
        if !normalize_identity_part(&b.title).is_empty() {
            ta_map.entry(ta).or_insert(idx);
        }
        if !b.file_hash.trim().is_empty() {
            hash_map.entry(b.file_hash.clone()).or_insert(idx);
        }
    }
    (ext_map, ta_map, hash_map)
}

fn sanitize_download_filename(title: &str, file_hash: &str, ext: &str) -> String {
    let cleaned: String = title
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control())
        .take(48)
        .collect();
    let stem = cleaned.trim().trim_end_matches('.');
    let final_stem = if stem.is_empty() {
        file_hash.chars().take(16).collect::<String>()
    } else {
        stem.to_string()
    };
    format!("{final_stem}.{ext}")
}

fn resolve_uploadable_book_file(data_dir: &Path, book: &LocalBookRow) -> Option<(PathBuf, String)> {
    let ext = match book.format.as_str() {
        "epub" => "epub",
        "txt" => "txt",
        _ => return None,
    };
    let hash = book.file_hash.trim();
    if hash.is_empty() || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    let candidate = if ext == "epub" {
        let cache_abs = data_dir.join(&book.cache_path);
        if cache_abs.is_file() {
            Some(cache_abs)
        } else {
            let src = PathBuf::from(&book.source_path);
            src.is_file().then_some(src)
        }
    } else {
        let src = PathBuf::from(&book.source_path);
        if src.is_file()
            && fs::metadata(&src)
                .map(|m| m.len() <= MAX_SYNC_BOOK_BYTES)
                .unwrap_or(false)
        {
            Some(src)
        } else {
            let cache_abs = data_dir.join(&book.cache_path);
            cache_abs.is_file().then_some(cache_abs)
        }
    }?;

    let len = fs::metadata(&candidate).ok()?.len();
    if len == 0 || len > MAX_SYNC_BOOK_BYTES {
        return None;
    }
    let rel_path = format!("books/{hash}.{ext}");
    Some((candidate, rel_path))
}

fn load_tombstones_map(conn: &Connection, cutoff_ms: i64) -> AppResult<HashMap<(String, String), i64>> {
    let mut stmt = conn.prepare(
        "SELECT entity_type, entity_id, deleted_at
         FROM sync_tombstones
         WHERE deleted_at >= ?1;",
    )?;
    let rows = stmt.query_map(params![cutoff_ms], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (et, id, ts) = row?;
        map.insert((et, id), ts);
    }
    Ok(map)
}

fn prune_expired_tombstones(conn: &Connection, cutoff_ms: i64) -> AppResult<()> {
    conn.execute(
        "DELETE FROM sync_tombstones WHERE deleted_at < ?1;",
        params![cutoff_ms],
    )?;
    Ok(())
}

fn merge_tombstones_into_db(
    conn: &Connection,
    remote: &SyncDeletedIds,
    cutoff_ms: i64,
) -> AppResult<HashMap<(String, String), i64>> {
    prune_expired_tombstones(conn, cutoff_ms)?;
    let groups: [(&str, &[SyncTombstone]); 4] = [
        ("bookmark", &remote.bookmarks),
        ("highlight", &remote.highlights),
        ("ai_message", &remote.ai_messages),
        ("purify_rule", &remote.purify_rules),
    ];
    for (entity_type, list) in groups {
        for item in list {
            if item.deleted_at >= cutoff_ms && !item.id.trim().is_empty() {
                crate::db::record_sync_tombstone(conn, entity_type, item.id.trim(), item.deleted_at)?;
            }
        }
    }
    load_tombstones_map(conn, cutoff_ms)
}

fn apply_remote_snapshot_to_db(
    db: &DbManager,
    remote: &SyncStateSnapshot,
    now: i64,
) -> AppResult<MergeOutcome> {
    let cutoff_ms = now.saturating_sub(TOMBSTONE_TTL_MS);

    db.with_transaction(|tx| {
        let mut outcome = MergeOutcome::default();
        let tombstones = merge_tombstones_into_db(tx, &remote.deleted_ids, cutoff_ms)?;

        // 先根据合并后的近 30 天墓碑清理本地已删除条目，防止跨端复活
        for (entity_type, entity_id) in tombstones.keys() {
            match entity_type.as_str() {
                "bookmark" => {
                    tx.execute("DELETE FROM bookmarks WHERE sync_id = ?1;", params![entity_id])?;
                }
                "highlight" => {
                    tx.execute("DELETE FROM book_highlights WHERE id = ?1;", params![entity_id])?;
                }
                "ai_message" => {
                    tx.execute("DELETE FROM book_ai_messages WHERE id = ?1;", params![entity_id])?;
                }
                "purify_rule" => {
                    tx.execute(
                        "DELETE FROM purify_rules WHERE sync_id = ?1 AND is_builtin = 0;",
                        params![entity_id],
                    )?;
                }
                _ => {}
            }
        }

        let local_books = load_local_books_with_conn(tx)?;
        let (ext_map, ta_map, hash_map) = build_local_lookup_maps(&local_books);
        let mut matched_local_indices = HashSet::new();
        let mut annotation_touched_books = HashSet::new();

        for remote_book in &remote.books {
            let matched_idx = match_local_book_index(
                remote_book,
                &local_books,
                &ext_map,
                &ta_map,
                &hash_map,
            );

            let Some(local_idx) = matched_idx else {
                // 远端独有书籍无损保留在同步快照中（同时按墓碑剔除其中已删子项）
                let mut preserved = remote_book.clone();
                preserved.bookmarks.retain(|b| {
                    !tombstones.contains_key(&("bookmark".to_string(), b.id.clone()))
                });
                preserved.highlights.retain(|h| {
                    !tombstones.contains_key(&("highlight".to_string(), h.id.clone()))
                });
                preserved.ai_messages.retain(|m| {
                    !tombstones.contains_key(&("ai_message".to_string(), m.id.clone()))
                });
                preserved.purify_rules.retain(|r| {
                    !tombstones.contains_key(&("purify_rule".to_string(), r.id.clone()))
                });
                outcome.preserved_remote_books.push(preserved);
                continue;
            };

            let local_book = &local_books[local_idx];
            if matched_local_indices.insert(local_idx) {
                outcome.books_matched += 1;
            }
            if let Some(rel) = remote_book
                .book_file_path
                .as_deref()
                .filter(|p| is_safe_remote_book_rel_path(p))
            {
                outcome
                    .remote_book_paths
                    .insert(local_book.id.clone(), rel.to_string());
            }

            // 0. 书籍所属分组按 group_updated_at 较新者生效（防止解散分组或移回未分组后复活）
            let remote_group = {
                let trimmed = remote_book.group_name.trim();
                if trimmed.is_empty() {
                    String::new()
                } else {
                    settings_repo::normalize_shelf_group_name(trimmed).unwrap_or_default()
                }
            };
            let remote_group_ts = remote_book.group_updated_at.max(0);
            let local_group_ts = local_book.group_updated_at.max(0);
            let adopt_remote_group = remote_group_ts > local_group_ts
                || (remote_group_ts == 0
                    && local_group_ts == 0
                    && local_book.group_name.is_empty()
                    && !remote_group.is_empty());
            if adopt_remote_group
                && (remote_group != local_book.group_name || remote_group_ts > local_group_ts)
            {
                let effective_ts = remote_group_ts.max(local_group_ts);
                tx.execute(
                    "UPDATE books
                     SET group_name = ?1, group_updated_at = ?2, updated_at = ?3
                     WHERE id = ?4;",
                    params![remote_group, effective_ts, now, local_book.id],
                )?;
                if remote_group != local_book.group_name {
                    outcome.groups_updated = true;
                }
            }

            // 1. 阅读进度与已读状态（按 last_read_at 较新者生效）
            let local_last_read = local_book.last_read_at.unwrap_or(0);
            let remote_last_read = remote_book.last_read_at.unwrap_or(0);
            let valid_remote_status = matches!(
                remote_book.reading_status.as_str(),
                "unread" | "reading" | "finished"
            );

            if remote_last_read > local_last_read {
                let max_ch = (local_book.total_chapters - 1).max(0);
                if let Some(rp) = &remote_book.progress {
                    let chapter_index = rp.chapter_index.clamp(0, max_ch);
                    let scroll_ratio = if rp.scroll_ratio.is_finite() {
                        rp.scroll_ratio.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let read_percent = if local_book.total_chapters <= 0 {
                        0.0
                    } else {
                        ((chapter_index as f64 + scroll_ratio) / local_book.total_chapters as f64)
                            .clamp(0.0, 1.0)
                    };
                    let anchor: String = rp.anchor_snippet.trim().chars().take(40).collect();
                    let progress_ts = rp.updated_at.max(remote_last_read);

                    tx.execute(
                        "INSERT INTO reading_progress (book_id, chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                         ON CONFLICT(book_id) DO UPDATE SET
                             chapter_index = excluded.chapter_index,
                             scroll_ratio = excluded.scroll_ratio,
                             read_percent = excluded.read_percent,
                             anchor_snippet = excluded.anchor_snippet,
                             updated_at = excluded.updated_at;",
                        params![
                            local_book.id,
                            chapter_index,
                            scroll_ratio,
                            read_percent,
                            anchor,
                            progress_ts
                        ],
                    )?;

                    let next_status = if valid_remote_status {
                        remote_book.reading_status.as_str()
                    } else if local_book.total_chapters > 0
                        && chapter_index >= max_ch
                        && scroll_ratio >= 0.98
                    {
                        "finished"
                    } else {
                        "reading"
                    };

                    tx.execute(
                        "UPDATE books SET reading_status = ?1, last_read_at = ?2, updated_at = ?3 WHERE id = ?4;",
                        params![next_status, remote_last_read, now, local_book.id],
                    )?;

                    outcome.progress_updated.push(WebDavProgressUpdate {
                        book_id: local_book.id.clone(),
                        title: local_book.title.clone(),
                        chapter_index,
                        scroll_ratio,
                        anchor_snippet: anchor,
                    });
                } else if valid_remote_status {
                    tx.execute(
                        "UPDATE books SET reading_status = ?1, last_read_at = ?2, updated_at = ?3 WHERE id = ?4;",
                        params![remote_book.reading_status, remote_last_read, now, local_book.id],
                    )?;
                }
            } else if remote_last_read == 0
                && local_last_read == 0
                && local_book.reading_status == "unread"
                && remote_book.reading_status == "finished"
            {
                tx.execute(
                    "UPDATE books SET reading_status = 'finished', updated_at = ?1 WHERE id = ?2;",
                    params![now, local_book.id],
                )?;
            }

            // 2. 书签按 sync_id 合并（跳过墓碑，同 id 取 updated_at 较新者）
            let max_ch = (local_book.total_chapters - 1).max(0);
            for bm in &remote_book.bookmarks {
                let sid = bm.id.trim();
                if sid.is_empty()
                    || tombstones.contains_key(&("bookmark".to_string(), sid.to_string()))
                {
                    continue;
                }
                let ratio = if bm.scroll_ratio.is_finite() {
                    bm.scroll_ratio.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let ch_idx = bm.chapter_index.clamp(0, max_ch);
                let bm_updated = bm.updated_at.max(bm.created_at);
                let excerpt: String = bm.excerpt.trim().chars().take(120).collect();
                let note: String = bm.note.trim().chars().take(300).collect();

                let existing: Option<(i64, i64)> = tx
                    .query_row(
                        "SELECT id, updated_at FROM bookmarks WHERE sync_id = ?1;",
                        params![sid],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;

                match existing {
                    Some((local_id, local_updated)) => {
                        if bm_updated > local_updated {
                            tx.execute(
                                "UPDATE bookmarks
                                 SET chapter_index = ?1, chapter_title = ?2, scroll_ratio = ?3,
                                     excerpt = ?4, note = ?5, updated_at = ?6
                                 WHERE id = ?7;",
                                params![
                                    ch_idx,
                                    bm.chapter_title,
                                    ratio,
                                    excerpt,
                                    note,
                                    bm_updated,
                                    local_id
                                ],
                            )?;
                            outcome.bookmarks_merged += 1;
                            annotation_touched_books.insert(local_book.id.clone());
                        }
                    }
                    None => {
                        tx.execute(
                            "INSERT INTO bookmarks
                                (book_id, chapter_index, chapter_title, scroll_ratio, excerpt, note, created_at, sync_id, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9);",
                            params![
                                local_book.id,
                                ch_idx,
                                bm.chapter_title,
                                ratio,
                                excerpt,
                                note,
                                bm.created_at,
                                sid,
                                bm_updated
                            ],
                        )?;
                        outcome.bookmarks_merged += 1;
                        annotation_touched_books.insert(local_book.id.clone());
                    }
                }
            }

            // 3. 高亮标注按 id 合并（跳过墓碑，同 id 取 updated_at 较新者）
            for hl in &remote_book.highlights {
                let hid = hl.id.trim();
                if hid.is_empty()
                    || hl.quote_text.trim().is_empty()
                    || tombstones.contains_key(&("highlight".to_string(), hid.to_string()))
                {
                    continue;
                }
                let color = match hl.color.as_str() {
                    "amber" | "sage" | "rose" => hl.color.as_str(),
                    _ => "amber",
                };
                let ch_idx = hl.chapter_index.clamp(0, max_ch);
                let quote: String = hl.quote_text.chars().take(2000).collect();
                let note: String = hl.note.trim().chars().take(500).collect();
                let hl_updated = hl.updated_at.max(hl.created_at);

                let existing_updated: Option<i64> = tx
                    .query_row(
                        "SELECT updated_at FROM book_highlights WHERE id = ?1;",
                        params![hid],
                        |row| row.get(0),
                    )
                    .optional()?;

                match existing_updated {
                    Some(local_updated) => {
                        if hl_updated > local_updated {
                            tx.execute(
                                "UPDATE book_highlights
                                 SET color = ?1, note = ?2, updated_at = ?3
                                 WHERE id = ?4;",
                                params![color, note, hl_updated, hid],
                            )?;
                            outcome.highlights_merged += 1;
                            annotation_touched_books.insert(local_book.id.clone());
                        }
                    }
                    None => {
                        tx.execute(
                            "INSERT INTO book_highlights
                                (id, book_id, chapter_index, quote_text, prefix_context, suffix_context, color, note, created_at, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10);",
                            params![
                                hid,
                                local_book.id,
                                ch_idx,
                                quote,
                                hl.prefix_context,
                                hl.suffix_context,
                                color,
                                note,
                                hl.created_at,
                                hl_updated
                            ],
                        )?;
                        outcome.highlights_merged += 1;
                        annotation_touched_books.insert(local_book.id.clone());
                    }
                }
            }

            // 4. AI 阅读助手对话按 id 合并（跳过墓碑）
            for msg in &remote_book.ai_messages {
                let mid = msg.id.trim();
                if mid.is_empty()
                    || msg.content.trim().is_empty()
                    || !matches!(msg.role.as_str(), "user" | "assistant")
                    || tombstones.contains_key(&("ai_message".to_string(), mid.to_string()))
                {
                    continue;
                }
                let exists: i64 = tx.query_row(
                    "SELECT COUNT(1) FROM book_ai_messages WHERE id = ?1;",
                    params![mid],
                    |row| row.get(0),
                )?;
                if exists == 0 {
                    tx.execute(
                        "INSERT INTO book_ai_messages
                            (id, book_id, chapter_index, role, content, quote_text, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7);",
                        params![
                            mid,
                            local_book.id,
                            msg.chapter_index.max(0),
                            msg.role,
                            msg.content.trim(),
                            msg.quote_text.trim(),
                            msg.created_at
                        ],
                    )?;
                    outcome.ai_messages_merged += 1;
                }
            }

            // 5. 单书净化规则合并
            for rule in &remote_book.purify_rules {
                if merge_single_purify_rule(
                    tx,
                    rule,
                    "book",
                    Some(&local_book.id),
                    &tombstones,
                )? {
                    outcome.rules_merged += 1;
                }
            }
        }

        // 6. 全局净化规则合并
        for rule in &remote.global_purify_rules {
            if merge_single_purify_rule(tx, rule, "global", None, &tombstones)? {
                outcome.rules_merged += 1;
            }
        }

        // 7. 每日阅读统计按日期取 max(本地时长, 远端时长)
        for stat in &remote.daily_reading_stats {
            if stat.stat_date.len() != 10 {
                continue;
            }
            let r_secs = stat.duration_seconds.max(0);
            let r_chs = stat.chapters_read.max(0);
            let existing: Option<(i64, i64, i64)> = tx
                .query_row(
                    "SELECT duration_seconds, chapters_read, updated_at
                     FROM daily_reading_stats WHERE stat_date = ?1;",
                    params![stat.stat_date],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;

            match existing {
                Some((l_secs, l_chs, l_upd)) => {
                    let next_secs = l_secs.max(r_secs);
                    let next_chs = l_chs.max(r_chs);
                    if next_secs != l_secs || next_chs != l_chs {
                        let next_upd = l_upd.max(stat.updated_at).max(now);
                        tx.execute(
                            "UPDATE daily_reading_stats
                             SET duration_seconds = ?1, chapters_read = ?2, updated_at = ?3
                             WHERE stat_date = ?4;",
                            params![next_secs, next_chs, next_upd, stat.stat_date],
                        )?;
                        outcome.stats_merged += 1;
                    }
                }
                None => {
                    tx.execute(
                        "INSERT INTO daily_reading_stats
                            (stat_date, duration_seconds, chapters_read, updated_at)
                         VALUES (?1, ?2, ?3, ?4);",
                        params![stat.stat_date, r_secs, r_chs, stat.updated_at.max(now)],
                    )?;
                    outcome.stats_merged += 1;
                }
            }
        }

        // 8. 自定义分组顺序列表按 shelfGroupsUpdatedAt 时间戳合并（确保删除/重排分组不复活）
        let (local_groups, local_groups_ts) = settings_repo::get_shelf_groups_with_ts(tx)?;
        let remote_groups = settings_repo::normalize_shelf_groups_list(&remote.shelf_groups);
        let remote_groups_ts = remote.shelf_groups_updated_at.max(0);
        let active_book_groups: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT DISTINCT group_name FROM books WHERE group_name != '' ORDER BY group_name ASC;",
            )?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let remote_groups_win = remote_groups_ts > local_groups_ts
            || (remote_groups_ts == 0
                && local_groups_ts == 0
                && local_groups.is_empty()
                && !remote_groups.is_empty());
        let mut merged_groups = if remote_groups_win {
            remote_groups.clone()
        } else {
            local_groups.clone()
        };
        let mut seen_groups: HashSet<String> =
            merged_groups.iter().map(|g| g.to_lowercase()).collect();
        for used in active_book_groups {
            if seen_groups.insert(used.to_lowercase()) {
                merged_groups.push(used);
            }
        }
        let target_groups_ts = if remote_groups_win {
            remote_groups_ts.max(local_groups_ts)
        } else {
            local_groups_ts
        };
        if merged_groups != local_groups || (remote_groups_win && target_groups_ts > local_groups_ts)
        {
            let write_ts = if merged_groups != local_groups && !remote_groups_win {
                local_groups_ts.max(now)
            } else {
                target_groups_ts
            };
            settings_repo::set_shelf_groups_with_ts(tx, &merged_groups, write_ts)?;
            if merged_groups != local_groups {
                outcome.groups_updated = true;
            }
        }

        outcome.annotations_updated_book_ids = annotation_touched_books.into_iter().collect();
        Ok(outcome)
    })
}

fn merge_single_purify_rule(
    tx: &Connection,
    rule: &SyncPurifyRule,
    scope: &str,
    book_id: Option<&str>,
    tombstones: &HashMap<(String, String), i64>,
) -> AppResult<bool> {
    let sid = rule.id.trim();
    if sid.is_empty()
        || rule.name.trim().is_empty()
        || rule.pattern.is_empty()
        || tombstones.contains_key(&("purify_rule".to_string(), sid.to_string()))
    {
        return Ok(false);
    }
    if rule.is_regex && Regex::new(&rule.pattern).is_err() {
        return Ok(false);
    }
    let rule_updated = rule.updated_at.max(rule.created_at);

    let existing: Option<(i64, i64)> = tx
        .query_row(
            "SELECT id, updated_at FROM purify_rules WHERE sync_id = ?1;",
            params![sid],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;

    match existing {
        Some((local_id, local_updated)) => {
            if rule_updated > local_updated {
                tx.execute(
                    "UPDATE purify_rules
                     SET name = ?1, pattern = ?2, replacement = ?3, is_regex = ?4,
                         is_enabled = ?5, priority = ?6, updated_at = ?7
                     WHERE id = ?8;",
                    params![
                        rule.name.trim(),
                        rule.pattern,
                        rule.replacement,
                        if rule.is_regex { 1 } else { 0 },
                        if rule.is_enabled { 1 } else { 0 },
                        rule.priority,
                        rule_updated,
                        local_id
                    ],
                )?;
                return Ok(true);
            }
            Ok(false)
        }
        None => {
            tx.execute(
                "INSERT INTO purify_rules
                    (name, pattern, replacement, is_regex, is_enabled, scope, book_id, priority, is_builtin, created_at, updated_at, sync_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12);",
                params![
                    rule.name.trim(),
                    rule.pattern,
                    rule.replacement,
                    if rule.is_regex { 1 } else { 0 },
                    if rule.is_enabled { 1 } else { 0 },
                    scope,
                    book_id,
                    rule.priority,
                    if rule.is_builtin { 1 } else { 0 },
                    rule.created_at,
                    rule_updated,
                    sid
                ],
            )?;
            Ok(true)
        }
    }
}

/// 从当前本地数据库与需要无损保留的远端独有书籍构建零凭据、零本机路径的同步快照
pub fn build_sync_snapshot(
    db: &DbManager,
    preserved_remote_books: &[SyncBookEntry],
    known_book_file_paths: &HashMap<String, String>,
    now: i64,
) -> AppResult<SyncStateSnapshot> {
    let cutoff_ms = now.saturating_sub(TOMBSTONE_TTL_MS);

    db.with_read(|conn| {
        let local_books = load_local_books_with_conn(conn)?;
        let mut books = Vec::with_capacity(local_books.len() + preserved_remote_books.len());
        let mut used_sync_keys = HashSet::new();

        for book in &local_books {
            let sync_key = compute_book_sync_key(
                book.external_source_key.as_deref(),
                &book.title,
                &book.author,
            );
            used_sync_keys.insert(sync_key.clone());

            let progress = conn
                .query_row(
                    "SELECT chapter_index, scroll_ratio, read_percent, anchor_snippet, updated_at
                     FROM reading_progress WHERE book_id = ?1;",
                    params![book.id],
                    |row| {
                        Ok(SyncReadingProgress {
                            chapter_index: row.get(0)?,
                            scroll_ratio: row.get(1)?,
                            read_percent: row.get(2)?,
                            anchor_snippet: row.get(3)?,
                            updated_at: row.get(4)?,
                        })
                    },
                )
                .optional()?;

            let bookmarks: Vec<SyncBookmark> = {
                let mut stmt = conn.prepare(
                    "SELECT sync_id, id, chapter_index, chapter_title, scroll_ratio, excerpt, note, created_at, updated_at
                     FROM bookmarks
                     WHERE book_id = ?1
                     ORDER BY sync_id ASC, id ASC;",
                )?;
                let rows = stmt.query_map(params![book.id], |row| {
                    let sync_id: Option<String> = row.get(0)?;
                    let row_id: i64 = row.get(1)?;
                    let created_at: i64 = row.get(7)?;
                    let updated_at: i64 = row.get(8)?;
                    Ok(SyncBookmark {
                        id: sync_id
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| format!("bm-local-{row_id}")),
                        chapter_index: row.get(2)?,
                        chapter_title: row.get(3)?,
                        scroll_ratio: row.get(4)?,
                        excerpt: row.get(5)?,
                        note: row.get(6)?,
                        created_at,
                        updated_at: if updated_at > 0 { updated_at } else { created_at },
                    })
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            };

            let highlights: Vec<SyncHighlight> = {
                let mut stmt = conn.prepare(
                    "SELECT id, chapter_index, quote_text, prefix_context, suffix_context, color, note, created_at, updated_at
                     FROM book_highlights
                     WHERE book_id = ?1
                     ORDER BY id ASC;",
                )?;
                let rows = stmt.query_map(params![book.id], |row| {
                    Ok(SyncHighlight {
                        id: row.get(0)?,
                        chapter_index: row.get(1)?,
                        quote_text: row.get(2)?,
                        prefix_context: row.get(3)?,
                        suffix_context: row.get(4)?,
                        color: row.get(5)?,
                        note: row.get(6)?,
                        created_at: row.get(7)?,
                        updated_at: row.get(8)?,
                    })
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            };

            let ai_messages: Vec<SyncAiMessage> = {
                let mut stmt = conn.prepare(
                    "SELECT id, chapter_index, role, content, quote_text, created_at
                     FROM book_ai_messages
                     WHERE book_id = ?1
                     ORDER BY id ASC;",
                )?;
                let rows = stmt.query_map(params![book.id], |row| {
                    Ok(SyncAiMessage {
                        id: row.get(0)?,
                        chapter_index: row.get(1)?,
                        role: row.get(2)?,
                        content: row.get(3)?,
                        quote_text: row.get(4)?,
                        created_at: row.get(5)?,
                    })
                })?;
                rows.collect::<Result<Vec<_>, _>>()?
            };

            let purify_rules = load_sync_purify_rules(conn, "book", Some(&book.id))?;
            let book_file_path = known_book_file_paths
                .get(&book.id)
                .filter(|p| is_safe_remote_book_rel_path(p))
                .cloned();

            books.push(SyncBookEntry {
                sync_key,
                external_source_key: book.external_source_key.clone(),
                title: book.title.clone(),
                author: book.author.clone(),
                format: book.format.clone(),
                file_hash: book.file_hash.clone(),
                file_size: book.file_size,
                book_file_path,
                reading_status: book.reading_status.clone(),
                is_pinned: book.is_pinned,
                group_name: book.group_name.clone(),
                group_updated_at: book.group_updated_at,
                last_read_at: book.last_read_at,
                progress,
                bookmarks,
                highlights,
                ai_messages,
                purify_rules,
            });
        }

        // 无损保留远端独有且未在本地出现的书籍记录
        for remote_only in preserved_remote_books {
            if !used_sync_keys.contains(&remote_only.sync_key) {
                books.push(remote_only.clone());
            }
        }

        let global_purify_rules = load_sync_purify_rules(conn, "global", None)?;

        let daily_reading_stats: Vec<SyncDailyStat> = {
            let mut stmt = conn.prepare(
                "SELECT stat_date, duration_seconds, chapters_read, updated_at
                 FROM daily_reading_stats
                 ORDER BY stat_date ASC;",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(SyncDailyStat {
                    stat_date: row.get(0)?,
                    duration_seconds: row.get(1)?,
                    chapters_read: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        let mut deleted_ids = SyncDeletedIds::default();
        {
            let mut stmt = conn.prepare(
                "SELECT entity_type, entity_id, deleted_at
                 FROM sync_tombstones
                 WHERE deleted_at >= ?1
                 ORDER BY entity_type ASC, entity_id ASC;",
            )?;
            let rows = stmt.query_map(params![cutoff_ms], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows {
                let (et, id, deleted_at) = row?;
                let tomb = SyncTombstone { id, deleted_at };
                match et.as_str() {
                    "bookmark" => deleted_ids.bookmarks.push(tomb),
                    "highlight" => deleted_ids.highlights.push(tomb),
                    "ai_message" => deleted_ids.ai_messages.push(tomb),
                    "purify_rule" => deleted_ids.purify_rules.push(tomb),
                    _ => {}
                }
            }
        }

        let (shelf_groups, shelf_groups_updated_at) = settings_repo::get_shelf_groups_with_ts(conn)?;

        let mut snapshot = SyncStateSnapshot {
            schema_version: SNAPSHOT_SCHEMA_VERSION,
            updated_at: now,
            books,
            global_purify_rules,
            daily_reading_stats,
            deleted_ids,
            shelf_groups,
            shelf_groups_updated_at,
        };
        normalize_snapshot(&mut snapshot);
        Ok(snapshot)
    })
}

fn load_sync_purify_rules(
    conn: &Connection,
    scope: &str,
    book_id: Option<&str>,
) -> AppResult<Vec<SyncPurifyRule>> {
    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<SyncPurifyRule> {
        let sync_id: Option<String> = row.get(0)?;
        let row_id: i64 = row.get(1)?;
        let name: String = row.get(2)?;
        let is_builtin = row.get::<_, i64>(8)? != 0;
        let id = sync_id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if is_builtin {
                    builtin_purify_rule_sync_id(&name)
                } else {
                    format!("pr-local-{row_id}")
                }
            });
        Ok(SyncPurifyRule {
            id,
            name,
            pattern: row.get(3)?,
            replacement: row.get(4)?,
            is_regex: row.get::<_, i64>(5)? != 0,
            is_enabled: row.get::<_, i64>(6)? != 0,
            priority: row.get(7)?,
            is_builtin,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
        })
    };

    match book_id {
        Some(bid) => {
            let mut stmt = conn.prepare(
                "SELECT sync_id, id, name, pattern, replacement, is_regex, is_enabled, priority, is_builtin, created_at, updated_at
                 FROM purify_rules
                 WHERE scope = ?1 AND book_id = ?2
                 ORDER BY sync_id ASC, id ASC;",
            )?;
            let rows = stmt.query_map(params![scope, bid], map_row)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }
        None => {
            let mut stmt = conn.prepare(
                "SELECT sync_id, id, name, pattern, replacement, is_regex, is_enabled, priority, is_builtin, created_at, updated_at
                 FROM purify_rules
                 WHERE scope = ?1 AND book_id IS NULL
                 ORDER BY sync_id ASC, id ASC;",
            )?;
            let rows = stmt.query_map(params![scope], map_row)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }
    }
}

async fn download_missing_remote_books(
    app: Option<&AppHandle>,
    db: &Arc<DbManager>,
    data_dir: &Path,
    client: &Client,
    config: &WebDavConfig,
    remote_books: &[SyncBookEntry],
) -> AppResult<usize> {
    if !config.sync_books || remote_books.is_empty() {
        return Ok(0);
    }

    let db_for_read = Arc::clone(db);
    let local_books = tokio::task::spawn_blocking(move || {
        db_for_read.with_read(load_local_books_with_conn)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;
    let (ext_map, ta_map, hash_map) = build_local_lookup_maps(&local_books);

    let mut to_download: Vec<&SyncBookEntry> = Vec::new();
    for rb in remote_books {
        if rb.file_size > MAX_SYNC_BOOK_BYTES as i64 {
            continue;
        }
        let Some(rel_path) = rb
            .book_file_path
            .as_deref()
            .filter(|p| is_safe_remote_book_rel_path(p))
        else {
            continue;
        };
        if match_local_book_index(rb, &local_books, &ext_map, &ta_map, &hash_map).is_none() {
            let _ = rel_path;
            to_download.push(rb);
        }
    }

    if to_download.is_empty() {
        return Ok(0);
    }

    let stamp = now_millis();
    let tmp_dir = data_dir.join("tmp-webdav").join(stamp.to_string());
    let mut imported_count = 0usize;

    for rb in to_download {
        let Some(rel_path) = rb.book_file_path.as_deref() else {
            continue;
        };
        let ext = rel_path
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_else(|| "txt".to_string());
        let file_name = sanitize_download_filename(&rb.title, &rb.file_hash, &ext);
        let dest_path = tmp_dir.join(&file_name);

        let downloaded = match download_remote_book(client, config, rel_path, &dest_path).await {
            Ok(ok) => ok,
            Err(err) => {
                startup_log::log_warn(
                    "webdav.download_book",
                    &format!("下载远端书籍《{}》失败，已跳过：{err}", rb.title),
                );
                let _ = fs::remove_file(&dest_path);
                continue;
            }
        };
        if !downloaded {
            let _ = fs::remove_file(&dest_path);
            continue;
        }

        let db_import = Arc::clone(db);
        let data_dir_owned = data_dir.to_path_buf();
        let path_str = dest_path.to_string_lossy().to_string();
        let ext_key_owned = rb.external_source_key.clone();
        let title_owned = rb.title.clone();
        let author_owned = rb.author.clone();

        let import_res = tokio::task::spawn_blocking(move || {
            let res = engine::import_or_update_book(
                &db_import,
                &data_dir_owned,
                &path_str,
                ImportOrUpdateOptions {
                    external_source_key: ext_key_owned.as_deref(),
                    match_by_source_path: false,
                    source_path_override: Some(""),
                },
                |_| {},
            );
            if let Some(book) = res.book.as_ref() {
                if !title_owned.trim().is_empty()
                    && (book.title != title_owned || book.author != author_owned)
                {
                    let _ = books_repo::update_book_meta(
                        &db_import,
                        &book.id,
                        &BookMetaPatch {
                            title: Some(title_owned),
                            author: Some(author_owned),
                            ..Default::default()
                        },
                    );
                }
            }
            res
        })
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?;

        let _ = fs::remove_file(&dest_path);

        if matches!(import_res.status.as_str(), "imported" | "updated") {
            imported_count += 1;
            if let (Some(handle), Some(book)) = (app, import_res.book) {
                let _ = handle.emit_to(
                    "main",
                    "app://library-updated",
                    LibraryUpdatedEvent {
                        book_id: book.id,
                        title: book.title,
                        action: import_res.status,
                        total_chapters: book.total_chapters,
                        source: "webdav".to_string(),
                    },
                );
            }
        }
    }

    let _ = fs::remove_dir_all(&tmp_dir);
    Ok(imported_count)
}

async fn upload_missing_local_books(
    db: &Arc<DbManager>,
    data_dir: &Path,
    client: &Client,
    config: &WebDavConfig,
    known_paths: &mut HashMap<String, String>,
) -> AppResult<usize> {
    if !config.sync_books {
        return Ok(0);
    }

    let db_for_read = Arc::clone(db);
    let local_books = tokio::task::spawn_blocking(move || {
        db_for_read.with_read(load_local_books_with_conn)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;

    let mut uploaded_count = 0usize;
    for book in &local_books {
        let Some((local_file, rel_path)) = resolve_uploadable_book_file(data_dir, book) else {
            continue;
        };
        if known_paths.get(&book.id).map(String::as_str) == Some(rel_path.as_str()) {
            continue;
        }
        if remote_book_exists(client, config, &rel_path).await? {
            known_paths.insert(book.id.clone(), rel_path);
            continue;
        }
        upload_remote_book(client, config, &rel_path, &local_file).await?;
        known_paths.insert(book.id.clone(), rel_path);
        uploaded_count += 1;
    }

    Ok(uploaded_count)
}

/// 执行一次完整的 WebDAV 双向同步（带并发锁、合并前滚动备份、304 增量推送与事件通知）
pub async fn run_sync(
    app: Option<&AppHandle>,
    db: Arc<DbManager>,
    data_dir: PathBuf,
    sync_lock: Arc<AsyncMutex<()>>,
    silent: bool,
) -> AppResult<WebDavSyncSummary> {
    let _guard = sync_lock.lock().await;

    let db_for_settings = Arc::clone(&db);
    let settings = tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db_for_settings))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))??;
    let config = validate_webdav_settings(&settings)?;
    let client = http_client(config.loopback)?;

    ensure_remote_dirs(client, &config, config.sync_books).await?;

    let mut cache = load_local_cache(&data_dir, &config.base_url);
    let if_none_match = cache.etag.as_deref();
    let fetch_res = fetch_remote_state(client, &config, if_none_match).await?;
    let now = now_millis();

    let mut summary = WebDavSyncSummary {
        synced_at: now,
        ..Default::default()
    };

    let mut annotations_updated_book_ids: Vec<String> = Vec::new();
    let mut preserved_remote_books: Vec<SyncBookEntry>;
    let mut known_book_paths: HashMap<String, String> = HashMap::new();
    let remote_hash_before: Option<String>;
    let mut next_etag = cache.etag.clone();

    match fetch_res {
        RemoteFetchResult::Found { snapshot, etag } => {
            let snapshot = *snapshot;
            next_etag = etag;
            remote_hash_before = Some(canonical_snapshot_hash(&snapshot)?);

            // 合并写入 SQLite 前，先落盘/覆盖本地滚动备份 pre-sync-backup.db
            let db_backup = Arc::clone(&db);
            let backup_path = data_dir.join(PRE_SYNC_BACKUP_FILE);
            tokio::task::spawn_blocking(move || db_backup.write_rolling_backup(&backup_path))
                .await
                .map_err(|e| AppError::Internal(e.to_string()))??;

            // 若开启同步原书，先串行拉取本地缺失的远端原书并入库
            if config.sync_books {
                summary.books_imported = download_missing_remote_books(
                    app,
                    &db,
                    &data_dir,
                    client,
                    &config,
                    &snapshot.books,
                )
                .await?;
            }

            // 双向合并至本地 SQLite
            let db_merge = Arc::clone(&db);
            let snapshot_for_merge = snapshot.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                apply_remote_snapshot_to_db(&db_merge, &snapshot_for_merge, now)
            })
            .await
            .map_err(|e| AppError::Internal(e.to_string()))??;

            summary.books_matched = outcome.books_matched;
            summary.progress_updated = outcome.progress_updated;
            summary.bookmarks_merged = outcome.bookmarks_merged;
            summary.highlights_merged = outcome.highlights_merged;
            summary.ai_messages_merged = outcome.ai_messages_merged;
            summary.rules_merged = outcome.rules_merged;
            summary.stats_merged = outcome.stats_merged;
            summary.groups_updated = outcome.groups_updated;
            annotations_updated_book_ids = outcome.annotations_updated_book_ids;
            preserved_remote_books = outcome.preserved_remote_books;
            known_book_paths = outcome.remote_book_paths;
        }
        RemoteFetchResult::NotModified => {
            summary.remote_not_modified = true;
            remote_hash_before = if cache.last_snapshot_hash.is_empty() {
                None
            } else {
                Some(cache.last_snapshot_hash.clone())
            };
            preserved_remote_books = cache.preserved_remote_books.clone();
            known_book_paths = cache.known_book_paths.clone();

            // 若开启了同步原书且缓存的远端独有书中有尚未下载到本地的原书，仍尝试下载并合并
            if config.sync_books && !preserved_remote_books.is_empty() {
                let imported = download_missing_remote_books(
                    app,
                    &db,
                    &data_dir,
                    client,
                    &config,
                    &preserved_remote_books,
                )
                .await?;
                if imported > 0 {
                    summary.books_imported = imported;
                    let db_backup = Arc::clone(&db);
                    let backup_path = data_dir.join(PRE_SYNC_BACKUP_FILE);
                    tokio::task::spawn_blocking(move || {
                        db_backup.write_rolling_backup(&backup_path)
                    })
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))??;

                    let pseudo_snapshot = SyncStateSnapshot {
                        schema_version: SNAPSHOT_SCHEMA_VERSION,
                        updated_at: now,
                        books: preserved_remote_books.clone(),
                        ..Default::default()
                    };
                    let db_merge = Arc::clone(&db);
                    let outcome = tokio::task::spawn_blocking(move || {
                        apply_remote_snapshot_to_db(&db_merge, &pseudo_snapshot, now)
                    })
                    .await
                    .map_err(|e| AppError::Internal(e.to_string()))??;

                    summary.books_matched = outcome.books_matched;
                    summary.progress_updated = outcome.progress_updated;
                    summary.bookmarks_merged = outcome.bookmarks_merged;
                    summary.highlights_merged = outcome.highlights_merged;
                    summary.ai_messages_merged = outcome.ai_messages_merged;
                    summary.rules_merged = outcome.rules_merged;
                    summary.stats_merged = outcome.stats_merged;
                    summary.groups_updated = outcome.groups_updated;
                    annotations_updated_book_ids = outcome.annotations_updated_book_ids;
                    preserved_remote_books = outcome.preserved_remote_books;
                    known_book_paths.extend(outcome.remote_book_paths);
                }
            }
        }
        RemoteFetchResult::NotFound => {
            next_etag = None;
            remote_hash_before = None;
            preserved_remote_books = Vec::new();
            let db_prune = Arc::clone(&db);
            let cutoff = now.saturating_sub(TOMBSTONE_TTL_MS);
            tokio::task::spawn_blocking(move || {
                db_prune.with_write(|conn| prune_expired_tombstones(conn, cutoff))
            })
            .await
            .map_err(|e| AppError::Internal(e.to_string()))??;
        }
    }

    // 开启同步原书时，串行上传本地缺失且 <= 50 MiB 的原书文件
    if config.sync_books {
        summary.books_uploaded = upload_missing_local_books(
            &db,
            &data_dir,
            client,
            &config,
            &mut known_book_paths,
        )
        .await?;
    }

    // 生成合并后的最新快照（严格不含凭据与本机路径，且无损保留远端独有书籍）
    let db_snap = Arc::clone(&db);
    let preserved_for_build = preserved_remote_books.clone();
    let paths_for_build = known_book_paths.clone();
    let final_snapshot = tokio::task::spawn_blocking(move || {
        build_sync_snapshot(&db_snap, &preserved_for_build, &paths_for_build, now)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;
    let final_hash = canonical_snapshot_hash(&final_snapshot)?;

    // 即使 GET 返回 304，只要本地自上次同步后产生新变更（哈希变化）或上传了新原书，仍必须 PUT 推送至云端
    let should_upload = match remote_hash_before.as_deref() {
        Some(prev) => prev != final_hash || summary.books_uploaded > 0,
        None => true,
    };

    if should_upload {
        let put_etag = put_remote_state(client, &config, &final_snapshot).await?;
        next_etag = put_etag;
        summary.uploaded_snapshot = true;
    }

    // 持久化最近同步时间戳与本地 ETag/快照缓存
    let db_ts = Arc::clone(&db);
    tokio::task::spawn_blocking(move || {
        settings_repo::update_app_settings(
            &db_ts,
            &AppSettingsPatch {
                webdav_last_sync_at: Some(now),
                ..Default::default()
            },
        )
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))??;

    cache = LocalSyncCache {
        base_url: config.base_url,
        etag: next_etag,
        last_snapshot_hash: final_hash,
        preserved_remote_books,
        known_book_paths,
    };
    save_local_cache(&data_dir, &cache);

    if let Some(handle) = app {
        let _ = handle.emit_to(
            "main",
            "webdav://sync-completed",
            WebDavSyncCompletedEvent {
                synced_at: now,
                silent,
                updated_progress_books: summary.progress_updated.clone(),
                books_imported: summary.books_imported,
                annotations_updated_book_ids,
                rules_merged: summary.rules_merged,
                stats_merged: summary.stats_merged,
                groups_updated: summary.groups_updated,
            },
        );
    }

    Ok(summary)
}
