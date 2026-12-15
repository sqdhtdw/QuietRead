pub mod commands;
pub mod db;
pub mod engine;
pub mod error;
pub mod models;
pub mod protocol;
pub mod provider;
pub mod state;
pub mod system;

#[cfg(test)]
mod tests;

use crate::db::{settings_repo, DbManager};
use crate::state::AppState;
#[cfg(target_os = "windows")]
use crate::system::webdav;
use crate::system::{opacity, secret, shortcut, startup_log, tray};
#[cfg(any(target_os = "windows", target_os = "ios"))]
use crate::system::single_instance;
use std::sync::Arc;
#[cfg(target_os = "windows")]
use std::time::Duration;
#[cfg(target_os = "windows")]
use tauri::WindowEvent;
use tauri::{Manager, RunEvent};

#[cfg(target_os = "windows")]
const MAIN_SHOW_FALLBACK_DELAY: Duration = Duration::from_secs(4);
#[cfg(target_os = "windows")]
const EXIT_WEBDAV_SYNC_TIMEOUT: Duration = Duration::from_secs(4);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    startup_log::install_panic_hook();
    let mut builder = tauri::Builder::default();

    #[cfg(target_os = "windows")]
    {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
                single_instance::handle_second_instance(app, args, cwd);
            }))
            .plugin(tauri_plugin_updater::Builder::new().build())
            .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }

    builder = builder
        .plugin(tauri_plugin_dialog::init())
        .register_uri_scheme_protocol("quietread", |ctx, request| {
            protocol::handle_quietread_protocol(ctx.app_handle(), request)
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir().map_err(|err| {
                startup_log::log_error("setup.app_data_dir", &format!("解析应用数据目录失败：{err}"));
                err
            })?;
            startup_log::set_data_dir(data_dir.clone());
            secret::set_data_dir(data_dir.clone());

            if let Err(err) = std::fs::create_dir_all(&data_dir) {
                startup_log::log_error(
                    "setup.create_data_dir",
                    &format!("创建应用数据目录失败（{}）：{err}", data_dir.display()),
                );
                return Err(Box::new(err));
            }

            let db_path = data_dir.join("quietread.db");
            let db = DbManager::open(db_path.clone()).map_err(|err| {
                startup_log::log_error(
                    "setup.open_db",
                    &format!("打开或迁移数据库失败（{}）：{err}", db_path.display()),
                );
                Box::new(err) as Box<dyn std::error::Error>
            })?;

            #[cfg(target_os = "windows")]
            let initial_files = single_instance::extract_book_paths(std::env::args_os().skip(1));
            #[cfg(not(target_os = "windows"))]
            let initial_files = Vec::new();

            let initial_settings = match settings_repo::get_app_settings(&db) {
                Ok(settings) => settings,
                Err(err) => {
                    startup_log::log_warn(
                        "setup.load_settings",
                        &format!("读取初始设置失败，已回退默认配置：{err}"),
                    );
                    Default::default()
                }
            };

            let state = AppState::new(data_dir.clone(), db, initial_files);
            if initial_settings.watch_folder_enabled {
                if let Err(err) = state.watch_folder.reconfigure(
                    app.handle().clone(),
                    Arc::clone(&state.db),
                    data_dir,
                    true,
                    &initial_settings.watch_folder_path,
                ) {
                    startup_log::log_warn(
                        "setup.watch_folder",
                        &format!("初始化监听目录失败，已跳过：{err}"),
                    );
                }
            }
            app.manage(state);

            if let Err(err) = tray::setup_tray(app.handle()) {
                startup_log::log_warn(
                    "setup.tray",
                    &format!("初始化系统托盘失败，已降级继续启动：{err}"),
                );
            }

            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                if initial_settings.always_on_top {
                    if let Err(err) = window.set_always_on_top(true) {
                        startup_log::log_warn(
                            "setup.always_on_top",
                            &format!("恢复窗口置顶状态失败：{err}"),
                        );
                    }
                }
                if initial_settings.window_opacity < opacity::FULL_OPACITY_THRESHOLD {
                    if let Err(err) =
                        opacity::apply_window_opacity(&window, initial_settings.window_opacity)
                    {
                        startup_log::log_warn(
                            "setup.window_opacity",
                            &format!("恢复窗口不透明度失败：{err}"),
                        );
                    }
                }

                // 若前端在限定时间内未能调用 show()（例如脚本加载或初始化异常），强制展示窗口以呈现诊断页
                #[cfg(target_os = "windows")]
                {
                    let fallback_handle = app.handle().clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(MAIN_SHOW_FALLBACK_DELAY);
                        if startup_log::is_main_window_shown() {
                            return;
                        }
                        if let Some(main_win) = fallback_handle.get_webview_window("main") {
                            if matches!(main_win.is_visible(), Ok(false)) {
                                startup_log::log_warn(
                                    "setup.show_fallback",
                                    "主窗口在 4 秒内未由前端主动显示，已执行兜底显示以便呈现启动诊断页",
                                );
                                startup_log::mark_main_window_shown();
                                let _ = main_win.show();
                            }
                        }
                    });
                }
            } else {
                startup_log::log_error("setup.main_window", "未找到 label 为 main 的主窗口实例");
            }

            if initial_settings.boss_key_enabled {
                if let Err(err) = shortcut::configure_boss_key(
                    app.handle(),
                    true,
                    &initial_settings.boss_key_shortcut,
                ) {
                    startup_log::log_warn(
                        "setup.boss_key",
                        &format!("注册初始全局老板键失败：{err}"),
                    );
                }
            }
            Ok(())
        });

    #[cfg(target_os = "windows")]
    {
        builder = builder.on_window_event(|window, event| {
            if window.label() == "main" {
                match event {
                    WindowEvent::Focused(true) => {
                        startup_log::mark_main_window_shown();
                    }
                    WindowEvent::Resized(size) => {
                        if let (Some(state), Some(webview_win)) = (
                            window.try_state::<AppState>(),
                            window.app_handle().get_webview_window("main"),
                        ) {
                            state
                                .mini_window
                                .on_window_resized(webview_win, Arc::clone(&state.db), *size);
                        }
                    }
                    WindowEvent::CloseRequested { api, .. } => {
                        startup_log::mark_main_window_shown();
                        let Some(state) = window.try_state::<AppState>() else {
                            return;
                        };
                        let settings = settings_repo::get_app_settings(&state.db).ok();
                        let to_tray = settings
                            .as_ref()
                            .map(|s| s.close_behavior == "tray")
                            .unwrap_or(false);
                        let webdav_ready = settings
                            .as_ref()
                            .is_some_and(webdav::is_auto_sync_ready);

                        if to_tray {
                            api.prevent_close();
                            let _ = window.hide();
                            if webdav_ready {
                                let app_handle = window.app_handle().clone();
                                let db = Arc::clone(&state.db);
                                let data_dir = state.data_dir.clone();
                                let lock = state.webdav.lock();
                                tauri::async_runtime::spawn(async move {
                                    tokio::time::sleep(Duration::from_millis(300)).await;
                                    let _ = webdav::run_sync(
                                        Some(&app_handle),
                                        db,
                                        data_dir,
                                        lock,
                                        true,
                                    )
                                    .await;
                                });
                            }
                        } else if webdav_ready && !state.webdav.is_exit_sync_done() {
                            api.prevent_close();
                            if state.webdav.try_begin_exit_sync() {
                                let app_handle = window.app_handle().clone();
                                let db = Arc::clone(&state.db);
                                let data_dir = state.data_dir.clone();
                                let lock = state.webdav.lock();
                                tauri::async_runtime::spawn(async move {
                                    // 留出极短防抖窗口，确保前端失焦/退出前的最后进度写入落盘
                                    tokio::time::sleep(Duration::from_millis(180)).await;
                                    let _ = tokio::time::timeout(
                                        EXIT_WEBDAV_SYNC_TIMEOUT,
                                        webdav::run_sync(None, db, data_dir, lock, true),
                                    )
                                    .await;
                                    if let Some(st) = app_handle.try_state::<AppState>() {
                                        st.webdav.mark_exit_sync_done();
                                    }
                                    if let Some(main_win) = app_handle.get_webview_window("main") {
                                        let _ = main_win.close();
                                    } else {
                                        app_handle.exit(0);
                                    }
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    let build_result = builder
        .invoke_handler(tauri::generate_handler![
            // 书籍与导入管理
            commands::books::import_books,
            commands::books::import_or_update_book,
            commands::books::get_books,
            commands::books::get_book_status_counts,
            commands::books::list_shelf_groups,
            commands::books::create_shelf_group,
            commands::books::rename_shelf_group,
            commands::books::reorder_shelf_groups,
            commands::books::delete_shelf_group,
            commands::books::set_books_group,
            commands::books::batch_update_books_status,
            commands::books::batch_delete_books,
            commands::books::set_book_cover,
            commands::books::clear_book_cover,
            commands::books::get_book_detail,
            commands::books::update_book_meta,
            commands::books::toggle_book_pin,
            commands::books::delete_book,
            commands::books::reparse_book,
            commands::books::get_pending_open_files,
            commands::books::reveal_book_in_explorer,
            // 分类标签管理
            commands::tags::list_tags,
            commands::tags::create_tag,
            commands::tags::rename_tag,
            commands::tags::delete_tag,
            commands::tags::set_book_tags,
            // 章节、进度、书签与检索
            commands::reader::get_chapters,
            commands::reader::get_chapter_content,
            commands::reader::resolve_epub_href,
            commands::reader::get_reading_progress,
            commands::reader::save_reading_progress,
            commands::reader::list_bookmarks,
            commands::reader::create_bookmark,
            commands::reader::update_bookmark_note,
            commands::reader::delete_bookmark,
            commands::reader::list_book_highlights,
            commands::reader::create_book_highlight,
            commands::reader::update_book_highlight,
            commands::reader::delete_book_highlight,
            commands::reader::search_book,
            commands::reader::cancel_book_search,
            commands::reader::record_reading_heartbeat,
            commands::reader::get_reading_stats,
            // 广告净化规则
            commands::purify::list_purify_rules,
            commands::purify::save_purify_rule,
            commands::purify::toggle_purify_rule,
            commands::purify::delete_purify_rule,
            commands::purify::test_purify_rule,
            commands::purify::apply_purify_rules_to_book,
            // 配置与系统集成
            commands::system::get_app_settings,
            commands::system::update_app_settings,
            commands::system::reset_reader_settings,
            commands::system::list_system_fonts,
            commands::system::set_window_opacity,
            commands::system::set_mini_window_mode,
            commands::system::set_mini_window_fade_state,
            commands::system::set_boss_key,
            commands::system::get_app_info,
            commands::system::scan_redundant_cache,
            commands::system::clean_redundant_cache,
            commands::system::open_data_dir,
            commands::system::export_backup,
            commands::system::import_backup,
            commands::system::restart_app,
            // 监听目录与外部书籍来源桥接
            commands::provider::scan_watch_folder,
            commands::provider::provider_list,
            commands::provider::provider_check_status,
            commands::provider::provider_search_books,
            commands::provider::provider_get_book_preview,
            commands::provider::provider_start_download,
            commands::provider::provider_cancel_download,
            commands::provider::provider_list_jobs,
            // 多引擎语音合成
            commands::tts::tts_list_edge_voices,
            commands::tts::tts_synthesize,
            // AI 阅读小助手
            commands::ai::list_book_ai_messages,
            commands::ai::clear_book_ai_messages,
            commands::ai::ai_chat_stream,
            commands::ai::ai_cancel_stream,
            commands::ai::test_ai_connection,
            commands::ai::get_book_ai_recap,
            commands::ai::save_book_ai_recap,
            commands::ai::generate_book_ai_recap,
            // WebDAV 轻量云同步
            commands::webdav::test_webdav_connection,
            commands::webdav::sync_webdav_now,
        ])
        .build(tauri::generate_context!());

    let app = match build_result {
        Ok(app) => app,
        Err(err) => {
            startup_log::log_error("tauri.build", &format!("构建 Tauri 应用失败：{err}"));
            eprintln!("[QuietRead] 构建应用失败：{err}");
            std::process::exit(1);
        }
    };

    app.run(|app_handle, event| match event {
        RunEvent::Exit => {
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.shutdown_background_services();
            }
        }
        #[cfg(target_os = "ios")]
        RunEvent::Opened { urls } => {
            single_instance::handle_opened_urls(app_handle, urls);
        }
        _ => {}
    });
}
