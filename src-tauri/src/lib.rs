pub mod commands;
pub mod db;
pub mod engine;
pub mod error;
pub mod models;
pub mod protocol;
pub mod state;
pub mod system;

#[cfg(test)]
mod tests;

use crate::db::{settings_repo, DbManager};
use crate::state::AppState;
use crate::system::{opacity, shortcut, single_instance, tray};
use tauri::{Manager, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
                single_instance::handle_second_instance(app, args);
            }))
            .plugin(tauri_plugin_updater::Builder::new().build());
    }

    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .register_uri_scheme_protocol("quietread", |ctx, request| {
            protocol::handle_quietread_protocol(ctx.app_handle(), request)
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("quietread.db");
            let db = DbManager::open(db_path)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;

            let initial_files =
                single_instance::extract_book_paths(std::env::args_os().skip(1));
            let initial_settings = settings_repo::get_app_settings(&db).unwrap_or_default();

            app.manage(AppState::new(data_dir, db, initial_files));
            tray::setup_tray(app.handle())?;

            if let Some(window) = app.get_webview_window("main") {
                if initial_settings.always_on_top {
                    let _ = window.set_always_on_top(true);
                }
                if initial_settings.window_opacity < opacity::FULL_OPACITY_THRESHOLD {
                    let _ = opacity::apply_window_opacity(&window, initial_settings.window_opacity);
                }
            }
            if initial_settings.boss_key_enabled {
                let _ = shortcut::configure_boss_key(
                    app.handle(),
                    true,
                    &initial_settings.boss_key_shortcut,
                );
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let state = window.state::<AppState>();
                    let to_tray = settings_repo::get_app_settings(&state.db)
                        .map(|s| s.close_behavior == "tray")
                        .unwrap_or(false);
                    if to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            // 书籍与导入管理
            commands::books::import_books,
            commands::books::get_books,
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
            commands::reader::search_book,
            commands::reader::cancel_book_search,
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
            commands::system::set_boss_key,
            commands::system::get_app_info,
            commands::system::export_backup,
            commands::system::import_backup,
            commands::system::restart_app,
        ])
        .run(tauri::generate_context!())
        .expect("error while running QuietRead");
}
