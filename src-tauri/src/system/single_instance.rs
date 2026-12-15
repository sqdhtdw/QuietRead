use crate::engine::{is_supported_book_path, normalize_fs_path_for_dedup};
use crate::models::OpenFilesEvent;
use crate::state::AppState;
use crate::system::show_and_focus_main;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};
use url::Url;

/// 从命令行参数（已跳过 argv[0]）中提取存在的 .txt / .epub 文件路径
pub fn extract_book_paths<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    extract_book_paths_with_cwd(args, None)
}

/// 从命令行参数（已跳过 argv[0]）中提取存在的 .txt / .epub 文件路径，可选结合工作目录解析相对路径
pub fn extract_book_paths_with_cwd<I, S>(args: I, cwd: Option<&Path>) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut paths = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for raw in args {
        let os: OsString = raw.into();
        let Some(text) = os.to_str() else {
            continue;
        };
        let Some(candidate) = parse_arg_candidate_path(text, cwd) else {
            continue;
        };
        if is_supported_book_path(&candidate) {
            let (display, key) = normalize_fs_path_for_dedup(&candidate);
            if seen.insert(key) {
                paths.push(display);
            }
        }
    }
    paths
}

fn parse_arg_candidate_path(raw: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }

    let path = if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("file://") {
        Url::parse(trimmed).ok()?.to_file_path().ok()?
    } else {
        PathBuf::from(trimmed)
    };

    if path.is_relative() {
        if let Some(base) = cwd.filter(|p| !p.as_os_str().is_empty()) {
            return Some(base.join(path));
        }
    }
    Some(path)
}

pub fn handle_second_instance(app: &AppHandle, args: Vec<String>, cwd: String) {
    show_and_focus_main(app);
    let cwd_trimmed = cwd.trim();
    let cwd_path = if cwd_trimmed.is_empty() {
        None
    } else {
        Some(Path::new(cwd_trimmed))
    };
    let paths = extract_book_paths_with_cwd(args.into_iter().skip(1), cwd_path);
    if paths.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        state.push_pending_files(paths.clone());
    }
    let _ = app.emit_to("main", "app://open-files", OpenFilesEvent { paths });
}
