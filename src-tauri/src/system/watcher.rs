use crate::db::DbManager;
use crate::engine::{self, ImportOrUpdateOptions};
use crate::error::{AppError, AppResult};
use crate::models::{LibraryUpdatedEvent, WatchScanSummary};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use tauri::{AppHandle, Emitter};

const IGNORED_TEMP_EXTENSIONS: &[&str] = &[
    "crdownload",
    "part",
    "tmp",
    "temp",
    "download",
    "opdownload",
    "!ut",
    "bc!",
    "aria2",
];

#[cfg(target_os = "windows")]
mod live_watch {
    use super::{import_watch_file_isolated, is_candidate_book_path, is_file_readable_nonempty};
    use crate::db::DbManager;
    use crate::error::{AppError, AppResult};
    use crate::models::LibraryUpdatedEvent;
    use notify::event::ModifyKind;
    use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Emitter};

    const DEBOUNCE_DURATION: Duration = Duration::from_millis(1200);
    const STABILITY_INTERVAL: Duration = Duration::from_millis(400);
    const RETRY_DELAY: Duration = Duration::from_millis(1000);
    const TICK_INTERVAL: Duration = Duration::from_millis(250);
    const MAX_STABILITY_RETRIES: u8 = 15;

    struct ActiveWatcher {
        normalized_dir: String,
        stop: Arc<AtomicBool>,
        _watcher: RecommendedWatcher,
        _tx: mpsc::Sender<PathBuf>,
    }

    struct PendingFile {
        ready_at: Instant,
        retries: u8,
    }

    /// 管理单目录（非递归）热启停监听，内置防抖与文件写入稳定校验
    #[derive(Default)]
    pub struct WatchFolderManager {
        inner: Mutex<Option<ActiveWatcher>>,
    }

    impl WatchFolderManager {
        pub fn new() -> Self {
            Self::default()
        }

        /// 按最新设置动态启用、切换或停止目录监听（目录未设置或暂不存在时静默停用）
        pub fn reconfigure(
            &self,
            app: AppHandle,
            db: Arc<DbManager>,
            data_dir: PathBuf,
            enabled: bool,
            raw_dir: &str,
        ) -> AppResult<()> {
            let trimmed = raw_dir.trim();
            if !enabled || trimmed.is_empty() {
                self.stop();
                return Ok(());
            }

            let dir_path = PathBuf::from(trimmed);
            if !dir_path.is_dir() {
                self.stop();
                return Ok(());
            }

            let canonical_dir = fs::canonicalize(&dir_path).unwrap_or_else(|_| dir_path.clone());
            let normalized_dir = normalize_dir_key(&canonical_dir);

            let mut guard = self
                .inner
                .lock()
                .map_err(|_| AppError::Internal("目录监听锁状态异常".to_string()))?;

            if let Some(active) = guard.as_ref() {
                if active.normalized_dir == normalized_dir {
                    return Ok(());
                }
            }

            // 先停止旧监听实例
            if let Some(prev) = guard.take() {
                prev.stop.store(true, Ordering::Relaxed);
            }

            let (tx, rx) = mpsc::channel::<PathBuf>();
            let event_tx = tx.clone();
            let watch_root_key = normalized_dir.clone();

            let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
                let Ok(event) = res else {
                    return;
                };
                if !is_relevant_event_kind(&event.kind) {
                    return;
                }
                for path in event.paths {
                    if !is_direct_child_of(&path, &watch_root_key) {
                        continue;
                    }
                    if is_candidate_book_path(&path) {
                        let _ = event_tx.send(path);
                    }
                }
            })
            .map_err(|e| AppError::Internal(format!("初始化目录监听失败：{e}")))?;

            watcher
                .watch(&dir_path, RecursiveMode::NonRecursive)
                .map_err(|e| AppError::Internal(format!("无法监听指定目录：{e}")))?;

            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = Arc::clone(&stop);

            thread::Builder::new()
                .name("quietread-watch-folder".to_string())
                .spawn(move || {
                    run_debounce_loop(rx, worker_stop, app, db, data_dir);
                })
                .map_err(|e| AppError::Internal(format!("启动目录监听线程失败：{e}")))?;

            *guard = Some(ActiveWatcher {
                normalized_dir,
                stop,
                _watcher: watcher,
                _tx: tx,
            });
            Ok(())
        }

        pub fn stop(&self) {
            if let Ok(mut guard) = self.inner.lock() {
                if let Some(prev) = guard.take() {
                    prev.stop.store(true, Ordering::Relaxed);
                }
            }
        }
    }

    impl Drop for WatchFolderManager {
        fn drop(&mut self) {
            self.stop();
        }
    }

    fn run_debounce_loop(
        rx: mpsc::Receiver<PathBuf>,
        stop: Arc<AtomicBool>,
        app: AppHandle,
        db: Arc<DbManager>,
        data_dir: PathBuf,
    ) {
        let mut pending: HashMap<PathBuf, PendingFile> = HashMap::new();

        while !stop.load(Ordering::Relaxed) {
            match rx.recv_timeout(TICK_INTERVAL) {
                Ok(path) => {
                    pending.insert(
                        path,
                        PendingFile {
                            ready_at: Instant::now() + DEBOUNCE_DURATION,
                            retries: 0,
                        },
                    );
                    while let Ok(more) = rx.try_recv() {
                        pending.insert(
                            more,
                            PendingFile {
                                ready_at: Instant::now() + DEBOUNCE_DURATION,
                                retries: 0,
                            },
                        );
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }

            if stop.load(Ordering::Relaxed) || pending.is_empty() {
                continue;
            }

            let now = Instant::now();
            let due_paths: Vec<PathBuf> = pending
                .iter()
                .filter(|(_, entry)| entry.ready_at <= now)
                .map(|(path, _)| path.clone())
                .collect();

            for path in due_paths {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let Some(entry) = pending.remove(&path) else {
                    continue;
                };
                if !path.is_file() || !is_candidate_book_path(&path) {
                    continue;
                }

                if !wait_and_verify_stable(&path, &stop) {
                    if !stop.load(Ordering::Relaxed)
                        && entry.retries < MAX_STABILITY_RETRIES
                        && path.exists()
                    {
                        pending.insert(
                            path,
                            PendingFile {
                                ready_at: Instant::now() + RETRY_DELAY,
                                retries: entry.retries + 1,
                            },
                        );
                    }
                    continue;
                }

                let Some(path_str) = path.to_str() else {
                    continue;
                };

                let Some(result) = import_watch_file_isolated(&db, &data_dir, path_str) else {
                    continue;
                };

                if matches!(result.status.as_str(), "imported" | "updated") {
                    if let Some(book) = result.book {
                        let _ = app.emit_to(
                            "main",
                            "app://library-updated",
                            LibraryUpdatedEvent {
                                book_id: book.id,
                                title: book.title,
                                action: result.status,
                                total_chapters: book.total_chapters,
                                source: "watch_folder".to_string(),
                            },
                        );
                    }
                }
            }
        }
    }

    fn is_relevant_event_kind(kind: &EventKind) -> bool {
        match kind {
            EventKind::Create(_) | EventKind::Any => true,
            EventKind::Modify(ModifyKind::Metadata(_)) => false,
            EventKind::Modify(_) => true,
            _ => false,
        }
    }

    fn normalize_dir_key(path: &Path) -> String {
        let raw = path.to_string_lossy().replace('/', "\\");
        let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
        stripped.trim_end_matches('\\').to_ascii_lowercase()
    }

    fn is_direct_child_of(path: &Path, normalized_root: &str) -> bool {
        let Some(parent) = path.parent() else {
            return false;
        };
        let canon = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        normalize_dir_key(&canon) == normalized_root
    }

    fn wait_and_verify_stable(path: &Path, stop: &AtomicBool) -> bool {
        let Ok(meta1) = fs::metadata(path) else {
            return false;
        };
        let len1 = meta1.len();
        if !meta1.is_file() || len1 == 0 {
            return false;
        }
        let mtime1 = meta1.modified().ok();

        thread::sleep(STABILITY_INTERVAL);
        if stop.load(Ordering::Relaxed) {
            return false;
        }

        let Ok(meta2) = fs::metadata(path) else {
            return false;
        };
        if !meta2.is_file() || meta2.len() != len1 || meta2.modified().ok() != mtime1 {
            return false;
        }

        is_file_readable_nonempty(path)
    }
}

#[cfg(target_os = "windows")]
pub use live_watch::WatchFolderManager;

/// 非 Windows 平台目录监听安全空操作桩
#[cfg(not(target_os = "windows"))]
#[derive(Default)]
pub struct WatchFolderManager;

#[cfg(not(target_os = "windows"))]
impl WatchFolderManager {
    pub fn new() -> Self {
        Self
    }

    pub fn reconfigure(
        &self,
        _app: AppHandle,
        _db: std::sync::Arc<DbManager>,
        _data_dir: std::path::PathBuf,
        _enabled: bool,
        _raw_dir: &str,
    ) -> AppResult<()> {
        Ok(())
    }

    pub fn stop(&self) {}
}

/// 手动扫描监听目录（仅顶层目录，跳过临时下载后缀与不可读文件；单本异常隔离不中断整批扫描）
pub fn scan_directory(
    app: &AppHandle,
    db: &DbManager,
    data_dir: &Path,
    raw_dir: &str,
) -> AppResult<WatchScanSummary> {
    let (summary, event) = scan_directory_files(db, data_dir, raw_dir)?;
    if let Some(payload) = event {
        let _ = app.emit_to("main", "app://library-updated", payload);
    }
    Ok(summary)
}

pub(crate) fn scan_directory_files(
    db: &DbManager,
    data_dir: &Path,
    raw_dir: &str,
) -> AppResult<(WatchScanSummary, Option<LibraryUpdatedEvent>)> {
    let trimmed = raw_dir.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidArgument("请先选择监听文件夹路径".to_string()));
    }
    let dir_path = Path::new(trimmed);
    if !dir_path.is_dir() {
        return Err(AppError::NotFound("指定的监听文件夹不存在".to_string()));
    }

    let mut summary = WatchScanSummary::default();
    let mut last_changed: Option<(String, String, String, i64)> = None;

    for entry in fs::read_dir(dir_path)? {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if !path.is_file() || !is_candidate_book_path(&path) {
            continue;
        }
        summary.scanned += 1;

        if !is_file_readable_nonempty(&path) {
            summary.skipped += 1;
            continue;
        }

        let Some(path_str) = path.to_str() else {
            summary.skipped += 1;
            continue;
        };

        let result = match import_watch_file_isolated(db, data_dir, path_str) {
            Some(res) => res,
            None => {
                summary.failed += 1;
                continue;
            }
        };

        match result.status.as_str() {
            "imported" => {
                summary.imported += 1;
                if let Some(book) = result.book {
                    last_changed = Some((
                        book.id,
                        book.title,
                        "imported".to_string(),
                        book.total_chapters,
                    ));
                }
            }
            "updated" => {
                summary.updated += 1;
                if let Some(book) = result.book {
                    last_changed = Some((
                        book.id,
                        book.title,
                        "updated".to_string(),
                        book.total_chapters,
                    ));
                }
            }
            "up_to_date" | "duplicate" => {
                summary.skipped += 1;
            }
            _ => {
                summary.failed += 1;
            }
        }
    }

    let changed_count = summary.imported + summary.updated;
    let event = if changed_count > 0 {
        let payload = if changed_count == 1 {
            if let Some((book_id, title, action, total_chapters)) = last_changed {
                LibraryUpdatedEvent {
                    book_id,
                    title,
                    action,
                    total_chapters,
                    source: "watch_scan".to_string(),
                }
            } else {
                LibraryUpdatedEvent {
                    book_id: String::new(),
                    title: String::new(),
                    action: "batch".to_string(),
                    total_chapters: 0,
                    source: "watch_scan".to_string(),
                }
            }
        } else {
            LibraryUpdatedEvent {
                book_id: String::new(),
                title: String::new(),
                action: "batch".to_string(),
                total_chapters: 0,
                source: "watch_scan".to_string(),
            }
        };
        Some(payload)
    } else {
        None
    };

    Ok((summary, event))
}

fn import_watch_file_isolated(
    db: &DbManager,
    data_dir: &Path,
    path_str: &str,
) -> Option<crate::models::ImportItemResult> {
    match catch_unwind(AssertUnwindSafe(|| {
        engine::import_or_update_book(
            db,
            data_dir,
            path_str,
            ImportOrUpdateOptions {
                external_source_key: None,
                match_by_source_path: true,
                source_path_override: None,
            },
            |_| {},
        )
    })) {
        Ok(res) => Some(res),
        Err(payload) => {
            let reason = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("未知 panic");
            eprintln!("[QuietRead] 警告：解析监听文件失败并已跳过（{path_str}）：{reason}");
            None
        }
    }
}

/// 仅放行非隐藏的 .txt / .epub 常规文件名，自动排除常见下载器临时后缀
pub(crate) fn is_candidate_book_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.starts_with('.') || trimmed.starts_with('~') {
        return false;
    }
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let ext_lower = ext.to_ascii_lowercase();
    if IGNORED_TEMP_EXTENSIONS.contains(&ext_lower.as_str()) {
        return false;
    }
    ext_lower == "txt" || ext_lower == "epub"
}

fn is_file_readable_nonempty(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() == 0 {
        return false;
    }
    let Ok(mut file) = OpenOptions::new().read(true).open(path) else {
        return false;
    };
    let mut probe = [0u8; 1];
    file.read(&mut probe).map(|n| n > 0).unwrap_or(false)
}
