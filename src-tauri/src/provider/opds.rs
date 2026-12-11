use crate::error::{AppError, AppResult};
use crate::models::{now_millis, AppSettings};
use crate::provider::{
    BookDetailPreview, BookProvider, BoxFuture, CreatedRemoteJob, DownloadedArtifact,
    ProviderStatus, RemoteJobSnapshot, RemoteJobState, SearchBookItem,
};
use crate::system::startup_log;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use futures_util::StreamExt;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use reqwest::{Client, Response, StatusCode};
use roxmltree::{Document, Node};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use url::Url;

pub const PROVIDER_ID: &str = "opds";
pub const PROVIDER_NAME: &str = "OPDS 书库";

const USER_AGENT_VALUE: &str = "QuietRead/1.1 OPDSClient";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const COVER_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_COVER_BYTES: usize = 512 * 1024;
const MAX_XML_BYTES: usize = 8 * 1024 * 1024;
const MAX_DOWNLOAD_BYTES: usize = 512 * 1024 * 1024;
const MAX_FALLBACK_ENTRIES: usize = 100;
const MAX_CACHED_ENTRIES: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpdsEntryRecord {
    pub book_id: String,
    pub title: String,
    pub author: String,
    pub summary: String,
    pub categories: Vec<String>,
    pub cover_url: Option<String>,
    pub thumbnail_url: Option<String>,
    pub download_url: String,
    pub file_ext: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedOpdsFeed {
    pub title: String,
    pub search_template: Option<String>,
    pub opensearch_desc_url: Option<String>,
    pub search_feed_url: Option<String>,
    pub entries: Vec<OpdsEntryRecord>,
}

#[derive(Default)]
struct OpdsCache {
    entries: HashMap<String, OpdsEntryRecord>,
    canceled_jobs: HashSet<String>,
}

pub struct OpdsProvider {
    data_dir: PathBuf,
    local_client: Result<Client, String>,
    remote_client: Result<Client, String>,
    cache: Mutex<OpdsCache>,
}

impl OpdsProvider {
    pub fn new(data_dir: PathBuf) -> Self {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let local_client = Client::builder()
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|err| format!("初始化本地 OPDS HTTP 客户端失败：{err}"));
        let remote_client = match Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
        {
            Ok(client) => Ok(client),
            Err(err) => {
                startup_log::log_warn(
                    "opds.remote_client",
                    &format!("按系统代理初始化 OPDS HTTP 客户端失败，尝试直连回退：{err}"),
                );
                Client::builder()
                    .no_proxy()
                    .connect_timeout(CONNECT_TIMEOUT)
                    .timeout(REQUEST_TIMEOUT)
                    .build()
                    .map_err(|fallback_err| format!("初始化 OPDS HTTP 客户端失败：{fallback_err}"))
            }
        };
        Self {
            data_dir,
            local_client,
            remote_client,
            cache: Mutex::new(OpdsCache::default()),
        }
    }

    fn normalized_base_url(settings: &AppSettings) -> AppResult<Url> {
        let trimmed = settings.opds_base_url.trim();
        if trimmed.is_empty() {
            return Err(AppError::ProviderUnavailable(
                "尚未配置 OPDS 电子书库地址".to_string(),
            ));
        }
        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
            return Err(AppError::InvalidArgument(
                "OPDS 目录地址需以 http:// 或 https:// 开头".to_string(),
            ));
        }
        Url::parse(trimmed).map_err(|_| AppError::InvalidArgument("OPDS 目录地址格式无效".to_string()))
    }

    fn client_for(&self, target: &Url) -> AppResult<&Client> {
        let selected = if is_loopback_url(target) {
            &self.local_client
        } else {
            &self.remote_client
        };
        selected
            .as_ref()
            .map_err(|msg| AppError::ProviderUnavailable(msg.clone()))
    }

    fn build_auth_header(settings: &AppSettings) -> Option<String> {
        let user = settings.opds_username.trim();
        let pass = settings.opds_password.as_str();
        if user.is_empty() && pass.is_empty() {
            return None;
        }
        let encoded = BASE64_STANDARD.encode(format!("{user}:{pass}"));
        Some(format!("Basic {encoded}"))
    }

    async fn get_response(
        &self,
        settings: &AppSettings,
        origin_base: &Url,
        target_url: &str,
        accept: &str,
        timeout: Option<Duration>,
    ) -> AppResult<Response> {
        let parsed =
            Url::parse(target_url).map_err(|_| AppError::InvalidArgument("无效的 OPDS 请求地址".to_string()))?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err(AppError::InvalidArgument(
                "仅支持 http:// 或 https:// 协议地址".to_string(),
            ));
        }
        let client = self.client_for(&parsed)?;
        let mut req = client
            .get(parsed.clone())
            .header(USER_AGENT, USER_AGENT_VALUE)
            .header(ACCEPT, accept);
        if let Some(limit) = timeout {
            req = req.timeout(limit);
        }
        // 仅在同源地址上附带 Basic Auth，避免外链或跨站资源泄露凭据
        if is_same_origin(origin_base, &parsed) {
            if let Some(auth) = Self::build_auth_header(settings) {
                req = req.header(AUTHORIZATION, auth);
            }
        }
        req.send()
            .await
            .map_err(|err| AppError::ProviderUnavailable(format!("请求 OPDS 书库失败：{err}")))
    }

    async fn fetch_xml(
        &self,
        settings: &AppSettings,
        origin_base: &Url,
        target_url: &str,
    ) -> AppResult<(String, String)> {
        let resp = self
            .get_response(
                settings,
                origin_base,
                target_url,
                "application/atom+xml, application/xml, text/xml;q=0.9, */*;q=0.5",
                None,
            )
            .await?;
        let final_url = resp.url().to_string();
        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(AppError::ProviderAuthFailed(
                "OPDS 书库认证失败，请检查用户名与密码".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(AppError::ProviderUnavailable(format!(
                "OPDS 书库返回异常状态码：{}",
                status.as_u16()
            )));
        }
        let bytes = read_bytes_limited(resp, MAX_XML_BYTES, "OPDS 目录体积过大").await?;
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::ProviderUnavailable("OPDS 目录不是有效的 UTF-8 文本".to_string()))?;
        Ok((text, final_url))
    }

    async fn fetch_cover_data_url(
        &self,
        settings: &AppSettings,
        origin_base: &Url,
        cover_url: &str,
    ) -> Option<String> {
        let resp = self
            .get_response(
                settings,
                origin_base,
                cover_url,
                "image/webp, image/jpeg, image/png, image/gif, image/*;q=0.8",
                Some(COVER_TIMEOUT),
            )
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        if let Some(len) = resp.content_length() {
            if len as usize > MAX_COVER_BYTES {
                return None;
            }
        }
        let header_mime = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.split(';').next())
            .map(|s| s.trim().to_ascii_lowercase());
        let bytes = read_bytes_limited(resp, MAX_COVER_BYTES, "封面超出体积上限")
            .await
            .ok()?;
        if bytes.is_empty() {
            return None;
        }
        let mime = sniff_image_mime(&bytes, header_mime.as_deref())?;
        let encoded = BASE64_STANDARD.encode(&bytes);
        Some(format!("data:{mime};base64,{encoded}"))
    }

    fn remember_entries(&self, records: &[OpdsEntryRecord]) {
        let Ok(mut guard) = self.cache.lock() else {
            return;
        };
        if guard.entries.len() + records.len() > MAX_CACHED_ENTRIES {
            guard.entries.clear();
        }
        for rec in records {
            guard.entries.insert(rec.book_id.clone(), rec.clone());
        }
    }

    fn get_cached_entry(&self, book_id: &str) -> Option<OpdsEntryRecord> {
        self.cache
            .lock()
            .ok()
            .and_then(|guard| guard.entries.get(book_id).cloned())
    }

    async fn resolve_search_template(
        &self,
        settings: &AppSettings,
        origin_base: &Url,
        root_feed: &ParsedOpdsFeed,
    ) -> Option<String> {
        if let Some(tpl) = &root_feed.search_template {
            return Some(tpl.clone());
        }
        if let Some(desc_url) = &root_feed.opensearch_desc_url {
            if let Ok((xml, final_url)) = self.fetch_xml(settings, origin_base, desc_url).await {
                if let Ok(Some(tpl)) = parse_opensearch_description(&xml, &final_url) {
                    return Some(tpl);
                }
            }
        }
        None
    }

    async fn search_entries(
        &self,
        settings: &AppSettings,
        keyword: &str,
    ) -> AppResult<Vec<OpdsEntryRecord>> {
        let kw = keyword.trim();
        if kw.is_empty() {
            return Ok(Vec::new());
        }
        let origin_base = Self::normalized_base_url(settings)?;
        let (root_xml, root_final_url) = self
            .fetch_xml(settings, &origin_base, origin_base.as_str())
            .await?;
        let root_feed = parse_opds_feed(&root_xml, &root_final_url, Some(MAX_FALLBACK_ENTRIES))?;

        // 1. 优先使用 OPDS 声明的 OpenSearch 搜索模板
        if let Some(template) = self
            .resolve_search_template(settings, &origin_base, &root_feed)
            .await
        {
            let search_url = expand_search_template(&template, kw);
            let (xml, final_url) = self.fetch_xml(settings, &origin_base, &search_url).await?;
            let feed = parse_opds_feed(&xml, &final_url, Some(MAX_FALLBACK_ENTRIES))?;
            self.remember_entries(&feed.entries);
            return Ok(feed.entries);
        }

        // 2. 尝试常见 ?q= 与 ?search= 查询参数（若服务端原样返回根目录 XML 则判定不支持查询）
        let query_base = root_feed
            .search_feed_url
            .as_deref()
            .unwrap_or(root_final_url.as_str());
        for param in ["q", "search"] {
            if let Some(candidate_url) = append_query_param(query_base, param, kw) {
                if let Ok((xml, final_url)) =
                    self.fetch_xml(settings, &origin_base, &candidate_url).await
                {
                    if xml == root_xml {
                        continue;
                    }
                    if let Ok(feed) = parse_opds_feed(&xml, &final_url, Some(MAX_FALLBACK_ENTRIES))
                    {
                        self.remember_entries(&feed.entries);
                        return Ok(feed.entries);
                    }
                }
            }
        }

        // 3. 均不支持时回退至根目录前 100 条条目，按书名/作者子串忽略大小写本地过滤
        let filtered = filter_entries_locally(&root_feed.entries, kw);
        self.remember_entries(&filtered);
        Ok(filtered)
    }

    async fn download_entry_to_temp(
        &self,
        settings: &AppSettings,
        origin_base: &Url,
        entry: &OpdsEntryRecord,
    ) -> AppResult<PathBuf> {
        let resp = self
            .get_response(
                settings,
                origin_base,
                &entry.download_url,
                "application/epub+zip, text/plain, application/octet-stream;q=0.9, */*;q=0.5",
                Some(Duration::from_secs(120)),
            )
            .await?;
        let status = resp.status();
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Err(AppError::ProviderAuthFailed(
                "下载电子书认证失败，请检查 OPDS 用户名与密码".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(AppError::ProviderUnavailable(format!(
                "下载电子书失败，状态码：{}",
                status.as_u16()
            )));
        }
        if let Some(len) = resp.content_length() {
            if len as usize > MAX_DOWNLOAD_BYTES {
                return Err(AppError::InvalidArgument("目标电子书文件过大，已取消下载".to_string()));
            }
        }

        let short_id: String = entry.book_id.chars().take(8).collect();
        let dir = self
            .data_dir
            .join("tmp-imports")
            .join(format!("opds-{}-{short_id}", now_millis()));
        fs::create_dir_all(&dir)?;
        let safe_stem = sanitize_filename(&entry.title, &entry.book_id);
        let file_path = dir.join(format!("{safe_stem}.{}", entry.file_ext));

        let mut file = File::create(&file_path)?;
        let mut total = 0usize;
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(err) => {
                    drop(file);
                    let _ = fs::remove_file(&file_path);
                    let _ = fs::remove_dir(&dir);
                    return Err(AppError::ProviderUnavailable(format!("下载电子书中断：{err}")));
                }
            };
            total = total.saturating_add(chunk.len());
            if total > MAX_DOWNLOAD_BYTES {
                drop(file);
                let _ = fs::remove_file(&file_path);
                let _ = fs::remove_dir(&dir);
                return Err(AppError::InvalidArgument("目标电子书文件过大，已取消下载".to_string()));
            }
            if let Err(err) = file.write_all(&chunk) {
                drop(file);
                let _ = fs::remove_file(&file_path);
                let _ = fs::remove_dir(&dir);
                return Err(err.into());
            }
        }
        file.flush()?;
        if total == 0 {
            drop(file);
            let _ = fs::remove_file(&file_path);
            let _ = fs::remove_dir(&dir);
            return Err(AppError::ProviderUnavailable("下载到的电子书文件为空".to_string()));
        }
        Ok(file_path)
    }
}

impl BookProvider for OpdsProvider {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn validate_configured(&self, settings: &AppSettings) -> AppResult<()> {
        let _ = Self::normalized_base_url(settings)?;
        Ok(())
    }

    fn check_status<'a>(&'a self, settings: &'a AppSettings) -> BoxFuture<'a, AppResult<ProviderStatus>> {
        Box::pin(async move {
            let raw = settings.opds_base_url.trim();
            if raw.is_empty() {
                return Ok(ProviderStatus {
                    provider_id: PROVIDER_ID.to_string(),
                    mode: "opds".to_string(),
                    configured: false,
                    connected: false,
                    version: None,
                    locked: false,
                    prewarm_in_progress: false,
                    prewarm_error: None,
                    message: "尚未配置 OPDS 电子书库地址".to_string(),
                    endpoint: None,
                });
            }
            let base = match Self::normalized_base_url(settings) {
                Ok(u) => u,
                Err(err) => {
                    return Ok(ProviderStatus {
                        provider_id: PROVIDER_ID.to_string(),
                        mode: "opds".to_string(),
                        configured: true,
                        connected: false,
                        version: None,
                        locked: false,
                        prewarm_in_progress: false,
                        prewarm_error: None,
                        message: err.to_string(),
                        endpoint: Some(raw.to_string()),
                    });
                }
            };
            match self.fetch_xml(settings, &base, base.as_str()).await {
                Ok((xml, final_url)) => match parse_opds_feed(&xml, &final_url, Some(MAX_FALLBACK_ENTRIES)) {
                    Ok(feed) => {
                        let title = if feed.title.is_empty() {
                            "OPDS 电子书库".to_string()
                        } else {
                            feed.title
                        };
                        let search_hint = if feed.search_template.is_some()
                            || feed.opensearch_desc_url.is_some()
                        {
                            "支持目录搜索"
                        } else {
                            "将自动探测查询或过滤根目录书目"
                        };
                        Ok(ProviderStatus {
                            provider_id: PROVIDER_ID.to_string(),
                            mode: "opds".to_string(),
                            configured: true,
                            connected: true,
                            version: Some("OPDS".to_string()),
                            locked: Self::build_auth_header(settings).is_some(),
                            prewarm_in_progress: false,
                            prewarm_error: None,
                            message: format!("已连接：{title}（{search_hint}）"),
                            endpoint: Some(base.to_string()),
                        })
                    }
                    Err(err) => Ok(ProviderStatus {
                        provider_id: PROVIDER_ID.to_string(),
                        mode: "opds".to_string(),
                        configured: true,
                        connected: false,
                        version: None,
                        locked: false,
                        prewarm_in_progress: false,
                        prewarm_error: None,
                        message: format!("目标地址不是有效的 OPDS Atom 目录：{err}"),
                        endpoint: Some(base.to_string()),
                    }),
                },
                Err(err) => Ok(ProviderStatus {
                    provider_id: PROVIDER_ID.to_string(),
                    mode: "opds".to_string(),
                    configured: true,
                    connected: false,
                    version: None,
                    locked: false,
                    prewarm_in_progress: false,
                    prewarm_error: None,
                    message: err.to_string(),
                    endpoint: Some(base.to_string()),
                }),
            }
        })
    }

    fn search_books<'a>(
        &'a self,
        settings: &'a AppSettings,
        keyword: &'a str,
    ) -> BoxFuture<'a, AppResult<Vec<SearchBookItem>>> {
        Box::pin(async move {
            let entries = self.search_entries(settings, keyword).await?;
            Ok(entries
                .into_iter()
                .map(|entry| SearchBookItem {
                    provider_id: PROVIDER_ID.to_string(),
                    external_source_key: format!("{PROVIDER_ID}:{}", entry.book_id),
                    book_id: entry.book_id,
                    title: entry.title,
                    author: entry.author,
                    status_text: Some(entry.file_ext.to_ascii_uppercase()),
                    word_count_text: None,
                    category: entry.categories.first().cloned(),
                    summary: if entry.summary.is_empty() {
                        None
                    } else {
                        Some(truncate_chars(&entry.summary, 160))
                    },
                })
                .collect())
        })
    }

    fn get_book_preview<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
    ) -> BoxFuture<'a, AppResult<BookDetailPreview>> {
        Box::pin(async move {
            let entry = self
                .get_cached_entry(book_id)
                .ok_or_else(|| AppError::NotFound("该 OPDS 书目缓存已过期，请重新搜索".to_string()))?;
            let origin_base = Self::normalized_base_url(settings)?;

            let mut cover_data_url = None;
            for candidate in [entry.cover_url.as_deref(), entry.thumbnail_url.as_deref()]
                .into_iter()
                .flatten()
            {
                if let Some(url) = self
                    .fetch_cover_data_url(settings, &origin_base, candidate)
                    .await
                {
                    cover_data_url = Some(url);
                    break;
                }
            }

            Ok(BookDetailPreview {
                provider_id: PROVIDER_ID.to_string(),
                external_source_key: format!("{PROVIDER_ID}:{}", entry.book_id),
                book_id: entry.book_id,
                title: entry.title,
                original_title: None,
                author: entry.author,
                description: entry.summary,
                tags: entry.categories.clone(),
                cover_data_url,
                finished: None,
                chapter_count: 0,
                word_count: None,
                score: None,
                read_count_text: Some(entry.file_ext.to_ascii_uppercase()),
                category: entry.categories.first().cloned(),
                first_chapter_title: None,
                last_chapter_title: None,
            })
        })
    }

    fn create_remote_job<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
    ) -> BoxFuture<'a, AppResult<CreatedRemoteJob>> {
        Box::pin(async move {
            self.validate_configured(settings)?;
            Ok(CreatedRemoteJob {
                remote_job_id: format!("opds:{book_id}:{}", now_millis()),
                format_warning: Some("正在准备从 OPDS 书库下载…".to_string()),
            })
        })
    }

    fn poll_remote_job<'a>(
        &'a self,
        _settings: &'a AppSettings,
        remote_job_id: &'a str,
    ) -> BoxFuture<'a, AppResult<RemoteJobSnapshot>> {
        Box::pin(async move {
            let canceled = self
                .cache
                .lock()
                .map(|mut g| g.canceled_jobs.remove(remote_job_id))
                .unwrap_or(false);
            if canceled {
                return Ok(RemoteJobSnapshot {
                    state: RemoteJobState::Canceled,
                    title: None,
                    author: None,
                    saved_chapters: 0,
                    chapter_total: 0,
                    percent: 0,
                    message: Some("已取消下载".to_string()),
                    created_ms: 0,
                    book_name_options: Vec::new(),
                    format_options: Vec::new(),
                });
            }
            let book_id = remote_job_id
                .strip_prefix("opds:")
                .and_then(|rest| rest.rsplit_once(':'))
                .map(|(id, _)| id)
                .unwrap_or("");
            let cached = self.get_cached_entry(book_id);
            Ok(RemoteJobSnapshot {
                state: RemoteJobState::Done,
                title: cached.as_ref().map(|e| e.title.clone()),
                author: cached.as_ref().map(|e| e.author.clone()),
                saved_chapters: 0,
                chapter_total: 0,
                percent: 50,
                message: Some("正在下载电子书文件…".to_string()),
                created_ms: now_millis().max(0) as u64,
                book_name_options: Vec::new(),
                format_options: Vec::new(),
            })
        })
    }

    fn resolve_pending_prompts<'a>(
        &'a self,
        _settings: &'a AppSettings,
        _remote_job_id: &'a str,
        _book_name: Option<&'a str>,
        _format: Option<&'a str>,
    ) -> BoxFuture<'a, AppResult<()>> {
        Box::pin(async { Ok(()) })
    }

    fn cancel_remote_job<'a>(
        &'a self,
        _settings: &'a AppSettings,
        remote_job_id: &'a str,
    ) -> BoxFuture<'a, AppResult<()>> {
        Box::pin(async move {
            if let Ok(mut guard) = self.cache.lock() {
                guard.canceled_jobs.insert(remote_job_id.to_string());
            }
            Ok(())
        })
    }

    fn fetch_job_artifact<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
        title_hints: &'a [String],
        _remote_created_ms: u64,
    ) -> BoxFuture<'a, AppResult<DownloadedArtifact>> {
        Box::pin(async move {
            let origin_base = Self::normalized_base_url(settings)?;
            let mut target = self.get_cached_entry(book_id);
            if target.is_none() {
                // 应用重启后触发追更时，按书名重新检索并匹配相同的稳定条目 ID
                for hint in title_hints {
                    let trimmed = hint.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(found) = self.search_entries(settings, trimmed).await {
                        if let Some(matched) = found.into_iter().find(|item| item.book_id == book_id)
                        {
                            target = Some(matched);
                            break;
                        }
                    }
                }
            }
            let entry = target.ok_or_else(|| {
                AppError::NotFound("未能在 OPDS 书库定位该书籍下载链接，请在搜书中重新检索".to_string())
            })?;
            let temp_path = self
                .download_entry_to_temp(settings, &origin_base, &entry)
                .await?;
            Ok(DownloadedArtifact {
                temp_path,
                persisted_source_path: None,
            })
        })
    }

    fn on_settings_changed(&self, _settings: &AppSettings) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.entries.clear();
            guard.canceled_jobs.clear();
        }
    }

    fn shutdown(&self) {}
}

pub(crate) fn parse_opds_feed(
    raw_xml: &str,
    base_url: &str,
    max_entries: Option<usize>,
) -> AppResult<ParsedOpdsFeed> {
    let cleaned = raw_xml.strip_prefix('\u{feff}').unwrap_or(raw_xml).trim();
    let doc = Document::parse(cleaned)
        .map_err(|err| AppError::ProviderUnavailable(format!("解析 OPDS XML 失败：{err}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "feed" {
        return Err(AppError::ProviderUnavailable(format!(
            "根节点不是 Atom feed（实际为 {}）",
            root.tag_name().name()
        )));
    }

    let base = Url::parse(base_url).ok();
    let mut feed_title = String::new();
    let mut search_template: Option<String> = None;
    let mut opensearch_desc_url: Option<String> = None;
    let mut search_feed_url: Option<String> = None;
    let mut entries = Vec::new();
    let mut seen_entry_nodes = 0usize;

    for child in root.children().filter(|n| n.is_element()) {
        match child.tag_name().name() {
            "title" if feed_title.is_empty() => {
                feed_title = normalize_text_field(child);
            }
            "link" => {
                let rel = child.attribute("rel").unwrap_or("");
                let href = child.attribute("href").unwrap_or("").trim();
                let media_type = child.attribute("type").unwrap_or("").to_ascii_lowercase();
                if href.is_empty() || !rel_contains_token(rel, "search") {
                    continue;
                }
                let resolved = resolve_href(base.as_ref(), href);
                if media_type.contains("opensearchdescription+xml") {
                    if opensearch_desc_url.is_none() {
                        opensearch_desc_url = Some(resolved);
                    }
                } else if contains_search_placeholder(href) || contains_search_placeholder(&resolved)
                {
                    if search_template.is_none() {
                        search_template = Some(resolved);
                    }
                } else if (media_type.is_empty() || media_type.contains("atom+xml"))
                    && search_feed_url.is_none()
                {
                    search_feed_url = Some(resolved);
                }
            }
            "entry" => {
                if let Some(limit) = max_entries {
                    if seen_entry_nodes >= limit {
                        break;
                    }
                }
                seen_entry_nodes += 1;
                if let Some(record) = parse_entry(child, base.as_ref()) {
                    entries.push(record);
                }
            }
            _ => {}
        }
    }

    Ok(ParsedOpdsFeed {
        title: feed_title,
        search_template,
        opensearch_desc_url,
        search_feed_url,
        entries,
    })
}

pub(crate) fn parse_opensearch_description(
    raw_xml: &str,
    base_url: &str,
) -> AppResult<Option<String>> {
    let cleaned = raw_xml.strip_prefix('\u{feff}').unwrap_or(raw_xml).trim();
    let doc = Document::parse(cleaned)
        .map_err(|err| AppError::ProviderUnavailable(format!("解析 OpenSearch 描述失败：{err}")))?;
    let base = Url::parse(base_url).ok();
    let mut atom_candidate: Option<String> = None;
    let mut fallback_candidate: Option<String> = None;

    for node in doc.descendants().filter(|n| n.is_element()) {
        if !node.tag_name().name().eq_ignore_ascii_case("url") {
            continue;
        }
        let Some(template) = node.attribute("template").map(str::trim).filter(|s| !s.is_empty())
        else {
            continue;
        };
        let resolved = resolve_href(base.as_ref(), template);
        let media_type = node.attribute("type").unwrap_or("").to_ascii_lowercase();
        if media_type.contains("application/atom+xml") {
            atom_candidate = Some(resolved);
            break;
        }
        if fallback_candidate.is_none() {
            fallback_candidate = Some(resolved);
        }
    }

    Ok(atom_candidate.or(fallback_candidate))
}

pub(crate) fn filter_entries_locally(
    entries: &[OpdsEntryRecord],
    keyword: &str,
) -> Vec<OpdsEntryRecord> {
    let needle = keyword.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|entry| {
            entry.title.to_lowercase().contains(&needle)
                || entry.author.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub(crate) fn expand_search_template(template: &str, keyword: &str) -> String {
    let encoded = utf8_percent_encode(keyword.trim(), NON_ALPHANUMERIC).to_string();
    let mut out = template
        .replace("{searchTerms}", &encoded)
        .replace("{searchTerms?}", &encoded)
        .replace("%7BsearchTerms%7D", &encoded)
        .replace("%7bsearchTerms%7d", &encoded)
        .replace("%7BsearchTerms%3F%7D", &encoded)
        .replace("%7bsearchTerms%3f%7d", &encoded);
    // 清理未填写的可选 OpenSearch 占位符（如 {startPage?}）
    out = strip_optional_placeholders(&out, '{', '}');
    out = strip_encoded_optional_placeholders(&out);
    out
}

fn parse_entry(entry: Node<'_, '_>, base: Option<&Url>) -> Option<OpdsEntryRecord> {
    let mut raw_id = String::new();
    let mut title = String::new();
    let mut authors = Vec::new();
    let mut summary = String::new();
    let mut content_fallback = String::new();
    let mut categories = Vec::new();
    let mut cover_url: Option<String> = None;
    let mut thumbnail_url: Option<String> = None;
    let mut epub_url: Option<String> = None;
    let mut txt_url: Option<String> = None;

    for child in entry.children().filter(|n| n.is_element()) {
        match child.tag_name().name() {
            "id" if raw_id.is_empty() => {
                raw_id = collect_text(child).trim().to_string();
            }
            "title" if title.is_empty() => {
                title = normalize_text_field(child);
            }
            "author" => {
                for sub in child.children().filter(|n| n.is_element()) {
                    if sub.tag_name().name() == "name" {
                        let name = collapse_whitespace(&collect_text(sub));
                        if !name.is_empty() && !authors.iter().any(|a| a == &name) {
                            authors.push(name);
                        }
                    }
                }
            }
            "summary" if summary.is_empty() => {
                summary = normalize_text_field(child);
            }
            "content" if content_fallback.is_empty() => {
                content_fallback = normalize_text_field(child);
            }
            "category" => {
                let label = child
                    .attribute("label")
                    .or_else(|| child.attribute("term"))
                    .map(collapse_whitespace)
                    .unwrap_or_default();
                if !label.is_empty() && !categories.iter().any(|c| c == &label) {
                    categories.push(label);
                }
            }
            "link" => {
                let href = child.attribute("href").unwrap_or("").trim();
                if href.is_empty() {
                    continue;
                }
                let rel = child.attribute("rel").unwrap_or("").to_ascii_lowercase();
                let media_type = child.attribute("type").unwrap_or("").to_ascii_lowercase();
                let resolved = resolve_href(base, href);

                if rel_contains_token(&rel, "http://opds-spec.org/image")
                    || rel_contains_token(&rel, "x-stanza-cover-image")
                {
                    if cover_url.is_none() {
                        cover_url = Some(resolved);
                    }
                    continue;
                }
                if rel_contains_token(&rel, "http://opds-spec.org/image/thumbnail")
                    || rel_contains_token(&rel, "x-stanza-cover-image-thumbnail")
                {
                    if thumbnail_url.is_none() {
                        thumbnail_url = Some(resolved);
                    }
                    continue;
                }

                if is_blocked_acquisition_rel(&rel) {
                    continue;
                }
                let is_acquisition = rel.contains("opds-spec.org/acquisition")
                    || rel.is_empty()
                    || rel_contains_token(&rel, "enclosure");
                if !is_acquisition {
                    continue;
                }

                if epub_url.is_none() && is_epub_link(&media_type, href) {
                    epub_url = Some(resolved);
                } else if txt_url.is_none() && is_txt_link(&media_type, href) {
                    txt_url = Some(resolved);
                }
            }
            _ => {}
        }
    }

    let (download_url, file_ext) = if let Some(url) = epub_url {
        (url, "epub".to_string())
    } else {
        (txt_url?, "txt".to_string())
    };

    if title.is_empty() {
        title = "未命名书籍".to_string();
    }
    let stable_seed = if raw_id.is_empty() {
        download_url.as_str()
    } else {
        raw_id.as_str()
    };
    let book_id = sha256_prefix_24(stable_seed);

    Some(OpdsEntryRecord {
        book_id,
        title,
        author: authors.join(" / "),
        summary: if summary.is_empty() {
            content_fallback
        } else {
            summary
        },
        categories,
        cover_url,
        thumbnail_url,
        download_url,
        file_ext,
    })
}

fn is_blocked_acquisition_rel(rel: &str) -> bool {
    rel.split_whitespace().any(|token| {
        matches!(
            token,
            "http://opds-spec.org/acquisition/buy"
                | "http://opds-spec.org/acquisition/borrow"
                | "http://opds-spec.org/acquisition/subscribe"
                | "http://opds-spec.org/acquisition/sample"
        )
    })
}

fn is_epub_link(media_type: &str, href: &str) -> bool {
    let base_mime = media_type.split(';').next().unwrap_or("").trim();
    if base_mime == "application/epub+zip" {
        return true;
    }
    let path_part = href.split(['?', '#']).next().unwrap_or("");
    (base_mime.is_empty() || base_mime == "application/octet-stream")
        && path_part.to_ascii_lowercase().ends_with(".epub")
}

fn is_txt_link(media_type: &str, href: &str) -> bool {
    let base_mime = media_type.split(';').next().unwrap_or("").trim();
    if base_mime == "text/plain" {
        return true;
    }
    let path_part = href.split(['?', '#']).next().unwrap_or("");
    (base_mime.is_empty() || base_mime == "application/octet-stream")
        && path_part.to_ascii_lowercase().ends_with(".txt")
}

fn rel_contains_token(rel: &str, expected: &str) -> bool {
    rel.split_whitespace()
        .any(|token| token.eq_ignore_ascii_case(expected))
}

fn contains_search_placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("{searchterms}")
        || lower.contains("{searchterms?}")
        || lower.contains("%7bsearchterms%7d")
        || lower.contains("%7bsearchterms%3f%7d")
}

fn resolve_href(base: Option<&Url>, href: &str) -> String {
    if let Some(b) = base {
        if let Ok(joined) = b.join(href) {
            return joined.to_string();
        }
    }
    href.to_string()
}

fn append_query_param(base_url: &str, key: &str, value: &str) -> Option<String> {
    let mut parsed = Url::parse(base_url).ok()?;
    parsed.query_pairs_mut().append_pair(key, value);
    Some(parsed.to_string())
}

fn strip_optional_placeholders(input: &str, open: char, close: char) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(open) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + open.len_utf8()..];
        if let Some(end) = after_open.find(close) {
            let token = &after_open[..end];
            if !token.ends_with('?') {
                out.push(open);
                out.push_str(token);
                out.push(close);
            }
            rest = &after_open[end + close.len_utf8()..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn strip_encoded_optional_placeholders(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let lower = input.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(rel_start) = lower[cursor..].find("%7b") {
        let start = cursor + rel_start;
        out.push_str(&input[cursor..start]);
        let body_start = start + 3;
        if let Some(rel_end) = lower[body_start..].find("%7d") {
            let end = body_start + rel_end;
            let token_lower = &lower[body_start..end];
            if !token_lower.ends_with("%3f") && !token_lower.ends_with('?') {
                out.push_str(&input[start..end + 3]);
            }
            cursor = end + 3;
        } else {
            out.push_str(&input[start..]);
            return out;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn collect_text(node: Node<'_, '_>) -> String {
    let mut buf = String::new();
    for desc in node.descendants().filter(|n| n.is_text()) {
        if let Some(text) = desc.text() {
            buf.push_str(text);
        }
    }
    buf
}

fn normalize_text_field(node: Node<'_, '_>) -> String {
    let raw = collect_text(node);
    let kind = node.attribute("type").unwrap_or("").to_ascii_lowercase();
    let stripped = if kind.contains("html") || (raw.contains('<') && raw.contains('>')) {
        decode_basic_entities(&strip_html_tags(&raw))
    } else {
        raw
    };
    collapse_whitespace(&stripped)
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn decode_basic_entities(input: &str) -> String {
    input
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut iter = input.chars();
    let prefix: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn sha256_prefix_24(seed: &str) -> String {
    let digest = Sha256::digest(seed.as_bytes());
    let mut hex = String::with_capacity(24);
    for byte in &digest[..12] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn sanitize_filename(title: &str, fallback: &str) -> String {
    let mut cleaned: String = title
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        return fallback.to_string();
    }
    truncate_chars_plain(&cleaned, 64)
}

fn truncate_chars_plain(input: &str, max_chars: usize) -> String {
    input.chars().take(max_chars).collect()
}

fn is_loopback_url(url: &Url) -> bool {
    match url.host_str() {
        Some(host) => {
            host.eq_ignore_ascii_case("localhost")
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]"
        }
        None => false,
    }
}

fn is_same_origin(a: &Url, b: &Url) -> bool {
    a.scheme().eq_ignore_ascii_case(b.scheme())
        && a.host_str()
            .zip(b.host_str())
            .is_some_and(|(ha, hb)| ha.eq_ignore_ascii_case(hb))
        && a.port_or_known_default() == b.port_or_known_default()
}

async fn read_bytes_limited(
    resp: Response,
    limit: usize,
    overflow_msg: &str,
) -> AppResult<Vec<u8>> {
    if let Some(len) = resp.content_length() {
        if len as usize > limit {
            return Err(AppError::InvalidArgument(overflow_msg.to_string()));
        }
    }
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res
            .map_err(|err| AppError::ProviderUnavailable(format!("读取远端响应失败：{err}")))?;
        if buf.len().saturating_add(chunk.len()) > limit {
            return Err(AppError::InvalidArgument(overflow_msg.to_string()));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

fn sniff_image_mime(bytes: &[u8], header_mime: Option<&str>) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    match header_mime {
        Some("image/jpeg" | "image/jpg") => Some("image/jpeg"),
        Some("image/png") => Some("image/png"),
        Some("image/gif") => Some("image/gif"),
        Some("image/webp") => Some("image/webp"),
        _ => None,
    }
}
