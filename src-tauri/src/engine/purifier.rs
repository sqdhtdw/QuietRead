use crate::engine::chapter_splitter::is_chapter_heading;
use crate::error::{AppError, AppResult};
use crate::models::{PurifyRule, PurifyTestResult};
use regex::Regex;

enum Matcher {
    Regex(Regex),
    Plain(String),
}

struct CompiledRule {
    matcher: Matcher,
    replacement: String,
}

/// 文本净化与广告过滤引擎
#[derive(Default)]
pub struct TextPurifier {
    rules: Vec<CompiledRule>,
}

impl TextPurifier {
    pub fn compile(rules: &[PurifyRule]) -> AppResult<Self> {
        let mut compiled = Vec::with_capacity(rules.len());
        for rule in rules {
            if !rule.is_enabled || rule.pattern.is_empty() {
                continue;
            }
            let matcher = if rule.is_regex {
                let re = Regex::new(&rule.pattern).map_err(|e| {
                    AppError::InvalidRegex(format!("净化规则「{}」正则无效：{e}", rule.name))
                })?;
                Matcher::Regex(re)
            } else {
                Matcher::Plain(rule.pattern.clone())
            };
            compiled.push(CompiledRule {
                matcher,
                replacement: rule.replacement.clone(),
            });
        }
        Ok(Self { rules: compiled })
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn apply(&self, input: &str) -> (String, usize) {
        if self.rules.is_empty() || input.is_empty() {
            return (input.to_string(), 0);
        }
        let mut current = input.to_string();
        let mut total_matches = 0usize;
        for rule in &self.rules {
            match &rule.matcher {
                Matcher::Regex(re) => {
                    let count = re.find_iter(&current).count();
                    if count > 0 {
                        total_matches += count;
                        current = re
                            .replace_all(&current, rule.replacement.as_str())
                            .into_owned();
                    }
                }
                Matcher::Plain(pat) => {
                    let count = current.matches(pat.as_str()).count();
                    if count > 0 {
                        total_matches += count;
                        current = current.replace(pat.as_str(), rule.replacement.as_str());
                    }
                }
            }
            if current.is_empty() {
                break;
            }
        }
        (current, total_matches)
    }

    /// 规范化单行 TXT 文本并应用广告过滤规则；返回 None 表示该行应丢弃
    pub fn clean_txt_line(&self, raw_line: &str) -> Option<String> {
        let normalized = normalize_line(raw_line);
        if normalized.is_empty() {
            return None;
        }
        let (filtered, _) = self.apply(&normalized);
        let trimmed = trim_line_whitespace(&filtered);
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}

pub fn test_single_rule(
    pattern: &str,
    replacement: &str,
    is_regex: bool,
    sample_text: &str,
) -> AppResult<PurifyTestResult> {
    if pattern.is_empty() {
        return Err(AppError::InvalidArgument("匹配表达式不能为空".to_string()));
    }
    let rule = PurifyRule {
        id: 0,
        name: "试运行规则".to_string(),
        pattern: pattern.to_string(),
        replacement: replacement.to_string(),
        is_regex,
        is_enabled: true,
        scope: "global".to_string(),
        book_id: None,
        priority: 0,
        is_builtin: false,
        created_at: 0,
        updated_at: 0,
    };
    let purifier = TextPurifier::compile(&[rule])?;

    let mut total = 0usize;
    let mut lines = Vec::new();
    for line in sample_text.lines() {
        let (out, count) = purifier.apply(line);
        total += count;
        lines.push(out);
    }
    Ok(PurifyTestResult {
        output: lines.join("\n"),
        match_count: total,
    })
}

/// 去除 BOM、零宽字符与非法控制字符，裁剪首尾空白（含全角空格）
pub fn normalize_line(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(
            ch,
            '\r' | '\u{FEFF}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}'
        ) {
            continue;
        }
        if ch.is_control() && ch != '\t' {
            continue;
        }
        cleaned.push(ch);
    }
    trim_line_whitespace(&cleaned).to_string()
}

pub fn trim_line_whitespace(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{3000}' || c == '\u{00A0}')
}

fn ends_with_terminal_punct(line: &str) -> bool {
    let Some(last) = line.chars().last() else {
        return true;
    };
    matches!(
        last,
        '。' | '！'
            | '？'
            | '…'
            | '”'
            | '’'
            | '」'
            | '』'
            | '】'
            | '》'
            | '）'
            | '：'
            | '；'
            | '!'
            | '?'
            | '.'
            | ';'
            | ':'
            | '"'
            | ')'
            | ']'
            | '—'
            | '─'
    )
}

/// 判断断行修复模式下是否应将 next_line 拼接到 prev_line 末尾
pub fn should_merge_broken_line(
    prev_line: &str,
    next_line: &str,
    custom_chapter_re: Option<&Regex>,
) -> bool {
    if prev_line.is_empty() || next_line.is_empty() {
        return false;
    }
    if ends_with_terminal_punct(prev_line) {
        return false;
    }
    if is_chapter_heading(prev_line, custom_chapter_re)
        || is_chapter_heading(next_line, custom_chapter_re)
    {
        return false;
    }
    true
}

pub fn append_merged_line(target: &mut String, next_line: &str) {
    let need_space = matches!(
        (target.chars().last(), next_line.chars().next()),
        (Some(a), Some(b)) if a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric()
    );
    if need_space {
        target.push(' ');
    }
    target.push_str(next_line);
}
