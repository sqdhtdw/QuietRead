use crate::db::{settings_repo, DbManager};
use crate::engine::normalize_fs_path_for_dedup;
use crate::error::{AppError, AppResult, CommandError};
use crate::models::{
    AppInfo, AppSettings, AppSettingsPatch, BackupSummary, RedundantCacheCleanResult,
    RedundantCacheScanResult, SystemFont,
};
use crate::state::AppState;
use crate::system::{fonts, opacity as win_opacity, shortcut as boss_shortcut};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Manager, State, WebviewWindow};

pub const REDUNDANT_CACHE_MIN_AGE_SECS: u64 = 60;
const PRE_SYNC_BACKUP_TMP_FILE: &str = "pre-sync-backup.db.tmp";
const MAX_CACHE_SCAN_DEPTH: usize = 8;

#[tauri::command]
pub async fn get_app_settings(state: State<'_, AppState>) -> Result<AppSettings, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || settings_repo::get_app_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn update_app_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: AppSettingsPatch,
) -> Result<AppSettings, CommandError> {
    let db = Arc::clone(&state.db);
    let pin_patch = patch.always_on_top;
    let opacity_patch = patch.window_opacity;
    let mini_pin_patch = patch.mini_window_always_on_top;
    let mini_opacity_patch = patch.mini_window_opacity;
    let mini_auto_fade_patch = patch.mini_auto_fade;
    let mini_idle_opacity_patch = patch.mini_idle_opacity;
    let watch_touched = patch.watch_folder_enabled.is_some() || patch.watch_folder_path.is_some();
    let provider_touched = patch.tomato_bridge_mode.is_some()
        || patch.tomato_exe_path.is_some()
        || patch.tomato_server_url.is_some()
        || patch.tomato_password.is_some()
        || patch.opds_base_url.is_some()
        || patch.opds_username.is_some()
        || patch.opds_password.is_some();
    let updated = tokio::task::spawn_blocking(move || settings_repo::update_app_settings(&db, &patch))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;

    if let Some(window) = app.get_webview_window("main") {
        if state.mini_window.is_active() {
            state.mini_window.apply_live_preferences_if_active(
                &window,
                mini_opacity_patch,
                mini_pin_patch,
                mini_auto_fade_patch,
                mini_idle_opacity_patch,
                &updated,
            );
        } else {
            #[cfg(target_os = "windows")]
            if let Some(pin) = pin_patch {
                let _ = window.set_always_on_top(pin);
            }
            #[cfg(not(target_os = "windows"))]
            let _ = pin_patch;
            if let Some(op) = opacity_patch {
                let _ = win_opacity::apply_window_opacity(&window, op);
            }
        }
    }
    if watch_touched {
        let _ = state.watch_folder.reconfigure(
            app.clone(),
            Arc::clone(&state.db),
            state.data_dir.clone(),
            updated.watch_folder_enabled,
            &updated.watch_folder_path,
        );
    }
    if provider_touched {
        state.providers.on_settings_changed(&updated);
    }
    Ok(updated)
}

#[tauri::command]
pub async fn reset_reader_settings(state: State<'_, AppState>) -> Result<AppSettings, CommandError> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || settings_repo::reset_reader_settings(&db))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_system_fonts() -> Result<Vec<SystemFont>, CommandError> {
    tokio::task::spawn_blocking(fonts::enumerate_system_fonts)
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())
}

#[tauri::command]
pub async fn set_window_opacity(
    window: WebviewWindow,
    state: State<'_, AppState>,
    opacity: f64,
) -> Result<f64, CommandError> {
    let applied = if state.mini_window.is_active() {
        if !opacity.is_finite() {
            return Err(AppError::InvalidArgument("透明度数值无效".to_string()).into());
        }
        opacity.clamp(win_opacity::MIN_OPACITY, 1.0)
    } else {
        win_opacity::apply_window_opacity(&window, opacity)?
    };
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        settings_repo::update_app_settings(
            &db,
            &AppSettingsPatch {
                window_opacity: Some(applied),
                ..Default::default()
            },
        )
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    Ok(applied)
}

#[tauri::command]
pub async fn set_boss_key(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    shortcut: String,
) -> Result<(), CommandError> {
    let normalized = boss_shortcut::configure_boss_key(&app, enabled, &shortcut)?;
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        settings_repo::update_app_settings(
            &db,
            &AppSettingsPatch {
                boss_key_enabled: Some(enabled),
                boss_key_shortcut: if normalized.is_empty() {
                    None
                } else {
                    Some(normalized)
                },
                ..Default::default()
            },
        )
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;
    Ok(())
}

#[tauri::command]
pub async fn get_app_info(state: State<'_, AppState>) -> Result<AppInfo, CommandError> {
    let data_dir = state.data_dir.clone();
    let db_path = state.db.db_path().to_path_buf();
    tokio::task::spawn_blocking(move || {
        let db_size_bytes = fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
        let pre_sync_tmp_bytes = fs::metadata(data_dir.join(PRE_SYNC_BACKUP_TMP_FILE))
            .map(|m| if m.is_file() { m.len() } else { 0 })
            .unwrap_or(0);
        let cache_size_bytes = dir_size(&data_dir.join("cache"))
            + dir_size(&data_dir.join("covers"))
            + dir_size(&data_dir.join("books"))
            + pre_sync_tmp_bytes;
        AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            data_dir: data_dir.to_string_lossy().to_string(),
            db_size_bytes,
            cache_size_bytes,
        }
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()).to_command_error())
}

#[tauri::command]
pub async fn scan_redundant_cache(
    state: State<'_, AppState>,
) -> Result<RedundantCacheScanResult, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || scan_redundant_cache_in(&db, &data_dir))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn clean_redundant_cache(
    state: State<'_, AppState>,
) -> Result<RedundantCacheCleanResult, CommandError> {
    let db = Arc::clone(&state.db);
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || clean_redundant_cache_in(&db, &data_dir))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn open_data_dir(state: State<'_, AppState>) -> Result<(), CommandError> {
    let dir = state.data_dir.clone();
    if !dir.is_dir() {
        fs::create_dir_all(&dir).map_err(AppError::from)?;
    }

    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map_err(AppError::from)?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = dir;
        Err(AppError::Internal("当前平台不支持打开数据目录".to_string()).into())
    }
}

#[tauri::command]
pub async fn export_backup(
    state: State<'_, AppState>,
    dest_path: String,
) -> Result<BackupSummary, CommandError> {
    let db = Arc::clone(&state.db);
    let dest = PathBuf::from(dest_path.trim());
    tokio::task::spawn_blocking(move || db.export_backup(&dest))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())?
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    src_path: String,
) -> Result<BackupSummary, CommandError> {
    state.cancel_active_search();
    let db = Arc::clone(&state.db);
    let src = PathBuf::from(src_path.trim());
    let summary = tokio::task::spawn_blocking(move || db.import_backup(&src))
        .await
        .map_err(|e| AppError::Internal(e.to_string()).to_command_error())??;

    // 恢复后同步窗口置顶、透明度与老板键偏好
    if let Ok(settings) = settings_repo::get_app_settings(&state.db) {
        if let Some(window) = app.get_webview_window("main") {
            #[cfg(target_os = "windows")]
            let _ = window.set_always_on_top(settings.always_on_top);
            let _ = win_opacity::apply_window_opacity(&window, settings.window_opacity);
        }
        let _ = boss_shortcut::configure_boss_key(&app, settings.boss_key_enabled, &settings.boss_key_shortcut);
        let _ = state.watch_folder.reconfigure(
            app.clone(),
            Arc::clone(&state.db),
            state.data_dir.clone(),
            settings.watch_folder_enabled,
            &settings.watch_folder_path,
        );
        state.providers.on_settings_changed(&settings);
    }

    Ok(summary)
}

#[tauri::command]
pub fn set_mini_window_mode(
    window: WebviewWindow,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<bool, CommandError> {
    state
        .mini_window
        .set_mode(&window, &state.db, enabled)
        .map_err(Into::into)
}

#[tauri::command]
pub fn set_mini_window_fade_state(
    window: WebviewWindow,
    state: State<'_, AppState>,
    faded: bool,
) -> Result<f64, CommandError> {
    state
        .mini_window
        .set_fade_state(&window, &state.db, faded)
        .map_err(Into::into)
}

#[tauri::command]
pub fn restart_app(app: AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.shutdown_background_services();
    }
    #[cfg(target_os = "windows")]
    app.restart();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RedundantTargetKind {
    OrphanCover,
    RedundantCache,
}

#[derive(Debug, Clone)]
struct RedundantTarget {
    kind: RedundantTargetKind,
    path: PathBuf,
    size_bytes: u64,
}

#[derive(Debug, Default)]
struct RedundantScanPlan {
    targets: Vec<RedundantTarget>,
    skipped_recent_count: usize,
}

#[derive(Debug, Default)]
struct ActiveBookAssetRefs {
    cover_rel_keys: HashSet<String>,
    cover_abs_keys: HashSet<String>,
    cache_rel_keys: HashSet<String>,
    cache_abs_keys: HashSet<String>,
    source_abs_keys: HashSet<String>,
}

impl ActiveBookAssetRefs {
    fn is_active_cover(&self, rel_key: Option<&str>, abs_key: &str) -> bool {
        if self.cover_abs_keys.contains(abs_key) {
            return true;
        }
        rel_key.is_some_and(|k| self.cover_rel_keys.contains(k))
    }

    fn is_active_cache(&self, rel_key: Option<&str>, abs_key: &str) -> bool {
        if self.cache_abs_keys.contains(abs_key) {
            return true;
        }
        rel_key.is_some_and(|k| self.cache_rel_keys.contains(k))
    }
}

pub fn scan_redundant_cache_in(
    db: &DbManager,
    data_dir: &Path,
) -> AppResult<RedundantCacheScanResult> {
    scan_redundant_cache_with_options(
        db,
        data_dir,
        SystemTime::now(),
        Duration::from_secs(REDUNDANT_CACHE_MIN_AGE_SECS),
    )
}

pub fn clean_redundant_cache_in(
    db: &DbManager,
    data_dir: &Path,
) -> AppResult<RedundantCacheCleanResult> {
    clean_redundant_cache_with_options(
        db,
        data_dir,
        SystemTime::now(),
        Duration::from_secs(REDUNDANT_CACHE_MIN_AGE_SECS),
    )
}

pub fn scan_redundant_cache_with_options(
    db: &DbManager,
    data_dir: &Path,
    now: SystemTime,
    min_age: Duration,
) -> AppResult<RedundantCacheScanResult> {
    let plan = collect_redundant_targets(db, data_dir, now, min_age)?;
    let mut summary = RedundantCacheScanResult {
        skipped_recent_count: plan.skipped_recent_count,
        ..Default::default()
    };
    for target in plan.targets {
        match target.kind {
            RedundantTargetKind::OrphanCover => {
                summary.orphan_cover_count += 1;
                summary.orphan_cover_bytes = summary
                    .orphan_cover_bytes
                    .saturating_add(target.size_bytes);
            }
            RedundantTargetKind::RedundantCache => {
                summary.redundant_cache_count += 1;
                summary.redundant_cache_bytes = summary
                    .redundant_cache_bytes
                    .saturating_add(target.size_bytes);
            }
        }
    }
    summary.total_reclaimable_bytes = summary
        .orphan_cover_bytes
        .saturating_add(summary.redundant_cache_bytes);
    Ok(summary)
}

pub fn clean_redundant_cache_with_options(
    db: &DbManager,
    data_dir: &Path,
    now: SystemTime,
    min_age: Duration,
) -> AppResult<RedundantCacheCleanResult> {
    let plan = collect_redundant_targets(db, data_dir, now, min_age)?;
    let mut result = RedundantCacheCleanResult::default();
    for target in plan.targets {
        let Ok(meta) = fs::symlink_metadata(&target.path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() || !is_file_old_enough(&meta, now, min_age)
        {
            continue;
        }
        let actual_size = meta.len();
        match fs::remove_file(&target.path) {
            Ok(()) => {
                match target.kind {
                    RedundantTargetKind::OrphanCover => result.removed_cover_count += 1,
                    RedundantTargetKind::RedundantCache => result.removed_cache_count += 1,
                }
                result.freed_bytes = result.freed_bytes.saturating_add(actual_size);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                result.failed_count += 1;
            }
        }
    }
    Ok(result)
}

fn collect_redundant_targets(
    db: &DbManager,
    data_dir: &Path,
    now: SystemTime,
    min_age: Duration,
) -> AppResult<RedundantScanPlan> {
    let mut plan = RedundantScanPlan::default();
    if !data_dir.is_dir() {
        return Ok(plan);
    }
    let Ok(canon_data_dir) = fs::canonicalize(data_dir) else {
        return Ok(plan);
    };
    let refs = load_active_book_asset_refs(db, data_dir)?;

    scan_managed_dir(
        data_dir,
        &canon_data_dir,
        "covers",
        RedundantTargetKind::OrphanCover,
        &refs,
        now,
        min_age,
        &mut plan,
    );
    scan_managed_dir(
        data_dir,
        &canon_data_dir,
        "cache",
        RedundantTargetKind::RedundantCache,
        &refs,
        now,
        min_age,
        &mut plan,
    );
    scan_managed_dir(
        data_dir,
        &canon_data_dir,
        "books",
        RedundantTargetKind::RedundantCache,
        &refs,
        now,
        min_age,
        &mut plan,
    );

    // 检查应用数据目录根下残留的同步前滚动备份临时文件 pre-sync-backup.db.tmp
    let pre_sync_tmp = data_dir.join(PRE_SYNC_BACKUP_TMP_FILE);
    if let Ok(meta) = fs::symlink_metadata(&pre_sync_tmp) {
        if !meta.file_type().is_symlink() && meta.is_file() {
            if let Ok(canon_tmp) = fs::canonicalize(&pre_sync_tmp) {
                let expected = canon_data_dir.join(PRE_SYNC_BACKUP_TMP_FILE);
                if canon_tmp == expected {
                    let (_, abs_key) = normalize_fs_path_for_dedup(&canon_tmp);
                    if !refs.source_abs_keys.contains(&abs_key) {
                        if is_file_old_enough(&meta, now, min_age) {
                            plan.targets.push(RedundantTarget {
                                kind: RedundantTargetKind::RedundantCache,
                                path: pre_sync_tmp,
                                size_bytes: meta.len(),
                            });
                        } else {
                            plan.skipped_recent_count += 1;
                        }
                    }
                }
            }
        }
    }

    Ok(plan)
}

fn load_active_book_asset_refs(
    db: &DbManager,
    data_dir: &Path,
) -> AppResult<ActiveBookAssetRefs> {
    db.with_read(|conn| {
        let mut refs = ActiveBookAssetRefs::default();
        let mut stmt =
            conn.prepare("SELECT cover_path, cache_path, source_path FROM books;")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;

        for row in rows {
            let (cover_opt, cache_rel, source_path) = row?;

            if let Some(cover_rel) = cover_opt.as_deref() {
                register_active_asset(
                    data_dir,
                    cover_rel,
                    &mut refs.cover_rel_keys,
                    &mut refs.cover_abs_keys,
                );
            }

            register_active_asset(
                data_dir,
                &cache_rel,
                &mut refs.cache_rel_keys,
                &mut refs.cache_abs_keys,
            );

            let src_trimmed = source_path.trim();
            if !src_trimmed.is_empty() {
                let src_p = Path::new(src_trimmed);
                if src_p.exists() {
                    let (_, abs_key) = normalize_fs_path_for_dedup(src_p);
                    refs.source_abs_keys.insert(abs_key);
                }
            }
        }

        Ok(refs)
    })
}

#[allow(clippy::too_many_arguments)]
fn scan_managed_dir(
    data_dir: &Path,
    canon_data_dir: &Path,
    subdir: &str,
    kind: RedundantTargetKind,
    refs: &ActiveBookAssetRefs,
    now: SystemTime,
    min_age: Duration,
    plan: &mut RedundantScanPlan,
) {
    let root_dir = data_dir.join(subdir);
    let Ok(root_meta) = fs::symlink_metadata(&root_dir) else {
        return;
    };
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return;
    }
    let Ok(canon_root) = fs::canonicalize(&root_dir) else {
        return;
    };
    if !canon_root.starts_with(canon_data_dir) {
        return;
    }

    walk_managed_dir(
        &root_dir,
        canon_data_dir,
        &canon_root,
        0,
        kind,
        refs,
        now,
        min_age,
        plan,
    );
}

fn register_active_asset(
    data_dir: &Path,
    raw_path: &str,
    rel_keys: &mut HashSet<String>,
    abs_keys: &mut HashSet<String>,
) {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Some(norm) = normalize_managed_rel_key(trimmed) {
        let candidate = data_dir.join(&norm);
        if candidate.is_file() {
            let (_, abs_key) = normalize_fs_path_for_dedup(&candidate);
            abs_keys.insert(abs_key);
        }
        rel_keys.insert(case_fold_rel_key(&norm));
        return;
    }
    let abs = Path::new(trimmed);
    if abs.is_absolute() && abs.is_file() {
        let (_, abs_key) = normalize_fs_path_for_dedup(abs);
        abs_keys.insert(abs_key);
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_managed_dir(
    dir: &Path,
    canon_data_dir: &Path,
    canon_root: &Path,
    depth: usize,
    kind: RedundantTargetKind,
    refs: &ActiveBookAssetRefs,
    now: SystemTime,
    min_age: Duration,
    plan: &mut RedundantScanPlan,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if depth < MAX_CACHE_SCAN_DEPTH {
                walk_managed_dir(
                    &child,
                    canon_data_dir,
                    canon_root,
                    depth + 1,
                    kind,
                    refs,
                    now,
                    min_age,
                    plan,
                );
            }
            continue;
        }
        if !meta.is_file() || is_protected_filename(&child) {
            continue;
        }
        let Ok(canon_file) = fs::canonicalize(&child) else {
            continue;
        };
        if !canon_file.starts_with(canon_root) || !canon_file.starts_with(canon_data_dir) {
            continue;
        }

        let (_, abs_key) = normalize_fs_path_for_dedup(&canon_file);
        if refs.source_abs_keys.contains(&abs_key) {
            continue;
        }

        let rel_key = canon_file
            .strip_prefix(canon_data_dir)
            .ok()
            .and_then(|rel| normalize_managed_rel_key(&rel.to_string_lossy()))
            .map(|k| case_fold_rel_key(&k));

        let is_active = match kind {
            RedundantTargetKind::OrphanCover => refs.is_active_cover(rel_key.as_deref(), &abs_key),
            RedundantTargetKind::RedundantCache => {
                refs.is_active_cache(rel_key.as_deref(), &abs_key)
            }
        };
        if is_active {
            continue;
        }

        if !is_file_old_enough(&meta, now, min_age) {
            plan.skipped_recent_count += 1;
            continue;
        }

        plan.targets.push(RedundantTarget {
            kind,
            path: child,
            size_bytes: meta.len(),
        });
    }
}

fn normalize_managed_rel_key(raw: &str) -> Option<String> {
    let replaced = raw.trim().replace('\\', "/");
    if replaced.is_empty() || replaced.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for comp in Path::new(&replaced).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_str()?.trim();
                if !s.is_empty() {
                    parts.push(s.to_string());
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn case_fold_rel_key(rel: &str) -> String {
    #[cfg(windows)]
    {
        rel.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        rel.to_string()
    }
}

fn is_protected_filename(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    let lower = name.to_ascii_lowercase();
    lower.starts_with("quietread.db")
        || lower == "pre-sync-backup.db"
        || lower == "webdav-sync-cache.json"
        || lower == crate::system::secret::SANDBOX_KEY_FILE_NAME
}

fn is_file_old_enough(meta: &fs::Metadata, now: SystemTime, min_age: Duration) -> bool {
    if min_age.is_zero() {
        return true;
    }
    let Ok(modified) = meta.modified() else {
        return false;
    };
    match now.duration_since(modified) {
        Ok(age) => age >= min_age,
        Err(_) => false,
    }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += dir_size(&p);
        } else if let Ok(meta) = entry.metadata() {
            total += meta.len();
        }
    }
    total
}
