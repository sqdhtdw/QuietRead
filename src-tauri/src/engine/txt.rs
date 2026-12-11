use crate::db::replace_file;
use crate::engine::chapter_splitter::{compile_custom_chapter_regex, scan_utf8_file_chapters};
use crate::engine::converter::ZhConvertMode;
use crate::engine::encoding::stream_decode_lines;
use crate::engine::purifier::{append_merged_line, should_merge_broken_line, TextPurifier};
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, NewChapter};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub struct NormalizedTxtOutput {
    pub detected_encoding: String,
    pub chapters: Vec<NewChapter>,
    pub total_chars: i64,
}

/// 将任意常见编码 TXT 流式转码、规范化清洗并原子写入 UTF-8 缓存文件，随后生成章节字节索引
pub fn normalize_txt_to_cache(
    src_path: &Path,
    cache_path: &Path,
    purifier: &TextPurifier,
    fix_line_breaks: bool,
    custom_chapter_rule: Option<&str>,
) -> AppResult<NormalizedTxtOutput> {
    if let Some(parent) = cache_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let custom_re = compile_custom_chapter_regex(custom_chapter_rule)?;
    let mut src_file = File::open(src_path)?;

    let tmp_path = temp_cache_path(cache_path);
    let mut writer = BufWriter::with_capacity(256 * 1024, File::create(&tmp_path)?);
    let mut buffered_line: Option<String> = None;

    let decode_res = stream_decode_lines(&mut src_file, |event| match event {
        Some(raw_line) => {
            let Some(cleaned) = purifier.clean_txt_line(raw_line) else {
                return Ok(());
            };
            if fix_line_breaks {
                match buffered_line.as_mut() {
                    Some(prev) if should_merge_broken_line(prev, &cleaned, custom_re.as_ref()) => {
                        append_merged_line(prev, &cleaned);
                    }
                    Some(prev) => {
                        writer.write_all(prev.as_bytes())?;
                        writer.write_all(b"\n")?;
                        *prev = cleaned;
                    }
                    None => {
                        buffered_line = Some(cleaned);
                    }
                }
            } else {
                writer.write_all(cleaned.as_bytes())?;
                writer.write_all(b"\n")?;
            }
            Ok(())
        }
        None => {
            buffered_line = None;
            writer.flush()?;
            let new_file = File::create(&tmp_path)?;
            writer = BufWriter::with_capacity(256 * 1024, new_file);
            Ok(())
        }
    });

    let encoding = match decode_res {
        Ok(enc) => enc,
        Err(err) => {
            drop(writer);
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    };

    if let Some(last) = buffered_line.take() {
        writer.write_all(last.as_bytes())?;
        writer.write_all(b"\n")?;
    }
    writer.flush()?;
    let inner = writer
        .into_inner()
        .map_err(|e| AppError::Io(e.into_error()))?;
    inner.sync_all()?;
    drop(inner);

    let (chapters, total_chars) = match scan_utf8_file_chapters(&tmp_path, custom_chapter_rule) {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    };

    replace_file(&tmp_path, cache_path)?;

    Ok(NormalizedTxtOutput {
        detected_encoding: encoding.name().to_string(),
        chapters,
        total_chars,
    })
}

/// 按精确字节区间从 UTF-8 缓存读取原始章节字符串（绝不 panic）
pub fn read_raw_chapter_utf8(
    cache_path: &Path,
    byte_start: i64,
    byte_end: i64,
) -> AppResult<String> {
    if byte_start < 0 || byte_end < byte_start {
        return Err(AppError::CacheCorrupted("章节字节偏移范围非法".to_string()));
    }
    let mut file = File::open(cache_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::NotFound("本地文本缓存缺失，请重新解析或导入书籍".to_string())
        } else {
            AppError::Io(e)
        }
    })?;
    let file_len = file.metadata()?.len();
    let start = byte_start as u64;
    let end = byte_end as u64;
    if end > file_len {
        return Err(AppError::CacheCorrupted(
            "章节字节偏移超出缓存文件长度".to_string(),
        ));
    }

    let slice_len = (end - start) as usize;
    let mut buf = Vec::with_capacity(slice_len);
    file.seek(SeekFrom::Start(start))?;
    file.take(slice_len as u64).read_to_end(&mut buf)?;

    String::from_utf8(buf)
        .map_err(|_| AppError::CacheCorrupted("缓存切片不是合法 UTF-8，请重新解析书籍".to_string()))
}

/// 读取单章段落列表（自动去除与标题重复的首行，并按需执行繁简转换）
pub fn read_txt_chapter_paragraphs(
    cache_path: &Path,
    chapter_title: &str,
    byte_start: i64,
    byte_end: i64,
    zh_mode: ZhConvertMode,
) -> AppResult<Vec<String>> {
    let raw = read_raw_chapter_utf8(cache_path, byte_start, byte_end)?;
    let mut lines = raw.split('\n').filter(|l| !l.is_empty()).peekable();
    if let Some(first) = lines.peek() {
        if *first == chapter_title {
            lines.next();
        }
    }
    let paragraphs = lines
        .map(|line| zh_mode.convert(line).into_owned())
        .collect();
    Ok(paragraphs)
}

/// 从文件名温和推断书名与作者（无法确定时作者留空）
pub fn infer_title_and_author(path: &Path) -> (String, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名书籍");

    if let Some(rest) = stem.strip_prefix('《') {
        if let Some(end_idx) = rest.find('》') {
            let title = rest[..end_idx].trim();
            let after = rest[end_idx + '》'.len_utf8()..].trim();
            let author = after
                .strip_prefix("作者：")
                .or_else(|| after.strip_prefix("作者:"))
                .or_else(|| after.strip_prefix("by "))
                .or_else(|| after.strip_prefix("BY "))
                .unwrap_or(after)
                .trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '（' | '）' | '(' | ')'));
            if !title.is_empty() {
                return (title.to_string(), author.to_string());
            }
        }
    }

    if let Some((left, right)) = stem.split_once("作者：").or_else(|| stem.split_once("作者:")) {
        let title = left.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '_'));
        let author = right.trim();
        if !title.is_empty() {
            return (title.to_string(), author.to_string());
        }
    }

    if let Some((left, right)) = stem.split_once(" - ") {
        let title = left.trim();
        let author = right.trim();
        if !title.is_empty() && !author.is_empty() && author.chars().count() <= 20 {
            return (title.to_string(), author.to_string());
        }
    }

    (stem.to_string(), String::new())
}

fn temp_cache_path(cache_path: &Path) -> PathBuf {
    let stamp = now_millis();
    let mut os = cache_path.as_os_str().to_os_string();
    os.push(format!(".{stamp}.tmp"));
    PathBuf::from(os)
}
