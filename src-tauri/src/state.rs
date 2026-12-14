use crate::db::DbManager;
use crate::provider::ProviderManager;
use crate::system::ai::AiStreamManager;
use crate::system::mini_window::MiniWindowManager;
use crate::system::watcher::WatchFolderManager;
use crate::system::webdav::WebDavSyncManager;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub data_dir: PathBuf,
    pub db: Arc<DbManager>,
    pub pending_open_files: Mutex<Vec<String>>,
    pub search_cancel: Mutex<Arc<AtomicBool>>,
    pub active_boss_key: Mutex<Option<String>>,
    pub mini_window: MiniWindowManager,
    pub watch_folder: WatchFolderManager,
    pub providers: ProviderManager,
    pub ai_streams: Arc<AiStreamManager>,
    pub webdav: WebDavSyncManager,
}

impl AppState {
    pub fn new(data_dir: PathBuf, db: DbManager, initial_files: Vec<String>) -> Self {
        let providers = ProviderManager::new(data_dir.clone());
        Self {
            data_dir,
            db: Arc::new(db),
            pending_open_files: Mutex::new(initial_files),
            search_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            active_boss_key: Mutex::new(None),
            mini_window: MiniWindowManager::new(),
            watch_folder: WatchFolderManager::new(),
            providers,
            ai_streams: Arc::new(AiStreamManager::new()),
            webdav: WebDavSyncManager::new(),
        }
    }

    pub fn shutdown_background_services(&self) {
        self.ai_streams.cancel_all();
        self.mini_window.cancel_pending();
        self.watch_folder.stop();
        self.providers.shutdown();
    }

    pub fn push_pending_files(&self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.pending_open_files.lock() {
            for p in paths {
                if !guard.contains(&p) {
                    guard.push(p);
                }
            }
        }
    }

    pub fn take_pending_files(&self) -> Vec<String> {
        match self.pending_open_files.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(_) => Vec::new(),
        }
    }

    /// 取消当前进行中的全文检索，并返回供新检索使用的新令牌
    pub fn reset_search_cancel(&self) -> Arc<AtomicBool> {
        let next = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.search_cancel.lock() {
            guard.store(true, Ordering::Relaxed);
            *guard = Arc::clone(&next);
        }
        next
    }

    pub fn cancel_active_search(&self) {
        if let Ok(guard) = self.search_cancel.lock() {
            guard.store(true, Ordering::Relaxed);
        }
    }
}
