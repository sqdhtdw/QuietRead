use crate::engine::is_supported_book_path;
use crate::models::OpenFilesEvent;
use crate::state::AppState;
use crate::system::show_and_focus_main;
use std::ffi::OsString;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager};

/// 从命令行参数（已跳过 argv[0]）中提取存在的 .txt / .epub 文件路径
pub fn extract_book_paths<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut paths = Vec::new();
    for raw in args {
        let os: OsString = raw.into();
        let Some(text) = os.to_str() else {
            continue;
        };
        if text.starts_with('-') {
            continue;
        }
        let path = PathBuf::from(text);
        if is_supported_book_path(&path) {
            let resolved = path.canonicalize().unwrap_or(path);
            let normalized = strip_win_verbatim_prefix(&resolved.to_string_lossy());
            if !paths.contains(&normalized) {
                paths.push(normalized);
            }
        }
    }
    paths
}

fn strip_win_verbatim_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

pub fn handle_second_instance(app: &AppHandle, args: Vec<String>) {
    show_and_focus_main(app);
    let paths = extract_book_paths(args.into_iter().skip(1));
    if paths.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<AppState>() {
        state.push_pending_files(paths.clone());
    }
    let _ = app.emit_to("main", "app://open-files", OpenFilesEvent { paths });
}
