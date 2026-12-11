use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const APP_IDENTIFIER: &str = "com.quietread.app";
const LOG_DIR_NAME: &str = "logs";
const LOG_FILE_NAME: &str = "startup.log";
const ROTATED_LOG_FILE_NAME: &str = "startup.log.1";
const MAX_LOG_BYTES: u64 = 512 * 1024;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
static LOG_LOCK: Mutex<()> = Mutex::new(());
static PANIC_HOOK_ONCE: Once = Once::new();
static MAIN_WINDOW_SHOWN: AtomicBool = AtomicBool::new(false);

/// 记录 Tauri 解析后的应用数据目录（Windows 默认为 %APPDATA%\com.quietread.app）
pub fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

/// 标记主窗口已展示或已由用户交互控制，避免启动兜底定时器误唤起
pub fn mark_main_window_shown() {
    MAIN_WINDOW_SHOWN.store(true, Ordering::Release);
}

pub fn is_main_window_shown() -> bool {
    MAIN_WINDOW_SHOWN.load(Ordering::Acquire)
}

pub fn resolve_log_path() -> PathBuf {
    let base_dir = if let Some(dir) = DATA_DIR.get() {
        dir.clone()
    } else if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        PathBuf::from(appdata).join(APP_IDENTIFIER)
    } else if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        PathBuf::from(local).join(APP_IDENTIFIER)
    } else {
        std::env::temp_dir().join(APP_IDENTIFIER)
    };
    base_dir.join(LOG_DIR_NAME).join(LOG_FILE_NAME)
}

pub fn log_warn(stage: &str, message: &str) {
    let path = resolve_log_path();
    append_log_to_path(&path, "WARN", stage, message, MAX_LOG_BYTES);
}

pub fn log_error(stage: &str, message: &str) {
    let path = resolve_log_path();
    append_log_to_path(&path, "ERROR", stage, message, MAX_LOG_BYTES);
}

/// 注册全局 panic hook，确保 release (panic = "abort" + windows_subsystem = "windows") 退出前落盘诊断信息
pub fn install_panic_hook() {
    PANIC_HOOK_ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let detail = format_panic_info(info);
            log_error("panic", &detail);
            previous(info);
        }));
    });
}

fn format_panic_info(info: &PanicHookInfo<'_>) -> String {
    let thread_name = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_string();
    let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    };
    let location = info
        .location()
        .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
        .unwrap_or_else(|| "unknown".to_string());
    format!("thread={thread_name} location={location} message={payload}")
}

pub(crate) fn append_log_to_path(
    path: &Path,
    level: &str,
    stage: &str,
    message: &str,
    max_bytes: u64,
) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }

    if max_bytes > 0 {
        if let Ok(meta) = fs::metadata(path) {
            if meta.len() >= max_bytes {
                let rotated = parent.join(ROTATED_LOG_FILE_NAME);
                let _ = fs::remove_file(&rotated);
                let _ = fs::rename(path, &rotated);
            }
        }
    }

    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let timestamp = format_utc_timestamp(SystemTime::now());
    let cleaned = message.replace(['\r', '\n'], " ");
    let _ = writeln!(file, "[{timestamp}] [{level}] [{stage}] {cleaned}");
}

fn format_utc_timestamp(now: SystemTime) -> String {
    let duration = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let total_secs = duration.as_secs();
    let millis = duration.subsec_millis();
    let days = (total_secs / 86_400) as i64;
    let day_secs = total_secs % 86_400;
    let hour = day_secs / 3_600;
    let minute = (day_secs % 3_600) / 60;
    let second = day_secs % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// 将 Unix 纪元（1970-01-01）以来的天数转换为公历 (年, 月, 日)
pub(crate) fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}
