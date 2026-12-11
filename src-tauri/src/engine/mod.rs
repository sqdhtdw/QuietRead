pub mod chapter_splitter;
pub mod converter;
pub mod encoding;
pub mod epub;
pub mod html_sanitizer;
pub mod purifier;
pub mod search;
pub mod txt;

use crate::db::{books_repo, purify_repo, replace_file, settings_repo, DbManager};
use crate::engine::encoding::compute_file_sha256;
use crate::engine::epub::parse_epub_package;
use crate::engine::purifier::TextPurifier;
use crate::engine::txt::{infer_title_and_author, normalize_txt_to_cache};
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, ImportItemResult, NewBookRecord, ReparseResult};
use std::fs;
use std::path::Path;

pub fn is_supported_book_path(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("txt") || e.eq_ignore_ascii_case("epub"))
            .unwrap_or(false)
}

/// 导入单本 TXT 或 EPUB 书籍（支持 SHA-256 防重与失败清理）
pub fn import_single_book<FStage>(
    db: &DbManager,
    data_dir: &Path,
    source_path_str: &str,
    mut on_stage: FStage,
) -> ImportItemResult
where
    FStage: FnMut(&str),
{
    match import_single_book_inner(db, data_dir, source_path_str, &mut on_stage) {
        Ok(res) => res,
        Err(err) => ImportItemResult {
            source_path: source_path_str.to_string(),
            status: "failed".to_string(),
            book: None,
            error: Some(err.to_string()),
        },
    }
}

fn import_single_book_inner<FStage>(
    db: &DbManager,
    data_dir: &Path,
    source_path_str: &str,
    on_stage: &mut FStage,
) -> AppResult<ImportItemResult>
where
    FStage: FnMut(&str),
{
    let src_path = Path::new(source_path_str);
    if !src_path.is_file() {
        return Err(AppError::NotFound(format!(
            "文件不存在：{source_path_str}"
        )));
    }
    let ext = src_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "txt" && ext != "epub" {
        return Err(AppError::UnsupportedFormat(
            "仅支持导入 .txt 与 .epub 格式书籍".to_string(),
        ));
    }

    on_stage("hashing");
    let (file_hash, file_size) = compute_file_sha256(src_path)?;
    if let Some(existing) = books_repo::find_book_by_hash(db, &file_hash)? {
        on_stage("done");
        return Ok(ImportItemResult {
            source_path: source_path_str.to_string(),
            status: "duplicate".to_string(),
            book: Some(existing),
            error: None,
        });
    }

    let book_id = file_hash[..24].to_string();
    let (inferred_title, inferred_author) = infer_title_and_author(src_path);

    let (new_book, chapters, cleanup_paths) = if ext == "txt" {
        on_stage("normalizing");
        let rules = purify_repo::list_active_rules(db, None)?;
        let purifier = TextPurifier::compile(&rules)?;
        let settings = settings_repo::get_app_settings(db)?;
        let cache_rel = format!("cache/txt/{book_id}.utf8.txt");
        let cache_abs = data_dir.join(&cache_rel);

        on_stage("indexing");
        let output = normalize_txt_to_cache(
            src_path,
            &cache_abs,
            &purifier,
            settings.fix_line_breaks,
            None,
        )?;
        let rec = NewBookRecord {
            id: book_id,
            title: inferred_title,
            author: inferred_author,
            description: String::new(),
            format: "txt".to_string(),
            file_hash,
            source_path: source_path_str.to_string(),
            source_encoding: output.detected_encoding,
            cache_path: cache_rel,
            cover_path: None,
            file_size,
            total_chars: output.total_chars,
            total_chapters: output.chapters.len() as i64,
        };
        (rec, output.chapters, vec![cache_abs])
    } else {
        on_stage("normalizing");
        let epub_dir = data_dir.join("cache").join("epub");
        let covers_dir = data_dir.join("covers");
        fs::create_dir_all(&epub_dir)?;
        let cache_rel = format!("cache/epub/{book_id}.epub");
        let cache_abs = data_dir.join(&cache_rel);
        let tmp_epub = epub_dir.join(format!("{book_id}.{}.epub.tmp", now_millis()));
        fs::copy(src_path, &tmp_epub)?;
        replace_file(&tmp_epub, &cache_abs)?;

        on_stage("indexing");
        let parsed = match parse_epub_package(&cache_abs, &covers_dir, &book_id, &inferred_title, true) {
            Ok(p) => p,
            Err(err) => {
                let _ = fs::remove_file(&cache_abs);
                return Err(err);
            }
        };
        let mut cleanup = vec![cache_abs];
        if let Some(cov_rel) = parsed.cover_rel_path.as_deref() {
            cleanup.push(data_dir.join(cov_rel));
        }
        let rec = NewBookRecord {
            id: book_id,
            title: parsed.title,
            author: if parsed.author.is_empty() {
                inferred_author
            } else {
                parsed.author
            },
            description: parsed.description,
            format: "epub".to_string(),
            file_hash,
            source_path: source_path_str.to_string(),
            source_encoding: "UTF-8".to_string(),
            cache_path: cache_rel,
            cover_path: parsed.cover_rel_path,
            file_size,
            total_chars: parsed.total_chars,
            total_chapters: parsed.chapters.len() as i64,
        };
        (rec, parsed.chapters, cleanup)
    };

    let summary = match books_repo::insert_book_with_chapters(db, &new_book, &chapters) {
        Ok(s) => s,
        Err(err) => {
            for p in cleanup_paths {
                let _ = fs::remove_file(p);
            }
            return Err(err);
        }
    };

    on_stage("done");
    Ok(ImportItemResult {
        source_path: source_path_str.to_string(),
        status: "imported".to_string(),
        book: Some(summary),
        error: None,
    })
}

/// 重新清洗缓存并重建章节索引（TXT 优先从原哈希未变的源文件重跑，否则基于现有 UTF-8 缓存重跑）
pub fn reparse_book(db: &DbManager, data_dir: &Path, book_id: &str) -> AppResult<ReparseResult> {
    let book = books_repo::get_book_record(db, book_id)?;
    let cache_abs = data_dir.join(&book.cache_path);

    if book.format == "txt" {
        let rules = purify_repo::list_active_rules(db, Some(book_id))?;
        let purifier = TextPurifier::compile(&rules)?;
        let settings = settings_repo::get_app_settings(db)?;
        let src_path = Path::new(&book.source_path);

        let can_use_source = src_path.is_file()
            && compute_file_sha256(src_path)
                .map(|(hash, _)| hash == book.file_hash)
                .unwrap_or(false);

        let (input_path, used_source_file, notice) = if can_use_source {
            (src_path, true, None)
        } else {
            if !cache_abs.is_file() {
                return Err(AppError::NotFound(
                    "源文件与本地缓存均不存在，无法重新解析".to_string(),
                ));
            }
            (
                cache_abs.as_path(),
                false,
                Some("源文件已不存在或内容已变化，已基于现有缓存重新清洗并重建索引".to_string()),
            )
        };

        let output = normalize_txt_to_cache(
            input_path,
            &cache_abs,
            &purifier,
            settings.fix_line_breaks,
            book.chapter_rule_override.as_deref(),
        )?;
        let encoding_to_save = if used_source_file {
            output.detected_encoding
        } else {
            book.source_encoding
        };
        let detail = books_repo::replace_book_chapters_after_reparse(
            db,
            book_id,
            &encoding_to_save,
            output.total_chars,
            &output.chapters,
        )?;
        Ok(ReparseResult {
            book: detail,
            used_source_file,
            notice,
        })
    } else {
        if !cache_abs.is_file() {
            return Err(AppError::NotFound("本地 EPUB 缓存不存在，无法重新解析".to_string()));
        }
        let covers_dir = data_dir.join("covers");
        let parsed = parse_epub_package(&cache_abs, &covers_dir, book_id, &book.title, false)?;
        let detail = books_repo::replace_book_chapters_after_reparse(
            db,
            book_id,
            "UTF-8",
            parsed.total_chars,
            &parsed.chapters,
        )?;
        Ok(ReparseResult {
            book: detail,
            used_source_file: false,
            notice: None,
        })
    }
}

/// 删除书籍数据库记录并清理对应缓存与封面文件
pub fn delete_book_and_assets(db: &DbManager, data_dir: &Path, book_id: &str) -> AppResult<()> {
    let record = books_repo::delete_book_record(db, book_id)?;
    let cache_abs = data_dir.join(&record.cache_path);
    if cache_abs.exists() {
        let _ = fs::remove_file(cache_abs);
    }
    if let Some(cover_rel) = record.cover_path {
        let cover_abs = data_dir.join(cover_rel);
        if cover_abs.exists() {
            let _ = fs::remove_file(cover_abs);
        }
    }
    Ok(())
}
