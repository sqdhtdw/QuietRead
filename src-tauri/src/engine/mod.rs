pub mod chapter_splitter;
pub mod converter;
pub mod cover;
pub mod encoding;
pub mod epub;
pub mod html_sanitizer;
pub mod purifier;
pub mod search;
pub mod txt;

use crate::db::books_repo::{self, BookContentUpdate};
use crate::db::{purify_repo, replace_file, settings_repo, DbManager};
use crate::engine::encoding::compute_file_sha256;
use crate::engine::epub::parse_epub_package;
use crate::engine::purifier::TextPurifier;
use crate::engine::txt::{infer_title_and_author, normalize_txt_to_cache};
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, BookRecord, ImportItemResult, NewBookRecord, ReparseResult};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_IMPORT_DIR_DEPTH: usize = 5;

#[derive(Debug, Clone, Default)]
pub struct ImportOrUpdateOptions<'a> {
    pub external_source_key: Option<&'a str>,
    pub match_by_source_path: bool,
    /// 若实际读取的是临时下载文件，可通过该字段指定要持久化记录的 source_path（空串表示覆盖时保留原值）
    pub source_path_override: Option<&'a str>,
}

pub fn is_supported_book_path(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("txt") || e.eq_ignore_ascii_case("epub"))
            .unwrap_or(false)
}

pub(crate) fn strip_win_verbatim_prefix(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

pub(crate) fn normalize_fs_path_for_dedup(path: &Path) -> (String, String) {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let display = strip_win_verbatim_prefix(&resolved.to_string_lossy());
    #[cfg(windows)]
    let key = display.to_lowercase();
    #[cfg(not(windows))]
    let key = display.clone();
    (display, key)
}

/// 展开导入路径列表：支持 .txt/.epub 文件与文件夹（递归扫描最多 MAX_IMPORT_DIR_DEPTH 层子目录，跳过目录符号链接并去重）
pub fn expand_import_paths(raw_paths: &[String]) -> Vec<String> {
    let mut expanded = Vec::new();
    let mut seen_files: HashSet<String> = HashSet::new();
    let mut seen_dirs: HashSet<String> = HashSet::new();

    for raw in raw_paths {
        let trimmed = raw.trim().trim_matches('"').trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = Path::new(trimmed);
        let Ok(sym_meta) = fs::symlink_metadata(path) else {
            continue;
        };
        if path.is_file() {
            if is_supported_book_path(path) {
                let (display, key) = normalize_fs_path_for_dedup(path);
                if seen_files.insert(key) {
                    expanded.push(display);
                }
            }
        } else if !sym_meta.file_type().is_symlink() && sym_meta.is_dir() {
            collect_books_in_dir(
                path,
                0,
                MAX_IMPORT_DIR_DEPTH,
                &mut seen_dirs,
                &mut seen_files,
                &mut expanded,
            );
        }
    }

    expanded
}

fn collect_books_in_dir(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    seen_dirs: &mut HashSet<String>,
    seen_files: &mut HashSet<String>,
    out: &mut Vec<String>,
) {
    let (_, dir_key) = normalize_fs_path_for_dedup(dir);
    if !seen_dirs.insert(dir_key) {
        return;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut child_paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    child_paths.sort();

    for child in child_paths {
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            if is_supported_book_path(&child) {
                let (display, key) = normalize_fs_path_for_dedup(&child);
                if seen_files.insert(key) {
                    out.push(display);
                }
            }
        } else if meta.is_dir() && depth < max_depth {
            collect_books_in_dir(&child, depth + 1, max_depth, seen_dirs, seen_files, out);
        }
    }
}

/// 分配满足 24 位小写 hex 约束且不与既有 books.id 冲突的新主键
fn allocate_unique_book_id(db: &DbManager, file_hash: &str) -> AppResult<String> {
    let primary: String = file_hash.chars().take(24).collect();
    if books_repo::get_book_record(db, &primary).is_err() {
        return Ok(primary);
    }
    for attempt in 1u32..=100 {
        let mut hasher = Sha256::new();
        hasher.update(format!("{file_hash}:{attempt}").as_bytes());
        let digest = format!("{:x}", hasher.finalize());
        let candidate: String = digest.chars().take(24).collect();
        if books_repo::get_book_record(db, &candidate).is_err() {
            return Ok(candidate);
        }
    }
    Err(AppError::Internal("无法为新书生成唯一标识".to_string()))
}

/// 导入单本 TXT 或 EPUB 书籍（支持 SHA-256 防重与失败清理）
pub fn import_single_book<FStage>(
    db: &DbManager,
    data_dir: &Path,
    source_path_str: &str,
    on_stage: FStage,
) -> ImportItemResult
where
    FStage: FnMut(&str),
{
    import_or_update_book(
        db,
        data_dir,
        source_path_str,
        ImportOrUpdateOptions::default(),
        on_stage,
    )
}

/// 导入新书或在命中既有记录时执行同书覆盖追更（保留 book_id、进度、书签、标签、置顶、元信息与既有封面）
pub fn import_or_update_book<FStage>(
    db: &DbManager,
    data_dir: &Path,
    source_path_str: &str,
    options: ImportOrUpdateOptions<'_>,
    mut on_stage: FStage,
) -> ImportItemResult
where
    FStage: FnMut(&str),
{
    match import_or_update_book_inner(db, data_dir, source_path_str, options, &mut on_stage) {
        Ok(res) => res,
        Err(err) => ImportItemResult {
            source_path: source_path_str.to_string(),
            status: "failed".to_string(),
            book: None,
            error: Some(err.to_string()),
        },
    }
}

fn import_or_update_book_inner<FStage>(
    db: &DbManager,
    data_dir: &Path,
    source_path_str: &str,
    options: ImportOrUpdateOptions<'_>,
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

    let ext_key = options
        .external_source_key
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let match_path = options.source_path_override.unwrap_or(source_path_str);

    on_stage("hashing");
    let (file_hash, file_size) = compute_file_sha256(src_path)?;

    let mut matched: Option<BookRecord> = match ext_key {
        Some(key) => books_repo::find_book_record_by_external_source_key(db, key)?,
        None => None,
    };
    if matched.is_none() && options.match_by_source_path {
        matched = books_repo::find_book_record_by_source_path(db, match_path)?;
    }

    if let Some(existing) = matched {
        return overwrite_existing_book(
            db,
            data_dir,
            src_path,
            source_path_str,
            &ext,
            &file_hash,
            file_size,
            ext_key,
            options.source_path_override,
            &existing,
            on_stage,
        );
    }

    if let Some(existing) = books_repo::find_book_by_hash(db, &file_hash)? {
        let summary = match ext_key {
            Some(key) if existing.external_source_key.is_none() => {
                books_repo::bind_external_source_key(db, &existing.id, key)?
            }
            _ => existing,
        };
        on_stage("done");
        return Ok(ImportItemResult {
            source_path: source_path_str.to_string(),
            status: "duplicate".to_string(),
            book: Some(summary),
            error: None,
        });
    }

    let book_id = allocate_unique_book_id(db, &file_hash)?;
    let (inferred_title, inferred_author) = infer_title_and_author(src_path);
    let stored_source_path = options.source_path_override.unwrap_or(source_path_str).to_string();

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
            source_path: stored_source_path,
            source_encoding: output.detected_encoding,
            cache_path: cache_rel,
            cover_path: None,
            file_size,
            total_chars: output.total_chars,
            total_chapters: output.chapters.len() as i64,
            external_source_key: ext_key.map(str::to_string),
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
            source_path: stored_source_path,
            source_encoding: "UTF-8".to_string(),
            cache_path: cache_rel,
            cover_path: parsed.cover_rel_path,
            file_size,
            total_chars: parsed.total_chars,
            total_chapters: parsed.chapters.len() as i64,
            external_source_key: ext_key.map(str::to_string),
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

#[allow(clippy::too_many_arguments)]
fn overwrite_existing_book<FStage>(
    db: &DbManager,
    data_dir: &Path,
    src_path: &Path,
    source_path_str: &str,
    ext: &str,
    file_hash: &str,
    file_size: i64,
    ext_key: Option<&str>,
    source_path_override: Option<&str>,
    existing: &BookRecord,
    on_stage: &mut FStage,
) -> AppResult<ImportItemResult>
where
    FStage: FnMut(&str),
{
    if existing.file_hash == file_hash {
        let summary = match ext_key {
            Some(key) if existing.external_source_key.is_none() => {
                books_repo::bind_external_source_key(db, &existing.id, key)?
            }
            _ => books_repo::get_book_summary(db, &existing.id)?,
        };
        on_stage("done");
        return Ok(ImportItemResult {
            source_path: source_path_str.to_string(),
            status: "up_to_date".to_string(),
            book: Some(summary),
            error: None,
        });
    }

    // 避免新文件内容与书架中另一本不同主键的书籍哈希冲突
    if let Some(other) = books_repo::find_book_by_hash(db, file_hash)? {
        if other.id != existing.id {
            on_stage("done");
            return Ok(ImportItemResult {
                source_path: source_path_str.to_string(),
                status: "duplicate".to_string(),
                book: Some(other),
                error: Some("书架中已存在内容完全相同的另一本书籍".to_string()),
            });
        }
    }

    let book_id = existing.id.as_str();
    let stamp = now_millis();
    let has_existing_cover = existing
        .cover_path
        .as_deref()
        .map(|rel| !rel.trim().is_empty() && data_dir.join(rel).is_file())
        .unwrap_or(false);

    let (target_rel, staging_abs, source_encoding, total_chars, chapters, new_cover_rel, extracted_cover) =
        if ext == "txt" {
            on_stage("normalizing");
            let rules = purify_repo::list_active_rules(db, Some(book_id))?;
            let purifier = TextPurifier::compile(&rules)?;
            let settings = settings_repo::get_app_settings(db)?;
            let txt_dir = data_dir.join("cache").join("txt");
            fs::create_dir_all(&txt_dir)?;
            let staging_abs = txt_dir.join(format!("{book_id}.{stamp}.staging.utf8.txt"));

            on_stage("indexing");
            let output = match normalize_txt_to_cache(
                src_path,
                &staging_abs,
                &purifier,
                settings.fix_line_breaks,
                existing.chapter_rule_override.as_deref(),
            ) {
                Ok(out) => out,
                Err(err) => {
                    let _ = fs::remove_file(&staging_abs);
                    return Err(err);
                }
            };
            (
                format!("cache/txt/{book_id}.utf8.txt"),
                staging_abs,
                output.detected_encoding,
                output.total_chars,
                output.chapters,
                existing.cover_path.clone(),
                None,
            )
        } else {
            on_stage("normalizing");
            let epub_dir = data_dir.join("cache").join("epub");
            let covers_dir = data_dir.join("covers");
            fs::create_dir_all(&epub_dir)?;
            let staging_abs = epub_dir.join(format!("{book_id}.{stamp}.staging.epub"));
            if let Err(err) = fs::copy(src_path, &staging_abs) {
                let _ = fs::remove_file(&staging_abs);
                return Err(err.into());
            }

            on_stage("indexing");
            let extract_cover = !has_existing_cover;
            let parsed =
                match parse_epub_package(&staging_abs, &covers_dir, book_id, &existing.title, extract_cover) {
                    Ok(p) => p,
                    Err(err) => {
                        let _ = fs::remove_file(&staging_abs);
                        return Err(err);
                    }
                };
            let added_cover = if extract_cover {
                parsed.cover_rel_path.clone()
            } else {
                None
            };
            let cover_to_keep = if has_existing_cover {
                existing.cover_path.clone()
            } else {
                parsed.cover_rel_path.or_else(|| existing.cover_path.clone())
            };
            (
                format!("cache/epub/{book_id}.epub"),
                staging_abs,
                "UTF-8".to_string(),
                parsed.total_chars,
                parsed.chapters,
                cover_to_keep,
                added_cover,
            )
        };

    let target_abs = data_dir.join(&target_rel);
    let backup_abs = if target_abs.is_file() {
        let bak = target_abs.with_extension(format!("{stamp}.bak"));
        fs::copy(&target_abs, &bak)?;
        Some(bak)
    } else {
        None
    };

    if let Err(err) = replace_file(&staging_abs, &target_abs) {
        let _ = fs::remove_file(&staging_abs);
        if let Some(bak) = backup_abs {
            let _ = fs::remove_file(bak);
        }
        if let Some(cov) = extracted_cover {
            let _ = fs::remove_file(data_dir.join(cov));
        }
        return Err(err.into());
    }

    let effective_source_path = match source_path_override {
        Some(ov) if !ov.trim().is_empty() => ov,
        Some(_) => existing.source_path.as_str(),
        None => source_path_str,
    };
    let effective_ext_key = ext_key.or(existing.external_source_key.as_deref());

    let update = BookContentUpdate {
        book_id,
        format: ext,
        file_hash,
        source_path: effective_source_path,
        source_encoding: &source_encoding,
        cache_path: &target_rel,
        cover_path: new_cover_rel.as_deref(),
        file_size,
        total_chars,
        external_source_key: effective_ext_key,
    };

    let summary = match books_repo::replace_book_after_content_update(db, &update, &chapters) {
        Ok(s) => s,
        Err(err) => {
            if let Some(bak) = backup_abs {
                let _ = replace_file(&bak, &target_abs);
            } else {
                let _ = fs::remove_file(&target_abs);
            }
            if let Some(cov) = extracted_cover {
                let _ = fs::remove_file(data_dir.join(cov));
            }
            return Err(err);
        }
    };

    if let Some(bak) = backup_abs {
        let _ = fs::remove_file(bak);
    }
    if existing.cache_path != target_rel {
        let old_cache_abs = data_dir.join(&existing.cache_path);
        if old_cache_abs.is_file() {
            let _ = fs::remove_file(old_cache_abs);
        }
    }

    on_stage("done");
    Ok(ImportItemResult {
        source_path: source_path_str.to_string(),
        status: "updated".to_string(),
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
            return Err(AppError::NotFound(
                "本地 EPUB 缓存不存在，无法重新解析".to_string(),
            ));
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
    delete_book_with_options(db, data_dir, book_id, true)
}

/// 删除书籍数据库记录，并按需清理应用专属缓存与封面文件（永不触碰用户原始源文件）
pub fn delete_book_with_options(
    db: &DbManager,
    data_dir: &Path,
    book_id: &str,
    delete_local_cache: bool,
) -> AppResult<()> {
    let record = books_repo::delete_book_record(db, book_id)?;
    if delete_local_cache {
        cleanup_managed_book_assets(data_dir, &record);
    }
    Ok(())
}

/// 批量移除书架书籍（可选同时清理本地缓存与受管封面文件）
pub fn batch_delete_books(
    db: &DbManager,
    data_dir: &Path,
    book_ids: &[String],
    delete_local_cache: bool,
) -> AppResult<usize> {
    let mut removed = 0usize;
    for id in book_ids {
        match books_repo::delete_book_record(db, id) {
            Ok(record) => {
                if delete_local_cache {
                    cleanup_managed_book_assets(data_dir, &record);
                }
                removed += 1;
            }
            Err(AppError::NotFound(_)) => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(removed)
}

fn cleanup_managed_book_assets(data_dir: &Path, record: &BookRecord) {
    let cache_rel = record.cache_path.trim();
    if cache_rel.starts_with("cache/") && !cache_rel.contains("..") && !cache_rel.contains('\\') {
        let cache_abs = data_dir.join(cache_rel);
        if cache_abs.is_file() {
            let _ = fs::remove_file(cache_abs);
        }
    }
    if let Some(cover_rel) = record.cover_path.as_deref() {
        cover::remove_managed_cover_file(data_dir, cover_rel);
    }
}
