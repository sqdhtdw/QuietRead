use crate::error::{AppError, AppResult};
use crate::models::NewChapter;
use regex::Regex;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::OnceLock;

/// 无章节标题文本的兜底分段目标字数（Unicode 标量值）
pub const FALLBACK_SECTION_CHARS: usize = 3000;
/// 极端无换行单行的兜底最大字节切片上限
const MAX_SINGLE_LINE_BYTES: usize = 12 * 1024;
const MAX_HEADING_CHARS: usize = 50;

const NUMBER_TOKEN: &str = r"[零一二三四五六七八九十百千万两〇0-9]{1,9}";

struct DefaultPatterns {
    primary_with_sep: Regex,
    primary_compact: Regex,
    special: Regex,
    extra: Regex,
    volume: Regex,
    episode: Regex,
    english: Regex,
}

fn default_patterns() -> &'static DefaultPatterns {
    static PATTERNS: OnceLock<DefaultPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| DefaultPatterns {
        primary_with_sep: Regex::new(&format!(
            r"^(?:(?:第{NUMBER_TOKEN}[卷部集篇]|卷{NUMBER_TOKEN})\s+)?第{NUMBER_TOKEN}[章回节卷部集篇幕](?:[\s：:·、.\-—_]+.*)?$"
        ))
        .expect("primary_with_sep regex"),
        primary_compact: Regex::new(&format!(
            r"^第{NUMBER_TOKEN}[章回](?P<rest>[^\s：:·、.\-—_].*)$"
        ))
        .expect("primary_compact regex"),
        special: Regex::new(
            r"^(?:楔子|序|序言|序章|前言|引子|引言|内容简介|后记|尾声|终章|大结局|完本感言)(?:[\s：:·、.\-—_]+.*)?$",
        )
        .expect("special regex"),
        extra: Regex::new(&format!(
            r"^(?:番外|外传|特别篇)(?:{NUMBER_TOKEN})?(?:[\s：:·、.\-—_]+.*)?$"
        ))
        .expect("extra regex"),
        volume: Regex::new(&format!(r"^卷{NUMBER_TOKEN}(?:[\s：:·、.\-—_]+.*)?$"))
            .expect("volume regex"),
        episode: Regex::new(r"^第[0-9]{1,6}话(?:[\s：:·、.\-—_]+.*)?$").expect("episode regex"),
        english: Regex::new(
            r"(?i)^(?:chapter|prologue|epilogue|part)\s+[0-9ivxlcdm]+(?:[\s：:·、.\-—_]+.*)?$",
        )
        .expect("english regex"),
    })
}

pub fn compile_custom_chapter_regex(custom_rule: Option<&str>) -> AppResult<Option<Regex>> {
    match custom_rule.map(str::trim).filter(|s| !s.is_empty()) {
        Some(pat) => Regex::new(pat)
            .map(Some)
            .map_err(|e| AppError::InvalidRegex(format!("分章正则语法错误：{e}"))),
        None => Ok(None),
    }
}

pub fn is_chapter_heading(line: &str, custom_re: Option<&Regex>) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let char_count = trimmed.chars().count();
    if char_count == 0 || char_count > MAX_HEADING_CHARS {
        return false;
    }
    if let Some(re) = custom_re {
        return re.is_match(trimmed);
    }

    if let Some(first) = trimmed.chars().next() {
        if matches!(
            first,
            '“' | '”' | '‘' | '’' | '"' | '\'' | '，' | '。' | '！' | '？' | '（' | '(' | '「'
        ) {
            return false;
        }
    }

    let p = default_patterns();
    if p.primary_with_sep.is_match(trimmed)
        || p.special.is_match(trimmed)
        || p.extra.is_match(trimmed)
        || (char_count <= 40 && p.volume.is_match(trimmed))
        || p.episode.is_match(trimmed)
        || p.english.is_match(trimmed)
    {
        return true;
    }

    // 兼容无空格紧凑写法（如“第一章初入江湖”），同时排除正文叙述句（如“第一章里他说过”）
    if char_count <= 22 && !trimmed.chars().any(|c| matches!(c, '，' | '。' | '！' | '？' | '、' | '“' | '”' | '‘' | '’' | ',')) {
        if let Some(caps) = p.primary_compact.captures(trimmed) {
            if let Some(rest) = caps.name("rest").map(|m| m.as_str()) {
                const NARRATIVE_STARTS: &[char] = &[
                    '的', '了', '里', '中', '是', '就', '也', '都', '说', '问', '有', '在', '和',
                    '与', '这', '那', '怎', '什', '为', '没', '不', '把', '被', '会', '要', '能',
                    '可',
                ];
                if let Some(next_ch) = rest.chars().next() {
                    return !NARRATIVE_STARTS.contains(&next_ch);
                }
            }
        }
    }

    false
}

fn count_non_whitespace_chars(s: &str) -> i64 {
    s.chars().filter(|c| !c.is_whitespace()).count() as i64
}

fn floor_char_boundary(s: &str, mut index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    while index > 0 && !s.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// 流式扫描规范化 UTF-8 缓存文件，生成严格对齐字符边界的字节偏移章节索引
pub fn scan_utf8_file_chapters(
    cache_path: &Path,
    custom_rule: Option<&str>,
) -> AppResult<(Vec<NewChapter>, i64)> {
    let custom_re = compile_custom_chapter_regex(custom_rule)?;
    let file = File::open(cache_path)?;
    let file_len = file.metadata()?.len() as i64;
    if file_len == 0 {
        return Err(AppError::InvalidArgument(
            "文件内容为空或清洗后无有效正文".to_string(),
        ));
    }

    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut line = String::new();
    let mut offset: i64 = 0;
    let mut total_chars: i64 = 0;

    let mut headings: Vec<(i64, String, i64)> = Vec::new(); // (byte_start, title, chars_before)
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(&['\n', '\r'][..]);
        if is_chapter_heading(trimmed, custom_re.as_ref()) {
            headings.push((offset, trimmed.to_string(), total_chars));
        }
        total_chars += count_non_whitespace_chars(trimmed);
        offset += n as i64;
    }

    if total_chars == 0 {
        return Err(AppError::InvalidArgument(
            "文件内容为空或清洗后无有效正文".to_string(),
        ));
    }

    if !headings.is_empty() {
        let mut chapters = Vec::with_capacity(headings.len() + 1);
        let mut next_index = 0i64;
        if headings[0].0 > 0 && headings[0].2 > 0 {
            chapters.push(NewChapter {
                chapter_index: next_index,
                title: "前言".to_string(),
                level: 0,
                byte_start: 0,
                byte_end: headings[0].0,
                href: None,
                fragment: None,
                char_count: headings[0].2,
            });
            next_index += 1;
        }
        for i in 0..headings.len() {
            let (byte_start, ref title, chars_start) = headings[i];
            let (byte_end, chars_end) = if i + 1 < headings.len() {
                (headings[i + 1].0, headings[i + 1].2)
            } else {
                (offset, total_chars)
            };
            chapters.push(NewChapter {
                chapter_index: next_index,
                title: title.clone(),
                level: 0,
                byte_start,
                byte_end,
                href: None,
                fragment: None,
                char_count: (chars_end - chars_start).max(0),
            });
            next_index += 1;
        }
        return Ok((chapters, total_chars));
    }

    // 无章节标题兜底：按 FALLBACK_SECTION_CHARS 就近在段落边界切片
    let chapters = build_fallback_sections(cache_path)?;
    Ok((chapters, total_chars))
}

fn build_fallback_sections(cache_path: &Path) -> AppResult<Vec<NewChapter>> {
    let file = File::open(cache_path)?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let mut line = String::new();
    let mut offset: i64 = 0;

    let mut sections = Vec::new();
    let mut sec_start: i64 = 0;
    let mut sec_chars: i64 = 0;
    let mut sec_idx: i64 = 0;

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break;
        }

        if line.len() > MAX_SINGLE_LINE_BYTES {
            if offset > sec_start {
                sections.push(make_fallback_section(sec_idx, sec_start, offset, sec_chars));
                sec_idx += 1;
            }
            let mut local = 0usize;
            while local < line.len() {
                let target = (local + MAX_SINGLE_LINE_BYTES).min(line.len());
                let mut end = floor_char_boundary(&line, target);
                if end == local {
                    end = line[local..]
                        .chars()
                        .next()
                        .map(|c| local + c.len_utf8())
                        .unwrap_or(line.len());
                }
                let piece_chars = count_non_whitespace_chars(&line[local..end]);
                sections.push(make_fallback_section(
                    sec_idx,
                    offset + local as i64,
                    offset + end as i64,
                    piece_chars,
                ));
                sec_idx += 1;
                local = end;
            }
            offset += n as i64;
            sec_start = offset;
            sec_chars = 0;
            continue;
        }

        let line_chars = count_non_whitespace_chars(&line);
        offset += n as i64;
        sec_chars += line_chars;

        if sec_chars as usize >= FALLBACK_SECTION_CHARS {
            sections.push(make_fallback_section(sec_idx, sec_start, offset, sec_chars));
            sec_idx += 1;
            sec_start = offset;
            sec_chars = 0;
        }
    }

    if offset > sec_start {
        sections.push(make_fallback_section(sec_idx, sec_start, offset, sec_chars));
    }

    Ok(sections)
}

fn make_fallback_section(index: i64, byte_start: i64, byte_end: i64, char_count: i64) -> NewChapter {
    NewChapter {
        chapter_index: index,
        title: format!("第 {} 节", index + 1),
        level: 0,
        byte_start,
        byte_end,
        href: None,
        fragment: None,
        char_count,
    }
}
