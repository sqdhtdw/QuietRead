use crate::db::{ai_repo, books_repo, chapters_repo, purify_repo, DbManager};
use crate::engine::converter::ZhConvertMode;
use crate::engine::epub::read_epub_chapter_plain_text;
use crate::engine::purifier::TextPurifier;
use crate::engine::txt::read_raw_chapter_utf8;
use crate::error::{AppError, AppResult};
use crate::models::{
    AiHistoryMessage, AiStreamChunkEvent, AiStreamDoneEvent, AiStreamErrorEvent, AppSettings,
    BookAiCharacter, BookAiMessage, BookAiRecap, SaveBookAiRecapPayload, DEFAULT_AI_SYSTEM_PROMPT,
};
use crate::system::startup_log;
use futures_util::StreamExt;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use reqwest::{Client, Response};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;
use url::Url;
use zip::ZipArchive;

pub const MAX_CONTEXT_CHARS: usize = 12_000;
pub const MAX_HISTORY_MESSAGES: usize = 12;
pub const MAX_RECAP_CONTEXT_CHARS: usize = 10_000;
const MAX_RECAP_PREV_SUMMARY_CHARS: usize = 2_400;
const MAX_RECAP_PREV_CHARS_JSON_CHARS: usize = 2_400;
const MAX_RECAP_CHAPTER_WINDOW: usize = 12;
const MAX_RECAP_CHARACTERS: usize = 40;
const MAX_HISTORY_ITEM_CHARS: usize = 4_000;
const MAX_QUOTE_CHARS: usize = 2_000;
const MAX_SSE_LINE_BYTES: usize = 2 * 1024 * 1024;
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const STREAM_CHUNK_TIMEOUT: Duration = Duration::from_secs(60);
const RECAP_REQUEST_TIMEOUT: Duration = Duration::from_secs(90);
const TEST_TIMEOUT: Duration = Duration::from_secs(15);
const CANCELED_SUFFIX: &str = "\n\n（已停止生成）";

pub struct CancelToken {
    canceled: AtomicBool,
    notify: Notify,
}

impl CancelToken {
    fn new() -> Self {
        Self {
            canceled: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }

    pub fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::SeqCst)
    }

    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub async fn cancelled(&self) {
        loop {
            let notified = self.notify.notified();
            if self.is_canceled() {
                return;
            }
            notified.await;
            if self.is_canceled() {
                return;
            }
        }
    }
    pub async fn race<F: std::future::Future>(&self, fut: F) -> Option<F::Output> {
        let mut cancel_fut = std::pin::pin!(self.cancelled());
        let mut work_fut = std::pin::pin!(fut);
        std::future::poll_fn(|cx| {
            if self.is_canceled() || cancel_fut.as_mut().poll(cx).is_ready() {
                return std::task::Poll::Ready(None);
            }
            match work_fut.as_mut().poll(cx) {
                std::task::Poll::Ready(val) => std::task::Poll::Ready(Some(val)),
                std::task::Poll::Pending => std::task::Poll::Pending,
            }
        })
        .await
    }
}

#[derive(Default)]
pub struct AiStreamManager {
    active: Mutex<HashMap<String, Arc<CancelToken>>>,
}

impl AiStreamManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, request_id: &str) -> Arc<CancelToken> {
        let token = Arc::new(CancelToken::new());
        if let Ok(mut guard) = self.active.lock() {
            if let Some(prev) = guard.insert(request_id.to_string(), Arc::clone(&token)) {
                prev.cancel();
            }
        }
        token
    }

    pub fn cancel(&self, request_id: &str) -> bool {
        let target = self
            .active
            .lock()
            .ok()
            .and_then(|guard| guard.get(request_id).cloned());
        if let Some(token) = target {
            token.cancel();
            true
        } else {
            false
        }
    }

    pub fn remove(&self, request_id: &str, token: &Arc<CancelToken>) {
        if let Ok(mut guard) = self.active.lock() {
            if guard
                .get(request_id)
                .is_some_and(|current| Arc::ptr_eq(current, token))
            {
                guard.remove(request_id);
            }
        }
    }

    pub fn cancel_all(&self) {
        let tokens: Vec<Arc<CancelToken>> = self
            .active
            .lock()
            .map(|mut guard| guard.drain().map(|(_, t)| t).collect())
            .unwrap_or_default();
        for token in tokens {
            token.cancel();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseEvent {
    Delta(String),
    Done,
    Error(String),
}

/// 按原始字节缓冲逐行切分再解码 UTF-8，避免多字节中文字符跨网络分片时出现替换乱码
#[derive(Default)]
pub struct SseLineParser {
    buffer: Vec<u8>,
}

impl SseLineParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_chunk(&mut self, bytes: &[u8]) -> AppResult<Vec<SseEvent>> {
        let mut events = Vec::new();
        for &b in bytes {
            if b == b'\n' {
                if self.buffer.last() == Some(&b'\r') {
                    self.buffer.pop();
                }
                let line = String::from_utf8_lossy(&self.buffer).into_owned();
                self.buffer.clear();
                if let Some(ev) = parse_sse_line(&line) {
                    events.push(ev);
                }
            } else {
                if self.buffer.len() >= MAX_SSE_LINE_BYTES {
                    return Err(AppError::ProviderUnavailable("AI 流式响应单行过长".to_string()));
                }
                self.buffer.push(b);
            }
        }
        Ok(events)
    }

    pub fn finish(&mut self) -> Vec<SseEvent> {
        if self.buffer.is_empty() {
            return Vec::new();
        }
        if self.buffer.last() == Some(&b'\r') {
            self.buffer.pop();
        }
        let line = String::from_utf8_lossy(&self.buffer).into_owned();
        self.buffer.clear();
        parse_sse_line(&line).into_iter().collect()
    }
}

fn parse_sse_line(raw_line: &str) -> Option<SseEvent> {
    let line = raw_line.strip_prefix('\u{feff}').unwrap_or(raw_line);
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return None;
    }
    let payload = trimmed.strip_prefix("data:")?.trim();
    if payload.is_empty() {
        return None;
    }
    if payload == "[DONE]" {
        return Some(SseEvent::Done);
    }
    let value: Value = serde_json::from_str(payload).ok()?;
    if let Some(err_msg) = extract_error_message(&value) {
        return Some(SseEvent::Error(err_msg));
    }
    let delta = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|choice| choice.get("delta"))
        .and_then(|delta| delta.get("content"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())?;
    Some(SseEvent::Delta(delta.to_string()))
}

fn extract_error_message(value: &Value) -> Option<String> {
    let err = value.get("error")?;
    if let Some(msg) = err.get("message").and_then(Value::as_str) {
        let trimmed = msg.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(msg) = err.as_str() {
        let trimmed = msg.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn extract_non_stream_content(value: &Value) -> Option<String> {
    value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|msg| msg.get("content"))
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

pub fn normalize_chat_completions_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidArgument("请先配置 AI 接口地址".to_string()));
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(AppError::InvalidArgument(
            "AI 接口地址需以 http:// 或 https:// 开头".to_string(),
        ));
    }
    let mut parsed = Url::parse(trimmed)
        .map_err(|_| AppError::InvalidArgument("AI 接口地址格式无效".to_string()))?;
    let trimmed_path = parsed.path().trim_end_matches('/');
    if trimmed_path.eq_ignore_ascii_case("/chat/completions")
        || trimmed_path.to_ascii_lowercase().ends_with("/chat/completions")
    {
        return Ok(trimmed.to_string());
    }
    if trimmed_path.is_empty() || trimmed_path.eq_ignore_ascii_case("/v1") {
        parsed.set_path("/v1/chat/completions");
    } else {
        parsed.set_path(&format!("{trimmed_path}/chat/completions"));
    }
    Ok(parsed.to_string())
}

pub fn is_loopback_url_str(raw: &str) -> bool {
    Url::parse(raw)
        .ok()
        .as_ref()
        .and_then(Url::host_str)
        .is_some_and(|host| {
            host.eq_ignore_ascii_case("localhost")
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]"
        })
}

pub fn validate_ai_settings(settings: &AppSettings) -> AppResult<(String, bool)> {
    let endpoint = normalize_chat_completions_url(&settings.ai_base_url)?;
    let model = settings.ai_model.trim();
    if model.is_empty() {
        return Err(AppError::InvalidArgument("请先配置 AI 模型名称".to_string()));
    }
    let loopback = is_loopback_url_str(&endpoint);
    if !loopback && settings.ai_api_key.trim().is_empty() {
        return Err(AppError::InvalidArgument(
            "远程 AI 接口需要填写 API Key".to_string(),
        ));
    }
    Ok((endpoint, loopback))
}

pub fn build_chat_messages(
    settings: &AppSettings,
    quote_text: &str,
    user_prompt: &str,
    context_text: &str,
    history: &[AiHistoryMessage],
) -> Vec<Value> {
    let system_prompt = {
        let trimmed = settings.ai_system_prompt.trim();
        if trimmed.is_empty() {
            DEFAULT_AI_SYSTEM_PROMPT
        } else {
            trimmed
        }
    };
    let mut messages = vec![json!({
        "role": "system",
        "content": system_prompt,
    })];

    let clean_context = context_text.trim();
    if !clean_context.is_empty() {
        let (excerpt, truncated) = truncate_chars_with_flag(clean_context, MAX_CONTEXT_CHARS);
        let ctx_body = if truncated {
            format!("以下是当前章节正文（超长已截断，仅提供前 {MAX_CONTEXT_CHARS} 字）：\n\n{excerpt}")
        } else {
            format!("以下是当前章节正文：\n\n{excerpt}")
        };
        messages.push(json!({
            "role": "system",
            "content": ctx_body,
        }));
    }

    let valid_history: Vec<&AiHistoryMessage> = history
        .iter()
        .filter(|m| matches!(m.role.as_str(), "user" | "assistant") && !m.content.trim().is_empty())
        .collect();
    let start_idx = valid_history.len().saturating_sub(MAX_HISTORY_MESSAGES);
    for item in &valid_history[start_idx..] {
        let (content, _) = truncate_chars_with_flag(item.content.trim(), MAX_HISTORY_ITEM_CHARS);
        messages.push(json!({
            "role": item.role,
            "content": content,
        }));
    }

    let clean_quote = quote_text.trim();
    let clean_prompt = user_prompt.trim();
    let user_body = if clean_quote.is_empty() {
        clean_prompt.to_string()
    } else {
        let (q, _) = truncate_chars_with_flag(clean_quote, MAX_QUOTE_CHARS);
        format!("引用片段：\n「{q}」\n\n问题：{clean_prompt}")
    };
    messages.push(json!({
        "role": "user",
        "content": user_body,
    }));
    messages
}

fn truncate_chars_with_flag(input: &str, limit: usize) -> (String, bool) {
    let mut iter = input.chars();
    let head: String = iter.by_ref().take(limit).collect();
    let truncated = iter.next().is_some();
    (head, truncated)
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
                .map_err(|e| format!("初始化本地 AI HTTP 客户端失败：{e}"))
        })
    } else {
        REMOTE.get_or_init(|| {
            Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .build()
                .or_else(|err| {
                    startup_log::log_warn(
                        "ai.remote_client",
                        &format!("按系统代理初始化 AI HTTP 客户端失败，回退直连：{err}"),
                    );
                    Client::builder()
                        .no_proxy()
                        .connect_timeout(CONNECT_TIMEOUT)
                        .build()
                })
                .map_err(|e| format!("初始化 AI HTTP 客户端失败：{e}"))
        })
    };
    cell.as_ref()
        .map_err(|msg| AppError::ProviderUnavailable(msg.clone()))
}

pub async fn test_connection(settings: &AppSettings) -> AppResult<String> {
    let (endpoint, loopback) = validate_ai_settings(settings)?;
    let model = settings.ai_model.trim();
    let client = http_client(loopback)?;
    let mut req = client
        .post(&endpoint)
        .timeout(TEST_TIMEOUT)
        .header(CONTENT_TYPE, "application/json")
        .header(USER_AGENT, "QuietRead/1.1")
        .json(&json!({
            "model": model,
            "messages": [{ "role": "user", "content": "hi" }],
            "max_tokens": 16,
            "stream": false,
        }));
    let api_key = settings.ai_api_key.trim();
    if !api_key.is_empty() {
        req = req.header(AUTHORIZATION, format!("Bearer {api_key}"));
    }

    let resp = req
        .send()
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("连接 AI 接口失败：{err}")))?;
    let status = resp.status();
    let body = read_limited_text(resp, MAX_ERROR_BODY_BYTES).await;
    if !status.is_success() {
        return Err(format_http_error(status.as_u16(), &body));
    }
    if let Ok(value) = serde_json::from_str::<Value>(&body) {
        if let Some(err_msg) = extract_error_message(&value) {
            return Err(AppError::ProviderUnavailable(format!("接口返回错误：{err_msg}")));
        }
    }
    Ok(format!("连接成功，模型 {model} 可用"))
}

/// 按字数预算截断拼接多章切片，优先保障临近当前章的内容完整并严格控制总字符数不超限
pub fn assemble_recap_chapter_slices(
    chapters: &[(i64, String, String)],
    max_chars: usize,
) -> String {
    if chapters.is_empty() || max_chars == 0 {
        return String::new();
    }
    let mut non_empty: Vec<(i64, String, String)> = chapters
        .iter()
        .filter_map(|(idx, title, body)| {
            let trimmed = body.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some((*idx, title.trim().to_string(), trimmed.to_string()))
            }
        })
        .collect();
    if non_empty.is_empty() {
        return String::new();
    }

    let mut sections: Vec<String> = Vec::with_capacity(non_empty.len());
    let mut remaining_budget = max_chars;
    let total_count = non_empty.len();

    // 从最接近当前章的章节倒序分配预算，再按正序输出，避免早期章节挤占当前章上下文
    non_empty.reverse();
    for (pos, (idx, title, body)) in non_empty.into_iter().enumerate() {
        if remaining_budget == 0 {
            break;
        }
        let chapters_left = total_count - pos;
        let heading = if title.is_empty() {
            format!("【第 {} 章】\n", idx + 1)
        } else {
            format!("【第 {} 章 · {title}】\n", idx + 1)
        };
        let heading_chars = heading.chars().count();
        if remaining_budget <= heading_chars + 16 {
            break;
        }

        let fair_share = (remaining_budget / chapters_left).max(400);
        let body_budget = fair_share.min(remaining_budget).saturating_sub(heading_chars + 2);
        let (excerpt, truncated) = truncate_chars_with_flag(&body, body_budget);
        let section = if truncated {
            format!("{heading}{excerpt}…")
        } else {
            format!("{heading}{excerpt}")
        };
        let used = section.chars().count() + 2;
        remaining_budget = remaining_budget.saturating_sub(used);
        sections.push(section);
    }

    sections.reverse();
    sections.join("\n\n")
}

/// 剥离模型输出中可能包裹的 Markdown 代码围栏，并容错解析结构化 JSON；失败时优雅降级为纯文本摘要
pub fn parse_recap_response(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), "[]".to_string());
    }
    let unfenced = strip_markdown_code_fence(trimmed);
    let candidate = try_parse_recap_json(&unfenced).or_else(|| {
        let start = unfenced.find('{')?;
        let end = unfenced.rfind('}')?;
        if end > start {
            try_parse_recap_json(&unfenced[start..=end])
        } else {
            None
        }
    });

    if let Some((summary, characters)) = candidate {
        let chars_json =
            serde_json::to_string(&characters).unwrap_or_else(|_| "[]".to_string());
        let final_summary = if summary.is_empty() {
            "已完成截至当前章节的角色梳理。".to_string()
        } else {
            summary
        };
        return (final_summary, chars_json);
    }

    (unfenced, "[]".to_string())
}

fn strip_markdown_code_fence(input: &str) -> String {
    let trimmed = input.trim();
    if let Some(first_fence) = trimmed.find("```") {
        let after_open = &trimmed[first_fence + 3..];
        let content_start = match after_open.find('\n') {
            Some(pos) => &after_open[pos + 1..],
            None => after_open,
        };
        if let Some(close_pos) = content_start.rfind("```") {
            let inner = content_start[..close_pos].trim();
            if !inner.is_empty() {
                return inner.to_string();
            }
        }
    }
    trimmed.to_string()
}

fn try_parse_recap_json(text: &str) -> Option<(String, Vec<BookAiCharacter>)> {
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let obj = value.as_object()?;

    let summary = pick_first_string(
        obj,
        &["summary", "summaryText", "summary_text", "recap", "plotSummary"],
    )
    .unwrap_or_default();

    let mut characters = Vec::new();
    let raw_chars = obj
        .get("characters")
        .or_else(|| obj.get("roles"))
        .or_else(|| obj.get("characterList"))
        .and_then(Value::as_array);
    if let Some(arr) = raw_chars {
        for item in arr.iter().take(MAX_RECAP_CHARACTERS) {
            let Some(c_obj) = item.as_object() else {
                continue;
            };
            let Some(name) = pick_first_string(c_obj, &["name", "character", "title"]) else {
                continue;
            };
            let role =
                pick_first_string(c_obj, &["role", "identity", "stance", "identityOrStance"])
                    .unwrap_or_default();
            let relations =
                pick_first_string(c_obj, &["relations", "relation", "relationships", "keyRelations"])
                    .unwrap_or_default();
            let status =
                pick_first_string(c_obj, &["status", "currentStatus", "state"]).unwrap_or_default();
            characters.push(BookAiCharacter {
                name,
                role,
                relations,
                status,
            });
        }
    }

    if summary.is_empty() && characters.is_empty() {
        return None;
    }
    Some((summary, characters))
}

fn pick_first_string(
    obj: &serde_json::Map<String, Value>,
    keys: &[&str],
) -> Option<String> {
    for key in keys {
        if let Some(s) = obj.get(*key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn load_recent_chapter_slices_for_recap(
    db: &DbManager,
    data_dir: &Path,
    settings: &AppSettings,
    book_id: &str,
    current_chapter_index: i64,
    prev_recap: Option<&BookAiRecap>,
) -> AppResult<(String, i64, String, Option<BookAiRecap>)> {
    let book = books_repo::get_book_record(db, book_id)?;
    let chapters = chapters_repo::list_chapter_records(db, book_id)?;
    if chapters.is_empty() {
        return Err(AppError::NotFound("当前书籍暂无可分析章节".to_string()));
    }

    let max_idx = (chapters.len() as i64) - 1;
    let target_idx = current_chapter_index.clamp(0, max_idx);
    let zh_mode = ZhConvertMode::resolve(
        None,
        book.zh_convert_override.as_deref(),
        &settings.zh_convert,
    )?;

    // 防剧透：仅复用不晚于当前阅读进度的旧提要
    let valid_prev = prev_recap
        .filter(|recap| recap.up_to_chapter_index <= target_idx)
        .cloned();

    let window_start = target_idx.saturating_sub((MAX_RECAP_CHAPTER_WINDOW as i64) - 1);
    let start_idx = match &valid_prev {
        Some(prev) if prev.up_to_chapter_index < target_idx => {
            (prev.up_to_chapter_index + 1).max(window_start)
        }
        _ => window_start,
    };

    let selected: Vec<_> = chapters
        .iter()
        .filter(|ch| ch.chapter_index >= start_idx && ch.chapter_index <= target_idx)
        .collect();

    let cache_abs = data_dir.join(&book.cache_path);
    let mut raw_slices: Vec<(i64, String, String)> = Vec::with_capacity(selected.len());

    if book.format == "txt" {
        for ch in selected {
            if let Ok(raw) = read_raw_chapter_utf8(&cache_abs, ch.byte_start, ch.byte_end) {
                let text = zh_mode.convert(&raw).into_owned();
                let title = zh_mode.convert(&ch.title).into_owned();
                raw_slices.push((ch.chapter_index, title, text));
            }
        }
    } else {
        let rules = purify_repo::list_active_rules(db, Some(&book.id))?;
        let purifier = TextPurifier::compile(&rules)?;
        let file = File::open(&cache_abs)?;
        let mut archive = ZipArchive::new(file)?;
        let mut visited_hrefs = HashSet::new();
        for ch in selected {
            let Some(href) = ch.href.as_deref() else {
                continue;
            };
            if !visited_hrefs.insert(href.to_string()) {
                continue;
            }
            if let Ok(text) = read_epub_chapter_plain_text(&mut archive, href, &purifier, zh_mode) {
                let title = zh_mode.convert(&ch.title).into_owned();
                raw_slices.push((ch.chapter_index, title, text));
            }
        }
    }

    let chapter_context = assemble_recap_chapter_slices(&raw_slices, MAX_RECAP_CONTEXT_CHARS);
    if chapter_context.trim().is_empty() && valid_prev.is_none() {
        return Err(AppError::NotFound("未能读取到有效章节正文内容".to_string()));
    }

    Ok((book.title, target_idx, chapter_context, valid_prev))
}

fn build_recap_messages(
    book_title: &str,
    target_chapter_index: i64,
    prev_recap: Option<&BookAiRecap>,
    chapter_context: &str,
) -> Vec<Value> {
    let system_prompt = "你是 QuietRead 的克制阅读整理助手。请仅依据提供的既有前情提要与截至当前阅读进度的章节正文，更新阶段前情提要并梳理核心出场人物。严禁捏造未出现的情节，严禁剧透后续章节。\n\
必须严格只输出一个合法 JSON 对象，不要附加任何额外解释文字，格式如下：\n\
{\n\
  \"summary\": \"分条或分段概括截至当前章的核心剧情推进（200～500字，克制简洁）\",\n\
  \"characters\": [\n\
    {\n\
      \"name\": \"人物姓名\",\n\
      \"role\": \"身份或立场（一句话）\",\n\
      \"relations\": \"与主角或其他关键人物的关联\",\n\
      \"status\": \"截至当前章节的状态或去向\"\n\
    }\n\
  ]\n\
}";

    let mut user_sections = vec![format!(
        "书名：《{book_title}》\n目标进度：截至第 {} 章（chapterIndex = {target_chapter_index}）",
        target_chapter_index + 1
    )];

    if let Some(prev) = prev_recap {
        let (prev_sum, _) =
            truncate_chars_with_flag(prev.summary_text.trim(), MAX_RECAP_PREV_SUMMARY_CHARS);
        let (prev_chars, _) =
            truncate_chars_with_flag(prev.characters_json.trim(), MAX_RECAP_PREV_CHARS_JSON_CHARS);
        user_sections.push(format!(
            "已有旧提要（覆盖至第 {} 章）：\n{prev_sum}\n\n已有旧角色列表 JSON：\n{prev_chars}",
            prev.up_to_chapter_index + 1
        ));
    }

    if !chapter_context.trim().is_empty() {
        user_sections.push(format!(
            "新增/近期章节正文切片（已按上下文预算截断）：\n\n{chapter_context}"
        ));
    }

    user_sections.push(
        "请融合上述信息，输出截至当前章节的最新阶段前情提要与核心人物卡片 JSON。".to_string(),
    );

    vec![
        json!({ "role": "system", "content": system_prompt }),
        json!({ "role": "user", "content": user_sections.join("\n\n---\n\n") }),
    ]
}

pub struct RecapGenerateParams {
    pub request_id: String,
    pub book_id: String,
    pub current_chapter_index: i64,
}

/// 生成或增量更新书籍的阶段前情提要与核心人物卡片（与普通对话历史解耦，支持取消令牌）
pub async fn generate_book_ai_recap(
    db: Arc<DbManager>,
    data_dir: &Path,
    manager: Arc<AiStreamManager>,
    settings: AppSettings,
    params: RecapGenerateParams,
    token: Arc<CancelToken>,
) -> AppResult<BookAiRecap> {
    let result = generate_book_ai_recap_inner(
        &db,
        data_dir,
        &settings,
        &params.book_id,
        params.current_chapter_index,
        &token,
    )
    .await;
    manager.remove(&params.request_id, &token);
    result
}

async fn generate_book_ai_recap_inner(
    db: &Arc<DbManager>,
    data_dir: &Path,
    settings: &AppSettings,
    book_id: &str,
    current_chapter_index: i64,
    token: &Arc<CancelToken>,
) -> AppResult<BookAiRecap> {
    let (endpoint, loopback) = validate_ai_settings(settings)?;
    let client = http_client(loopback)?;

    let db_prepare = Arc::clone(db);
    let data_dir_owned = data_dir.to_path_buf();
    let settings_clone = settings.clone();
    let bid_prepare = book_id.to_string();

    let (book_title, target_idx, chapter_context, valid_prev) =
        tokio::task::spawn_blocking(move || {
            let existing = ai_repo::get_book_ai_recap(&db_prepare, &bid_prepare)?;
            load_recent_chapter_slices_for_recap(
                &db_prepare,
                &data_dir_owned,
                &settings_clone,
                &bid_prepare,
                current_chapter_index,
                existing.as_ref(),
            )
        })
        .await
        .map_err(|e| AppError::Internal(format!("准备提要上下文失败：{e}")))??;

    if token.is_canceled() {
        return Err(AppError::Internal("已取消生成阶段提要".to_string()));
    }

    let messages = build_recap_messages(&book_title, target_idx, valid_prev.as_ref(), &chapter_context);
    let mut req = client
        .post(&endpoint)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "application/json, text/event-stream")
        .header(USER_AGENT, "QuietRead/1.4")
        .json(&json!({
            "model": settings.ai_model.trim(),
            "messages": messages,
            "stream": false,
        }));
    let api_key = settings.ai_api_key.trim();
    if !api_key.is_empty() {
        req = req.header(AUTHORIZATION, format!("Bearer {api_key}"));
    }

    let Some(send_res) = token
        .race(tokio::time::timeout(RECAP_REQUEST_TIMEOUT, req.send()))
        .await
    else {
        return Err(AppError::Internal("已取消生成阶段提要".to_string()));
    };

    let resp = match send_res {
        Ok(Ok(r)) => r,
        Ok(Err(err)) => {
            return Err(AppError::ProviderUnavailable(format!(
                "请求 AI 接口失败：{err}"
            )));
        }
        Err(_) => {
            return Err(AppError::ProviderUnavailable(
                "生成阶段提要超时，请稍后重试".to_string(),
            ));
        }
    };

    let status = resp.status();
    if !status.is_success() {
        let body = read_limited_text(resp, MAX_ERROR_BODY_BYTES).await;
        return Err(format_http_error(status.as_u16(), &body));
    }

    let is_sse = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));

    let raw_content = if is_sse {
        let mut parser = SseLineParser::new();
        let mut acc = String::new();
        let mut stream = resp.bytes_stream();
        while let Some(next_item) = token
            .race(tokio::time::timeout(STREAM_CHUNK_TIMEOUT, stream.next()))
            .await
        {
            match next_item {
                Ok(Some(Ok(bytes))) => {
                    for ev in parser.push_chunk(&bytes)? {
                        match ev {
                            SseEvent::Delta(d) => acc.push_str(&d),
                            SseEvent::Done => break,
                            SseEvent::Error(e) => {
                                return Err(AppError::ProviderUnavailable(format!(
                                    "AI 接口返回错误：{e}"
                                )));
                            }
                        }
                    }
                }
                Ok(Some(Err(err))) => {
                    return Err(AppError::ProviderUnavailable(format!(
                        "读取 AI 响应中断：{err}"
                    )));
                }
                Ok(None) => break,
                Err(_) => {
                    return Err(AppError::ProviderUnavailable(
                        "读取 AI 提要响应超时".to_string(),
                    ));
                }
            }
        }
        if token.is_canceled() {
            return Err(AppError::Internal("已取消生成阶段提要".to_string()));
        }
        for ev in parser.finish() {
            if let SseEvent::Delta(d) = ev {
                acc.push_str(&d);
            }
        }
        acc
    } else {
        let Some(body) = token.race(read_limited_text(resp, MAX_SSE_LINE_BYTES)).await else {
            return Err(AppError::Internal("已取消生成阶段提要".to_string()));
        };
        let value: Value = serde_json::from_str(&body)
            .map_err(|_| AppError::ProviderUnavailable("AI 响应格式无法解析".to_string()))?;
        if let Some(err_msg) = extract_error_message(&value) {
            return Err(AppError::ProviderUnavailable(format!(
                "AI 接口返回错误：{err_msg}"
            )));
        }
        extract_non_stream_content(&value)
            .ok_or_else(|| AppError::ProviderUnavailable("AI 未返回有效提要内容".to_string()))?
    };

    let (summary_text, characters_json) = parse_recap_response(&raw_content);
    if summary_text.trim().is_empty() && characters_json == "[]" {
        return Err(AppError::ProviderUnavailable(
            "AI 返回内容为空，未能生成阶段提要".to_string(),
        ));
    }

    let db_save = Arc::clone(db);
    let payload = SaveBookAiRecapPayload {
        book_id: book_id.to_string(),
        up_to_chapter_index: target_idx,
        summary_text,
        characters_json,
    };
    tokio::task::spawn_blocking(move || ai_repo::save_book_ai_recap(&db_save, &payload))
        .await
        .map_err(|e| AppError::Internal(format!("保存阶段提要失败：{e}")))?
}

pub struct StreamChatParams {
    pub request_id: String,
    pub book_id: String,
    pub chapter_index: i64,
    pub quote_text: String,
    pub user_prompt: String,
    pub context_text: String,
    pub history_messages: Vec<AiHistoryMessage>,
}

pub struct StreamOutcome {
    pub canceled: bool,
    pub chunks: Vec<String>,
    pub saved_message: Option<BookAiMessage>,
    pub error: Option<String>,
}

pub async fn run_chat_stream(
    app: Option<AppHandle>,
    db: Arc<DbManager>,
    manager: Arc<AiStreamManager>,
    settings: AppSettings,
    params: StreamChatParams,
    token: Arc<CancelToken>,
) -> StreamOutcome {
    let outcome = execute_stream_inner(app.as_ref(), &db, &settings, &params, &token).await;
    manager.remove(&params.request_id, &token);
    outcome
}

async fn execute_stream_inner(
    app: Option<&AppHandle>,
    db: &Arc<DbManager>,
    settings: &AppSettings,
    params: &StreamChatParams,
    token: &Arc<CancelToken>,
) -> StreamOutcome {
    let (endpoint, loopback) = match validate_ai_settings(settings) {
        Ok(v) => v,
        Err(err) => {
            let msg = err.to_string();
            emit_error(app, &params.request_id, &params.book_id, &msg, None);
            return StreamOutcome {
                canceled: false,
                chunks: Vec::new(),
                saved_message: None,
                error: Some(msg),
            };
        }
    };
    let client = match http_client(loopback) {
        Ok(c) => c,
        Err(err) => {
            let msg = err.to_string();
            emit_error(app, &params.request_id, &params.book_id, &msg, None);
            return StreamOutcome {
                canceled: false,
                chunks: Vec::new(),
                saved_message: None,
                error: Some(msg),
            };
        }
    };

    let messages = build_chat_messages(
        settings,
        &params.quote_text,
        &params.user_prompt,
        &params.context_text,
        &params.history_messages,
    );
    let mut req = client
        .post(&endpoint)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "text/event-stream, application/json")
        .header(USER_AGENT, "QuietRead/1.1")
        .json(&json!({
            "model": settings.ai_model.trim(),
            "messages": messages,
            "stream": true,
        }));
    let api_key = settings.ai_api_key.trim();
    if !api_key.is_empty() {
        req = req.header(AUTHORIZATION, format!("Bearer {api_key}"));
    }

    let Some(send_res) = token
        .race(tokio::time::timeout(STREAM_CHUNK_TIMEOUT, req.send()))
        .await
    else {
        emit_done(app, &params.request_id, &params.book_id, true, None);
        return StreamOutcome {
            canceled: true,
            chunks: Vec::new(),
            saved_message: None,
            error: None,
        };
    };

    let resp = match send_res {
        Ok(Ok(r)) => r,
        Ok(Err(err)) => {
            let msg = format!("请求 AI 接口失败：{err}");
            emit_error(app, &params.request_id, &params.book_id, &msg, None);
            return StreamOutcome {
                canceled: false,
                chunks: Vec::new(),
                saved_message: None,
                error: Some(msg),
            };
        }
        Err(_) => {
            let msg = "等待 AI 响应超时".to_string();
            emit_error(app, &params.request_id, &params.book_id, &msg, None);
            return StreamOutcome {
                canceled: false,
                chunks: Vec::new(),
                saved_message: None,
                error: Some(msg),
            };
        }
    };

    let status = resp.status();
    if !status.is_success() {
        let body = read_limited_text(resp, MAX_ERROR_BODY_BYTES).await;
        let msg = format_http_error(status.as_u16(), &body).to_string();
        emit_error(app, &params.request_id, &params.book_id, &msg, None);
        return StreamOutcome {
            canceled: false,
            chunks: Vec::new(),
            saved_message: None,
            error: Some(msg),
        };
    }

    // 兼容少数忽略 stream: true 直接返回 application/json 的接口
    let is_plain_json = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("application/json"));
    if is_plain_json {
        let Some(body) = token.race(read_limited_text(resp, MAX_SSE_LINE_BYTES)).await else {
            emit_done(app, &params.request_id, &params.book_id, true, None);
            return StreamOutcome {
                canceled: true,
                chunks: Vec::new(),
                saved_message: None,
                error: None,
            };
        };
        if let Ok(value) = serde_json::from_str::<Value>(&body) {
            if let Some(err_msg) = extract_error_message(&value) {
                let msg = format!("AI 接口返回错误：{err_msg}");
                emit_error(app, &params.request_id, &params.book_id, &msg, None);
                return StreamOutcome {
                    canceled: false,
                    chunks: Vec::new(),
                    saved_message: None,
                    error: Some(msg),
                };
            }
            if let Some(text) = extract_non_stream_content(&value) {
                emit_chunk(app, &params.request_id, &params.book_id, &text);
                let saved =
                    persist_assistant_message(db, &params.book_id, params.chapter_index, &text)
                        .await;
                emit_done(app, &params.request_id, &params.book_id, false, saved.clone());
                return StreamOutcome {
                    canceled: false,
                    chunks: vec![text],
                    saved_message: saved,
                    error: None,
                };
            }
        }
        let msg = "AI 未返回有效回复内容".to_string();
        emit_error(app, &params.request_id, &params.book_id, &msg, None);
        return StreamOutcome {
            canceled: false,
            chunks: Vec::new(),
            saved_message: None,
            error: Some(msg),
        };
    }

    let mut parser = SseLineParser::new();
    let mut accumulated = String::new();
    let mut chunks = Vec::new();
    let mut canceled = false;
    let mut stream_err: Option<String> = None;
    let mut done_received = false;
    let mut byte_stream = resp.bytes_stream();

    while !done_received {
        let Some(next_item) = token
            .race(tokio::time::timeout(STREAM_CHUNK_TIMEOUT, byte_stream.next()))
            .await
        else {
            canceled = true;
            break;
        };

        match next_item {
            Ok(Some(Ok(bytes))) => {
                match parser.push_chunk(&bytes) {
                    Ok(events) => {
                        for ev in events {
                            match ev {
                                SseEvent::Delta(delta) => {
                                    accumulated.push_str(&delta);
                                    emit_chunk(app, &params.request_id, &params.book_id, &delta);
                                    chunks.push(delta);
                                }
                                SseEvent::Done => {
                                    done_received = true;
                                    break;
                                }
                                SseEvent::Error(err_msg) => {
                                    stream_err = Some(format!("AI 接口返回错误：{err_msg}"));
                                    done_received = true;
                                    break;
                                }
                            }
                        }
                    }
                    Err(err) => {
                        stream_err = Some(err.to_string());
                        break;
                    }
                }
            }
            Ok(Some(Err(err))) => {
                stream_err = Some(format!("读取 AI 流式响应中断：{err}"));
                break;
            }
            Ok(None) => break,
            Err(_) => {
                stream_err = Some("AI 流式响应长时间无返回，已超时中止".to_string());
                break;
            }
        }
    }

    if !canceled && stream_err.is_none() && !done_received {
        for ev in parser.finish() {
            match ev {
                SseEvent::Delta(delta) => {
                    accumulated.push_str(&delta);
                    emit_chunk(app, &params.request_id, &params.book_id, &delta);
                    chunks.push(delta);
                }
                SseEvent::Error(err_msg) => {
                    stream_err = Some(format!("AI 接口返回错误：{err_msg}"));
                    break;
                }
                SseEvent::Done => break,
            }
        }
    }

    let trimmed = accumulated.trim();
    if canceled {
        let saved = if !trimmed.is_empty() {
            let with_mark = format!("{trimmed}{CANCELED_SUFFIX}");
            persist_assistant_message(db, &params.book_id, params.chapter_index, &with_mark).await
        } else {
            None
        };
        emit_done(app, &params.request_id, &params.book_id, true, saved.clone());
        return StreamOutcome {
            canceled: true,
            chunks,
            saved_message: saved,
            error: None,
        };
    }

    if let Some(err_msg) = stream_err {
        let partial = if !trimmed.is_empty() {
            let with_mark = format!("{trimmed}{CANCELED_SUFFIX}");
            persist_assistant_message(db, &params.book_id, params.chapter_index, &with_mark).await
        } else {
            None
        };
        emit_error(app, &params.request_id, &params.book_id, &err_msg, partial.clone());
        return StreamOutcome {
            canceled: false,
            chunks,
            saved_message: partial,
            error: Some(err_msg),
        };
    }

    if trimmed.is_empty() {
        let msg = "AI 未返回有效回复内容".to_string();
        emit_error(app, &params.request_id, &params.book_id, &msg, None);
        return StreamOutcome {
            canceled: false,
            chunks,
            saved_message: None,
            error: Some(msg),
        };
    }

    let saved = persist_assistant_message(db, &params.book_id, params.chapter_index, trimmed).await;
    emit_done(app, &params.request_id, &params.book_id, false, saved.clone());
    StreamOutcome {
        canceled: false,
        chunks,
        saved_message: saved,
        error: None,
    }
}

async fn persist_assistant_message(
    db: &Arc<DbManager>,
    book_id: &str,
    chapter_index: i64,
    content: &str,
) -> Option<BookAiMessage> {
    let db_clone = Arc::clone(db);
    let bid = book_id.to_string();
    let text = content.to_string();
    tokio::task::spawn_blocking(move || {
        ai_repo::insert_book_ai_message(&db_clone, &bid, chapter_index, "assistant", &text, "")
    })
    .await
    .ok()
    .and_then(Result::ok)
}

async fn read_limited_text(resp: Response, limit: usize) -> String {
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(Ok(chunk)) = stream.next().await {
        let remain = limit.saturating_sub(buf.len());
        if remain == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..chunk.len().min(remain)]);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn format_http_error(status: u16, body: &str) -> AppError {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = extract_error_message(&value) {
            return if status == 401 || status == 403 {
                AppError::ProviderAuthFailed(format!("AI 接口认证失败（{status}）：{msg}"))
            } else {
                AppError::ProviderUnavailable(format!("AI 接口错误（{status}）：{msg}"))
            };
        }
    }
    if status == 401 || status == 403 {
        AppError::ProviderAuthFailed(format!("AI 接口认证失败（状态码 {status}），请检查 API Key"))
    } else if status == 429 {
        AppError::ProviderRateLimited("AI 接口请求过于频繁或额度不足（429），请稍后再试".to_string())
    } else {
        AppError::ProviderUnavailable(format!("AI 接口返回异常状态码：{status}"))
    }
}

fn emit_chunk(app: Option<&AppHandle>, request_id: &str, book_id: &str, delta: &str) {
    if let Some(handle) = app {
        let _ = handle.emit_to(
            "main",
            "ai://stream-chunk",
            AiStreamChunkEvent {
                request_id: request_id.to_string(),
                book_id: book_id.to_string(),
                delta: delta.to_string(),
            },
        );
    }
}

fn emit_done(
    app: Option<&AppHandle>,
    request_id: &str,
    book_id: &str,
    canceled: bool,
    message: Option<BookAiMessage>,
) {
    if let Some(handle) = app {
        let _ = handle.emit_to(
            "main",
            "ai://stream-done",
            AiStreamDoneEvent {
                request_id: request_id.to_string(),
                book_id: book_id.to_string(),
                canceled,
                message,
            },
        );
    }
}

fn emit_error(
    app: Option<&AppHandle>,
    request_id: &str,
    book_id: &str,
    message: &str,
    partial_message: Option<BookAiMessage>,
) {
    if let Some(handle) = app {
        let _ = handle.emit_to(
            "main",
            "ai://stream-error",
            AiStreamErrorEvent {
                request_id: request_id.to_string(),
                book_id: book_id.to_string(),
                message: message.to_string(),
                partial_message,
            },
        );
    }
}
