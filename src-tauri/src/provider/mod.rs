pub mod opds;
pub mod tomato;

use crate::db::{settings_repo, DbManager};
use crate::engine::{self, ImportOrUpdateOptions};
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, AppSettings, LibraryUpdatedEvent};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub const DEFAULT_PROVIDER_ID: &str = "tomato";
const MAX_FINISHED_JOBS: usize = 50;
const RATE_LIMIT_MAX_RETRIES: u32 = 20;
const POLL_MAX_TRANSIENT_ERRORS: u32 = 5;
#[cfg(not(test))]
const RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(3);
#[cfg(test)]
const RATE_LIMIT_BACKOFF: Duration = Duration::from_millis(60);
#[cfg(not(test))]
const JOB_POLL_INTERVAL: Duration = Duration::from_secs(1);
#[cfg(test)]
const JOB_POLL_INTERVAL: Duration = Duration::from_millis(40);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider_id: String,
    pub mode: String,
    pub configured: bool,
    pub connected: bool,
    pub version: Option<String>,
    pub locked: bool,
    pub prewarm_in_progress: bool,
    pub prewarm_error: Option<String>,
    pub message: String,
    pub endpoint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchBookItem {
    pub provider_id: String,
    pub book_id: String,
    pub external_source_key: String,
    pub title: String,
    pub author: String,
    pub status_text: Option<String>,
    pub word_count_text: Option<String>,
    pub category: Option<String>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookDetailPreview {
    pub provider_id: String,
    pub book_id: String,
    pub external_source_key: String,
    pub title: String,
    pub original_title: Option<String>,
    pub author: String,
    pub description: String,
    pub tags: Vec<String>,
    pub cover_data_url: Option<String>,
    pub finished: Option<bool>,
    pub chapter_count: usize,
    pub word_count: Option<usize>,
    pub score: Option<f32>,
    pub read_count_text: Option<String>,
    pub category: Option<String>,
    pub first_chapter_title: Option<String>,
    pub last_chapter_title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadJobState {
    Queued,
    Running,
    Importing,
    Done,
    Failed,
    Canceled,
}

impl DownloadJobState {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Importing)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJob {
    pub job_id: String,
    pub remote_job_id: Option<String>,
    pub provider_id: String,
    pub book_id: String,
    pub external_source_key: String,
    pub title: String,
    pub author: String,
    pub state: DownloadJobState,
    pub saved_chapters: usize,
    pub chapter_total: usize,
    pub percent: u8,
    pub message: Option<String>,
    pub imported_book_id: Option<String>,
    pub import_status: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct CreatedRemoteJob {
    pub remote_job_id: String,
    pub format_warning: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteJobState {
    Queued,
    Running,
    Done,
    Failed,
    Canceled,
    Missing,
}

#[derive(Debug, Clone)]
pub struct RemoteJobSnapshot {
    pub state: RemoteJobState,
    pub title: Option<String>,
    pub author: Option<String>,
    pub saved_chapters: usize,
    pub chapter_total: usize,
    pub percent: u8,
    pub message: Option<String>,
    pub created_ms: u64,
    pub book_name_options: Vec<String>,
    pub format_options: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DownloadedArtifact {
    pub temp_path: PathBuf,
    pub persisted_source_path: Option<String>,
}

/// 可插拔书籍来源抽象（首批桥接 Tomato-Novel-Downloader，预留 OPDS / Legado / 直链扩展位）
pub trait BookProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn validate_configured(&self, settings: &AppSettings) -> AppResult<()>;
    fn check_status<'a>(&'a self, settings: &'a AppSettings) -> BoxFuture<'a, AppResult<ProviderStatus>>;
    fn search_books<'a>(
        &'a self,
        settings: &'a AppSettings,
        keyword: &'a str,
    ) -> BoxFuture<'a, AppResult<Vec<SearchBookItem>>>;
    fn get_book_preview<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
    ) -> BoxFuture<'a, AppResult<BookDetailPreview>>;
    fn create_remote_job<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
    ) -> BoxFuture<'a, AppResult<CreatedRemoteJob>>;
    fn poll_remote_job<'a>(
        &'a self,
        settings: &'a AppSettings,
        remote_job_id: &'a str,
    ) -> BoxFuture<'a, AppResult<RemoteJobSnapshot>>;
    fn resolve_pending_prompts<'a>(
        &'a self,
        settings: &'a AppSettings,
        remote_job_id: &'a str,
        book_name: Option<&'a str>,
        format: Option<&'a str>,
    ) -> BoxFuture<'a, AppResult<()>>;
    fn cancel_remote_job<'a>(
        &'a self,
        settings: &'a AppSettings,
        remote_job_id: &'a str,
    ) -> BoxFuture<'a, AppResult<()>>;
    fn fetch_job_artifact<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
        title_hints: &'a [String],
        remote_created_ms: u64,
    ) -> BoxFuture<'a, AppResult<DownloadedArtifact>>;
    fn on_settings_changed(&self, settings: &AppSettings);
    fn shutdown(&self);
}

struct ManagedJob {
    info: DownloadJob,
    cancel_flag: Arc<AtomicBool>,
    title_hints: Vec<String>,
}

#[derive(Default)]
struct QueueState {
    jobs: Vec<ManagedJob>,
    pending_ids: VecDeque<String>,
    worker_running: bool,
}

/// 统一 Provider 注册表与本地 FIFO 串行下载队列（避免触发上游单活跃任务 429）
pub struct ProviderManager {
    providers: Vec<Arc<dyn BookProvider>>,
    next_job_seq: AtomicU64,
    queue: Arc<Mutex<QueueState>>,
    shutdown_flag: Arc<AtomicBool>,
}

impl ProviderManager {
    pub fn new(data_dir: PathBuf) -> Self {
        let tomato_provider: Arc<dyn BookProvider> =
            Arc::new(tomato::TomatoProvider::new(data_dir.clone()));
        let opds_provider: Arc<dyn BookProvider> = Arc::new(opds::OpdsProvider::new(data_dir));
        Self {
            providers: vec![tomato_provider, opds_provider],
            next_job_seq: AtomicU64::new(0),
            queue: Arc::new(Mutex::new(QueueState::default())),
            shutdown_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn list_providers(&self) -> Vec<ProviderInfo> {
        self.providers
            .iter()
            .map(|p| ProviderInfo {
                id: p.id().to_string(),
                name: p.display_name().to_string(),
            })
            .collect()
    }

    pub fn resolve_provider(&self, provider_id: Option<&str>) -> AppResult<Arc<dyn BookProvider>> {
        let target = provider_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_PROVIDER_ID);
        self.providers
            .iter()
            .find(|p| p.id().eq_ignore_ascii_case(target))
            .cloned()
            .ok_or_else(|| AppError::NotFound(format!("未找到书籍来源：{target}")))
    }

    pub fn list_jobs(&self, provider_id: Option<&str>) -> Vec<DownloadJob> {
        let filter = provider_id.map(str::trim).filter(|s| !s.is_empty());
        let Ok(guard) = self.queue.lock() else {
            return Vec::new();
        };
        let mut items: Vec<DownloadJob> = guard
            .jobs
            .iter()
            .filter(|entry| {
                filter
                    .map(|pid| entry.info.provider_id.eq_ignore_ascii_case(pid))
                    .unwrap_or(true)
            })
            .map(|entry| entry.info.clone())
            .collect();
        items.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.job_id.cmp(&a.job_id))
        });
        items
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_download(
        &self,
        app: AppHandle,
        db: Arc<DbManager>,
        data_dir: PathBuf,
        settings: &AppSettings,
        provider_id: Option<&str>,
        raw_book_id: &str,
        title_hint: Option<&str>,
        author_hint: Option<&str>,
    ) -> AppResult<DownloadJob> {
        self.enqueue_download_inner(
            Some(app),
            db,
            data_dir,
            settings,
            provider_id,
            raw_book_id,
            title_hint,
            author_hint,
        )
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn enqueue_download_detached(
        &self,
        db: Arc<DbManager>,
        data_dir: PathBuf,
        settings: &AppSettings,
        provider_id: Option<&str>,
        raw_book_id: &str,
        title_hint: Option<&str>,
        author_hint: Option<&str>,
    ) -> AppResult<DownloadJob> {
        self.enqueue_download_inner(
            None,
            db,
            data_dir,
            settings,
            provider_id,
            raw_book_id,
            title_hint,
            author_hint,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue_download_inner(
        &self,
        app: Option<AppHandle>,
        db: Arc<DbManager>,
        data_dir: PathBuf,
        settings: &AppSettings,
        provider_id: Option<&str>,
        raw_book_id: &str,
        title_hint: Option<&str>,
        author_hint: Option<&str>,
    ) -> AppResult<DownloadJob> {
        let provider = self.resolve_provider(provider_id)?;
        let book_id = raw_book_id.trim();
        if book_id.is_empty() {
            return Err(AppError::InvalidArgument("书籍 ID 不能为空".to_string()));
        }
        provider.validate_configured(settings)?;

        let pid = provider.id().to_string();
        let external_source_key = format!("{pid}:{book_id}");
        let clean_title = title_hint
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(book_id)
            .to_string();
        let clean_author = author_hint.map(str::trim).unwrap_or("").to_string();

        let (job, should_spawn) = {
            let mut guard = self
                .queue
                .lock()
                .map_err(|_| AppError::Internal("下载队列锁状态异常".to_string()))?;

            if let Some(existing) = guard
                .jobs
                .iter()
                .find(|entry| entry.info.external_source_key == external_source_key && entry.info.state.is_active())
            {
                return Ok(existing.info.clone());
            }

            let seq = self.next_job_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let job_id = format!("job-{seq}");
            let now = now_millis();
            let has_active_ahead = guard.worker_running || !guard.pending_ids.is_empty();
            let mut title_hints = Vec::new();
            if let Some(t) = title_hint.map(str::trim).filter(|s| !s.is_empty()) {
                title_hints.push(t.to_string());
            }

            let info = DownloadJob {
                job_id: job_id.clone(),
                remote_job_id: None,
                provider_id: pid,
                book_id: book_id.to_string(),
                external_source_key,
                title: clean_title,
                author: clean_author,
                state: DownloadJobState::Queued,
                saved_chapters: 0,
                chapter_total: 0,
                percent: 0,
                message: if has_active_ahead {
                    Some("排队等待前序任务完成".to_string())
                } else {
                    Some("正在准备下载…".to_string())
                },
                imported_book_id: None,
                import_status: None,
                created_at: now,
                updated_at: now,
            };

            guard.jobs.push(ManagedJob {
                info: info.clone(),
                cancel_flag: Arc::new(AtomicBool::new(false)),
                title_hints,
            });
            guard.pending_ids.push_back(job_id);
            prune_finished_jobs(&mut guard.jobs);

            let spawn = if !guard.worker_running {
                guard.worker_running = true;
                true
            } else {
                false
            };
            (info, spawn)
        };

        emit_job_updated(app.as_ref(), &job);

        if should_spawn {
            let providers = self.providers.clone();
            let queue = Arc::clone(&self.queue);
            let shutdown_flag = Arc::clone(&self.shutdown_flag);
            let fut = run_queue_worker(app, db, data_dir, providers, queue, shutdown_flag);
            #[cfg(test)]
            tokio::spawn(fut);
            #[cfg(not(test))]
            tauri::async_runtime::spawn(fut);
        }

        Ok(job)
    }

    pub async fn cancel_download(
        &self,
        app: &AppHandle,
        db: &DbManager,
        job_id: &str,
    ) -> AppResult<()> {
        self.cancel_download_inner(Some(app), db, job_id).await
    }

    #[cfg(test)]
    pub(crate) async fn cancel_download_detached(
        &self,
        db: &DbManager,
        job_id: &str,
    ) -> AppResult<()> {
        self.cancel_download_inner(None, db, job_id).await
    }

    async fn cancel_download_inner(
        &self,
        app: Option<&AppHandle>,
        db: &DbManager,
        job_id: &str,
    ) -> AppResult<()> {
        let target_id = job_id.trim();
        let action = {
            let mut guard = self
                .queue
                .lock()
                .map_err(|_| AppError::Internal("下载队列锁状态异常".to_string()))?;

            let state = &mut *guard;
            let Some(entry) = state.jobs.iter_mut().find(|e| e.info.job_id == target_id) else {
                return Err(AppError::NotFound("未找到对应的下载任务".to_string()));
            };

            if !entry.info.state.is_active() {
                return Ok(());
            }
            if entry.info.state == DownloadJobState::Importing {
                return Err(AppError::InvalidArgument(
                    "成品文件正在导入书架，请稍候完成".to_string(),
                ));
            }

            entry.cancel_flag.store(true, Ordering::Relaxed);
            if let Some(pos) = state.pending_ids.iter().position(|id| id == target_id) {
                state.pending_ids.remove(pos);
                entry.info.state = DownloadJobState::Canceled;
                entry.info.message = Some("已取消排队".to_string());
                entry.info.updated_at = now_millis();
                (entry.info.clone(), None)
            } else {
                let remote = entry
                    .info
                    .remote_job_id
                    .clone()
                    .map(|rid| (entry.info.provider_id.clone(), rid));
                entry.info.state = DownloadJobState::Canceled;
                entry.info.message = Some("已取消下载".to_string());
                entry.info.updated_at = now_millis();
                (entry.info.clone(), remote)
            }
        };

        emit_job_updated(app, &action.0);

        if let Some((provider_id, remote_job_id)) = action.1 {
            if let (Ok(provider), Ok(settings)) = (
                self.resolve_provider(Some(&provider_id)),
                settings_repo::get_app_settings(db),
            ) {
                let _ = provider.cancel_remote_job(&settings, &remote_job_id).await;
            }
        }

        Ok(())
    }

    pub fn on_settings_changed(&self, settings: &AppSettings) {
        for provider in &self.providers {
            provider.on_settings_changed(settings);
        }
    }

    pub fn shutdown(&self) {
        self.shutdown_flag.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.queue.lock() {
            guard.pending_ids.clear();
            for entry in &guard.jobs {
                if entry.info.state.is_active() {
                    entry.cancel_flag.store(true, Ordering::Relaxed);
                }
            }
        }
        for provider in &self.providers {
            provider.shutdown();
        }
    }
}

impl Drop for ProviderManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn prune_finished_jobs(jobs: &mut Vec<ManagedJob>) {
    let finished_count = jobs.iter().filter(|j| !j.info.state.is_active()).count();
    if finished_count <= MAX_FINISHED_JOBS {
        return;
    }
    let mut to_remove = finished_count - MAX_FINISHED_JOBS;
    jobs.retain(|j| {
        if to_remove > 0 && !j.info.state.is_active() {
            to_remove -= 1;
            false
        } else {
            true
        }
    });
}

fn emit_job_updated(app: Option<&AppHandle>, job: &DownloadJob) {
    if let Some(handle) = app {
        let _ = handle.emit_to("main", "app://provider-job-updated", job.clone());
    }
}

fn update_job<F>(app: Option<&AppHandle>, queue: &Mutex<QueueState>, job_id: &str, f: F) -> bool
where
    F: FnOnce(&mut ManagedJob) -> bool,
{
    let snapshot = {
        let Ok(mut guard) = queue.lock() else {
            return false;
        };
        let Some(entry) = guard.jobs.iter_mut().find(|e| e.info.job_id == job_id) else {
            return false;
        };
        if !f(entry) {
            return false;
        }
        entry.info.updated_at = now_millis();
        entry.info.clone()
    };
    emit_job_updated(app, &snapshot);
    true
}

fn push_unique_hint(hints: &mut Vec<String>, candidate: &str) {
    let trimmed = candidate.trim();
    if !trimmed.is_empty() && !hints.iter().any(|h| h == trimmed) {
        hints.push(trimmed.to_string());
    }
}

async fn sleep_interruptible(total: Duration, cancel: &AtomicBool, shutdown: &AtomicBool) -> bool {
    let step = Duration::from_millis(250);
    let mut elapsed = Duration::ZERO;
    while elapsed < total {
        if cancel.load(Ordering::Relaxed) || shutdown.load(Ordering::Relaxed) {
            return false;
        }
        let chunk = (total - elapsed).min(step);
        tokio::time::sleep(chunk).await;
        elapsed += chunk;
    }
    !cancel.load(Ordering::Relaxed) && !shutdown.load(Ordering::Relaxed)
}

async fn run_queue_worker(
    app: Option<AppHandle>,
    db: Arc<DbManager>,
    data_dir: PathBuf,
    providers: Vec<Arc<dyn BookProvider>>,
    queue: Arc<Mutex<QueueState>>,
    shutdown_flag: Arc<AtomicBool>,
) {
    loop {
        let next_task = {
            let Ok(mut guard) = queue.lock() else {
                return;
            };
            if shutdown_flag.load(Ordering::Relaxed) {
                guard.worker_running = false;
                return;
            }
            let Some(job_id) = guard.pending_ids.pop_front() else {
                guard.worker_running = false;
                return;
            };
            guard
                .jobs
                .iter()
                .find(|e| e.info.job_id == job_id)
                .map(|e| {
                    (
                        job_id,
                        e.info.provider_id.clone(),
                        e.info.book_id.clone(),
                        e.info.external_source_key.clone(),
                        Arc::clone(&e.cancel_flag),
                    )
                })
        };

        let Some((job_id, provider_id, book_id, ext_key, cancel_flag)) = next_task else {
            continue;
        };
        if cancel_flag.load(Ordering::Relaxed) {
            continue;
        }

        let Some(provider) = providers
            .iter()
            .find(|p| p.id().eq_ignore_ascii_case(&provider_id))
            .cloned()
        else {
            fail_job(app.as_ref(), &queue, &job_id, "未找到对应的书籍来源".to_string());
            continue;
        };

        execute_single_job(
            app.as_ref(),
            &db,
            &data_dir,
            &provider,
            &queue,
            &job_id,
            &book_id,
            &ext_key,
            &cancel_flag,
            &shutdown_flag,
        )
        .await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_single_job(
    app: Option<&AppHandle>,
    db: &Arc<DbManager>,
    data_dir: &Path,
    provider: &Arc<dyn BookProvider>,
    queue: &Arc<Mutex<QueueState>>,
    job_id: &str,
    book_id: &str,
    external_source_key: &str,
    cancel_flag: &AtomicBool,
    shutdown_flag: &AtomicBool,
) {
    let settings = match settings_repo::get_app_settings(db) {
        Ok(s) => s,
        Err(err) => {
            fail_job(app, queue, job_id, format!("读取应用配置失败：{err}"));
            return;
        }
    };

    update_job(app, queue, job_id, |entry| {
        if entry.cancel_flag.load(Ordering::Relaxed) {
            return false;
        }
        entry.info.state = DownloadJobState::Running;
        entry.info.message = Some("正在提交下载任务…".to_string());
        true
    });

    // 若外部下载器恰好有其他客户端占用唯一任务槽，则退避等待空闲而非立刻报错 429
    let mut rate_limit_retries = 0u32;
    let created = loop {
        if cancel_flag.load(Ordering::Relaxed) || shutdown_flag.load(Ordering::Relaxed) {
            mark_canceled(app, queue, job_id);
            return;
        }
        match provider.create_remote_job(&settings, book_id).await {
            Ok(created) => break created,
            Err(AppError::ProviderRateLimited(_)) if rate_limit_retries < RATE_LIMIT_MAX_RETRIES => {
                rate_limit_retries += 1;
                update_job(app, queue, job_id, |entry| {
                    if entry.cancel_flag.load(Ordering::Relaxed) {
                        return false;
                    }
                    entry.info.state = DownloadJobState::Queued;
                    entry.info.message = Some("等待下载器空闲…".to_string());
                    true
                });
                if !sleep_interruptible(RATE_LIMIT_BACKOFF, cancel_flag, shutdown_flag).await {
                    mark_canceled(app, queue, job_id);
                    return;
                }
            }
            Err(err) => {
                fail_job(app, queue, job_id, err.to_string());
                return;
            }
        }
    };

    let remote_job_id = created.remote_job_id;
    let format_warning = created.format_warning;
    if cancel_flag.load(Ordering::Relaxed) || shutdown_flag.load(Ordering::Relaxed) {
        let _ = provider.cancel_remote_job(&settings, &remote_job_id).await;
        mark_canceled(app, queue, job_id);
        return;
    }

    update_job(app, queue, job_id, |entry| {
        entry.info.remote_job_id = Some(remote_job_id.clone());
        entry.info.state = DownloadJobState::Running;
        entry.info.message = format_warning.clone();
        true
    });

    let mut remote_created_ms = 0u64;
    let mut transient_errors = 0u32;

    loop {
        if cancel_flag.load(Ordering::Relaxed) || shutdown_flag.load(Ordering::Relaxed) {
            let _ = provider.cancel_remote_job(&settings, &remote_job_id).await;
            mark_canceled(app, queue, job_id);
            return;
        }

        match provider.poll_remote_job(&settings, &remote_job_id).await {
            Ok(snap) => {
                transient_errors = 0;
                if remote_created_ms == 0 && snap.created_ms > 0 {
                    remote_created_ms = snap.created_ms;
                }

                // 自动应答下载后书名/格式交互选项，避免上游线程在 mpsc 通道上永久阻塞
                if !snap.book_name_options.is_empty() || !snap.format_options.is_empty() {
                    let chosen_name = snap.book_name_options.first().map(String::as_str);
                    let chosen_format =
                        pick_preferred_format_option(&snap.format_options, &settings.tomato_output_format);
                    let _ = provider
                        .resolve_pending_prompts(&settings, &remote_job_id, chosen_name, chosen_format)
                        .await;
                }

                match snap.state {
                    RemoteJobState::Queued | RemoteJobState::Running => {
                        update_job(app, queue, job_id, |entry| {
                            if entry.cancel_flag.load(Ordering::Relaxed) {
                                return false;
                            }
                            let mut changed = false;
                            if entry.info.state != DownloadJobState::Running {
                                entry.info.state = DownloadJobState::Running;
                                changed = true;
                            }
                            if let Some(title) = snap.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                push_unique_hint(&mut entry.title_hints, title);
                                if entry.info.title != title {
                                    entry.info.title = title.to_string();
                                    changed = true;
                                }
                            }
                            if let Some(author) = snap.author.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                if entry.info.author != author {
                                    entry.info.author = author.to_string();
                                    changed = true;
                                }
                            }
                            if entry.info.saved_chapters != snap.saved_chapters
                                || entry.info.chapter_total != snap.chapter_total
                                || entry.info.percent != snap.percent
                            {
                                entry.info.saved_chapters = snap.saved_chapters;
                                entry.info.chapter_total = snap.chapter_total;
                                entry.info.percent = snap.percent;
                                changed = true;
                            }
                            let next_msg = snap.message.clone().or_else(|| format_warning.clone());
                            if entry.info.message != next_msg {
                                entry.info.message = next_msg;
                                changed = true;
                            }
                            changed
                        });
                    }
                    RemoteJobState::Done => {
                        update_job(app, queue, job_id, |entry| {
                            if let Some(title) = snap.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                push_unique_hint(&mut entry.title_hints, title);
                                entry.info.title = title.to_string();
                            }
                            if let Some(author) = snap.author.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                                entry.info.author = author.to_string();
                            }
                            entry.info.saved_chapters = snap.saved_chapters;
                            entry.info.chapter_total = snap.chapter_total;
                            entry.info.state = DownloadJobState::Importing;
                            entry.info.percent = 100;
                            entry.info.message = Some("正在获取成品并导入书架…".to_string());
                            true
                        });
                        break;
                    }
                    RemoteJobState::Failed => {
                        let msg = snap
                            .message
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| "下载任务失败".to_string());
                        fail_job(app, queue, job_id, msg);
                        return;
                    }
                    RemoteJobState::Canceled => {
                        mark_canceled(app, queue, job_id);
                        return;
                    }
                    RemoteJobState::Missing => {
                        if cancel_flag.load(Ordering::Relaxed) {
                            mark_canceled(app, queue, job_id);
                        } else {
                            fail_job(app, queue, job_id, "下载任务已在服务端被移除".to_string());
                        }
                        return;
                    }
                }
            }
            Err(err) => {
                transient_errors += 1;
                if transient_errors >= POLL_MAX_TRANSIENT_ERRORS {
                    fail_job(app, queue, job_id, format!("轮询下载进度失败：{err}"));
                    return;
                }
            }
        }

        if !sleep_interruptible(JOB_POLL_INTERVAL, cancel_flag, shutdown_flag).await {
            let _ = provider.cancel_remote_job(&settings, &remote_job_id).await;
            mark_canceled(app, queue, job_id);
            return;
        }
    }

    let title_hints = queue
        .lock()
        .ok()
        .and_then(|g| {
            g.jobs
                .iter()
                .find(|e| e.info.job_id == job_id)
                .map(|e| e.title_hints.clone())
        })
        .unwrap_or_default();

    let artifact = match provider
        .fetch_job_artifact(&settings, book_id, &title_hints, remote_created_ms)
        .await
    {
        Ok(a) => a,
        Err(err) => {
            fail_job(app, queue, job_id, err.to_string());
            return;
        }
    };

    let temp_path = artifact.temp_path;
    let persisted_source = artifact.persisted_source_path.unwrap_or_default();
    let db_clone = Arc::clone(db);
    let data_dir_buf = data_dir.to_path_buf();
    let ext_key_owned = external_source_key.to_string();
    let temp_for_import = temp_path.clone();

    let import_res = tokio::task::spawn_blocking(move || {
        let Some(path_str) = temp_for_import.to_str() else {
            return Err(AppError::Internal("临时下载路径编码无效".to_string()));
        };
        Ok(engine::import_or_update_book(
            &db_clone,
            &data_dir_buf,
            path_str,
            ImportOrUpdateOptions {
                external_source_key: Some(&ext_key_owned),
                match_by_source_path: false,
                source_path_override: Some(&persisted_source),
            },
            |_| {},
        ))
    })
    .await;

    let _ = fs::remove_file(&temp_path);
    if let Some(parent) = temp_path.parent() {
        if parent.parent().is_some_and(|gp| gp.ends_with("tmp-imports")) {
            let _ = fs::remove_dir(parent);
        }
    }

    let item = match import_res {
        Ok(Ok(item)) => item,
        Ok(Err(err)) => {
            fail_job(app, queue, job_id, err.to_string());
            return;
        }
        Err(err) => {
            fail_job(app, queue, job_id, format!("导入任务执行异常：{err}"));
            return;
        }
    };

    match item.status.as_str() {
        "imported" | "updated" | "up_to_date" | "duplicate" => {
            let book = item.book;
            let imported_book_id = book.as_ref().map(|b| b.id.clone());
            let total_chapters = book.as_ref().map(|b| b.total_chapters).unwrap_or(0);
            let final_title = book.as_ref().map(|b| b.title.clone());
            let done_msg = match item.status.as_str() {
                "imported" => format!("已导入书架（共 {total_chapters} 章）"),
                "updated" => format!("已更新连载（共 {total_chapters} 章）"),
                "up_to_date" => "已是最新，无需更新".to_string(),
                _ => "书架中已存在相同内容的书籍".to_string(),
            };
            let status_copy = item.status.clone();
            update_job(app, queue, job_id, |entry| {
                if let Some(t) = final_title.as_deref() {
                    entry.info.title = t.to_string();
                }
                entry.info.state = DownloadJobState::Done;
                entry.info.percent = 100;
                entry.info.imported_book_id = imported_book_id.clone();
                entry.info.import_status = Some(status_copy.clone());
                entry.info.message = Some(done_msg.clone());
                true
            });
            if matches!(item.status.as_str(), "imported" | "updated") {
                if let (Some(handle), Some(b)) = (app, book) {
                    let _ = handle.emit_to(
                        "main",
                        "app://library-updated",
                        LibraryUpdatedEvent {
                            book_id: b.id,
                            title: b.title,
                            action: item.status,
                            total_chapters: b.total_chapters,
                            source: "provider".to_string(),
                        },
                    );
                }
            }
        }
        _ => {
            fail_job(
                app,
                queue,
                job_id,
                item.error.unwrap_or_else(|| "导入书籍失败".to_string()),
            );
        }
    }
}

fn pick_preferred_format_option<'a>(options: &'a [String], desired: &str) -> Option<&'a str> {
    let target = desired.trim().to_ascii_lowercase();
    options
        .iter()
        .find(|opt| opt.trim().eq_ignore_ascii_case(&target))
        .or_else(|| {
            options
                .iter()
                .find(|opt| opt.to_ascii_lowercase().contains(&target))
        })
        .or_else(|| options.first())
        .map(String::as_str)
}

fn mark_canceled(app: Option<&AppHandle>, queue: &Mutex<QueueState>, job_id: &str) {
    update_job(app, queue, job_id, |entry| {
        if entry.info.state == DownloadJobState::Canceled {
            return false;
        }
        entry.info.state = DownloadJobState::Canceled;
        entry.info.message = Some("已取消下载".to_string());
        true
    });
}

fn fail_job(app: Option<&AppHandle>, queue: &Mutex<QueueState>, job_id: &str, message: String) {
    update_job(app, queue, job_id, |entry| {
        if entry.cancel_flag.load(Ordering::Relaxed) {
            entry.info.state = DownloadJobState::Canceled;
            entry.info.message = Some("已取消下载".to_string());
            return true;
        }
        entry.info.state = DownloadJobState::Failed;
        entry.info.message = Some(message);
        true
    });
}
