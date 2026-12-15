use crate::engine::converter::ZhConvertMode;
use crate::engine::purifier::TextPurifier;
use crate::error::{AppError, AppResult};
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};
use roxmltree::{Document, Node, NodeType};

/// 编码 EPUB 路径单段，保留安全字符
const PATH_SEGMENT_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'&')
    .add(b'+')
    .add(b'/')
    .add(b'\\');

const ALLOWED_TAGS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "code",
    "br",
    "hr",
    "em",
    "i",
    "strong",
    "b",
    "u",
    "s",
    "sup",
    "sub",
    "span",
    "a",
    "ul",
    "ol",
    "li",
    "figure",
    "figcaption",
    "img",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "ruby",
    "rt",
    "rp",
];

const DROP_SUBTREE_TAGS: &[&str] = &[
    "script", "style", "link", "meta", "title", "head", "iframe", "frame", "object", "embed",
    "applet", "form", "input", "button", "select", "textarea", "audio", "video", "noscript",
];

const VOID_OUTPUT_TAGS: &[&str] = &["br", "hr", "img"];

const HTML_ENTITIES: &[(&str, &str)] = &[
    ("&nbsp;", "&#160;"),
    ("&ensp;", "&#8194;"),
    ("&emsp;", "&#8195;"),
    ("&thinsp;", "&#8201;"),
    ("&mdash;", "&#8212;"),
    ("&ndash;", "&#8211;"),
    ("&hellip;", "&#8230;"),
    ("&ldquo;", "&#8220;"),
    ("&rdquo;", "&#8221;"),
    ("&lsquo;", "&#8216;"),
    ("&rsquo;", "&#8217;"),
    ("&middot;", "&#183;"),
    ("&bull;", "&#8226;"),
    ("&copy;", "&#169;"),
    ("&reg;", "&#174;"),
    ("&trade;", "&#8482;"),
    ("&times;", "&#215;"),
    ("&divide;", "&#247;"),
    ("&laquo;", "&#171;"),
    ("&raquo;", "&#187;"),
    ("&lsaquo;", "&#8249;"),
    ("&rsaquo;", "&#8250;"),
    ("&deg;", "&#176;"),
    ("&plusmn;", "&#177;"),
    ("&sect;", "&#167;"),
    ("&para;", "&#182;"),
    ("&iexcl;", "&#161;"),
    ("&iquest;", "&#191;"),
];

pub struct SanitizedChapter {
    pub html: String,
    pub plain_text_chars: i64,
    pub title_fallback: Option<String>,
}

/// 预处理老旧 EPUB XHTML：去 BOM、移除 DOCTYPE、归一化 xlink:href、自闭合 <br>/<hr>/<img>、数值化常见 HTML 命名实体
pub fn preprocess_xhtml(raw: &str) -> String {
    let no_bom = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let no_doctype = strip_doctype(no_bom);
    let normalized_xlink = normalize_xlink_href(&no_doctype);
    let closed = self_close_void_tags(&normalized_xlink);
    replace_html_entities(&closed)
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn push_safe_slice(out: &mut String, input: &str, start: usize, end: usize) {
    let clamped_end = input.floor_char_boundary(end.min(input.len()));
    let clamped_start = input.floor_char_boundary(start.min(clamped_end));
    if let Some(seg) = input.get(clamped_start..clamped_end) {
        out.push_str(seg);
    }
}

/// 将元素标签内的 `xlink:href=` 属性名统一替换为 `href=`，兼容缺少 `xmlns:xlink` 声明的老旧 EPUB（跳过正文、注释、CDATA 与属性值内部）
fn normalize_xlink_href(input: &str) -> String {
    if !input.as_bytes().windows(11).any(|w| w.eq_ignore_ascii_case(b"xlink:href=")) {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        if bytes[i] != b'<' {
            let next = bytes[i..]
                .iter()
                .position(|&b| b == b'<')
                .map(|p| i + p)
                .unwrap_or(len);
            push_safe_slice(&mut out, input, i, next);
            i = next;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            let end = find_bytes(&bytes[i + 4..], b"-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(len);
            push_safe_slice(&mut out, input, i, end);
            i = end;
            continue;
        }
        if bytes[i..].starts_with(b"<![CDATA[") {
            let end = find_bytes(&bytes[i + 9..], b"]]>")
                .map(|p| i + 9 + p + 3)
                .unwrap_or(len);
            push_safe_slice(&mut out, input, i, end);
            i = end;
            continue;
        }

        out.push('<');
        i += 1;
        let mut quote: Option<u8> = None;
        while i < len {
            let b = bytes[i];
            if let Some(q) = quote {
                let Some(ch) = input.get(i..).and_then(|s| s.chars().next()) else {
                    break;
                };
                out.push(ch);
                i += ch.len_utf8();
                if b == q {
                    quote = None;
                }
                continue;
            }
            if b == b'>' {
                out.push('>');
                i += 1;
                break;
            }
            if b == b'"' || b == b'\'' {
                quote = Some(b);
                out.push(b as char);
                i += 1;
                continue;
            }
            if i + 11 <= len
                && bytes[i..i + 11].eq_ignore_ascii_case(b"xlink:href=")
                && i > 0
                && bytes[i - 1].is_ascii_whitespace()
            {
                out.push_str("href=");
                i += 11;
                continue;
            }
            let Some(ch) = input.get(i..).and_then(|s| s.chars().next()) else {
                break;
            };
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    out
}

fn strip_doctype(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;
    let mut copy_from = 0usize;

    while i < len {
        if bytes[i] != b'<' {
            let next = bytes[i..]
                .iter()
                .position(|&b| b == b'<')
                .map(|p| i + p)
                .unwrap_or(len);
            i = next;
            continue;
        }
        // 跳过 HTML 注释与 CDATA，防止误删其中文本，也避免在注释中文边界做定长 &str 切片
        if bytes[i..].starts_with(b"<!--") {
            i = find_bytes(&bytes[i + 4..], b"-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(len);
            continue;
        }
        if bytes[i..].starts_with(b"<![CDATA[") {
            i = find_bytes(&bytes[i + 9..], b"]]>")
                .map(|p| i + 9 + p + 3)
                .unwrap_or(len);
            continue;
        }
        if i + 9 <= len && bytes[i..i + 9].eq_ignore_ascii_case(b"<!doctype") {
            push_safe_slice(&mut out, input, copy_from, i);
            i += 9;
            let mut bracket_depth = 0usize;
            let mut quote: Option<u8> = None;
            while i < len {
                let b = bytes[i];
                if let Some(q) = quote {
                    if b == q {
                        quote = None;
                    }
                } else {
                    match b {
                        b'"' | b'\'' => quote = Some(b),
                        b'[' => bracket_depth += 1,
                        b']' => bracket_depth = bracket_depth.saturating_sub(1),
                        b'>' if bracket_depth == 0 => {
                            i += 1;
                            break;
                        }
                        _ => {}
                    }
                }
                i += 1;
            }
            copy_from = i;
            continue;
        }
        i += 1;
    }
    push_safe_slice(&mut out, input, copy_from, len);
    out
}

/// 状态机自动闭合未闭合的 <br>、<hr>、<img>（跳过注释、CDATA 与引号内属性值），并丢弃孤立闭合标签
fn self_close_void_tags(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 64);
    let mut i = 0usize;

    while i < len {
        if bytes[i] != b'<' {
            let next = bytes[i..]
                .iter()
                .position(|&b| b == b'<')
                .map(|p| i + p)
                .unwrap_or(len);
            push_safe_slice(&mut out, input, i, next);
            i = next;
            continue;
        }

        if bytes[i..].starts_with(b"<!--") {
            let end = find_bytes(&bytes[i + 4..], b"-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(len);
            push_safe_slice(&mut out, input, i, end);
            i = end;
            continue;
        }
        if bytes[i..].starts_with(b"<![CDATA[") {
            let end = find_bytes(&bytes[i + 9..], b"]]>")
                .map(|p| i + 9 + p + 3)
                .unwrap_or(len);
            push_safe_slice(&mut out, input, i, end);
            i = end;
            continue;
        }

        // 查找当前标签结束 '>'，正确忽略单/双引号属性值中的 '>'
        let mut j = i + 1;
        let mut quote: Option<u8> = None;
        while j < len {
            let b = bytes[j];
            if let Some(q) = quote {
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b == b'>' {
                break;
            }
            j += 1;
        }

        if j >= len {
            push_safe_slice(&mut out, input, i, len);
            break;
        }

        let Some(inner) = input.get(i + 1..j) else {
            push_safe_slice(&mut out, input, i, j + 1);
            i = j + 1;
            continue;
        };
        let trimmed = inner.trim();
        let (is_closing, name_slice) = match trimmed.strip_prefix('/') {
            Some(rest) => (true, rest.trim_start()),
            None => (false, trimmed),
        };
        let name_end = name_slice
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(name_slice.len());
        let tag_name = name_slice.get(..name_end).unwrap_or("");

        let is_target_void = tag_name.eq_ignore_ascii_case("br")
            || tag_name.eq_ignore_ascii_case("hr")
            || tag_name.eq_ignore_ascii_case("img");

        if is_target_void {
            if is_closing {
                // 丢弃老旧 EPUB 常见的非法 </br>、</hr>、</img>
                i = j + 1;
                continue;
            }
            if !trimmed.ends_with('/') {
                out.push('<');
                out.push_str(inner.trim_end());
                out.push_str(" />");
                i = j + 1;
                continue;
            }
        }

        push_safe_slice(&mut out, input, i, j + 1);
        i = j + 1;
    }

    out
}

fn replace_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = input.to_string();
    for &(entity, numeric) in HTML_ENTITIES {
        if out.contains(entity) {
            out = out.replace(entity, numeric);
        }
    }
    out
}

pub fn sanitize_anchor_id(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(80)
        .collect();
    if cleaned.is_empty() {
        String::new()
    } else {
        format!("qr-anchor-{cleaned}")
    }
}

pub fn epub_parent_dir(path: &str) -> &str {
    path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("")
}

/// 归一化 EPUB 归档内相对路径；检测到路径穿越、反斜杠或空字节时返回 None
pub fn normalize_epub_path(base_dir: &str, relative: &str) -> Option<String> {
    if relative.contains('\0') || base_dir.contains('\0') {
        return None;
    }
    let without_query = relative.split(['?', '#']).next().unwrap_or("");
    let decoded = percent_decode_str(without_query).decode_utf8().ok()?;
    if decoded.contains('\0') || decoded.contains('\\') || decoded.starts_with('/') {
        return None;
    }
    if decoded.contains(':') {
        return None;
    }

    let mut stack: Vec<&str> = Vec::new();
    for seg in base_dir.split('/').filter(|s| !s.is_empty()) {
        if seg == ".." || seg == "." || seg.contains('\\') {
            return None;
        }
        stack.push(seg);
    }
    for seg in decoded.split('/') {
        match seg {
            "" | "." => continue,
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    if stack.is_empty() {
        None
    } else {
        Some(stack.join("/"))
    }
}

pub fn encode_epub_url_path(inner_path: &str) -> String {
    inner_path
        .split('/')
        .map(|seg| utf8_percent_encode(seg, PATH_SEGMENT_ENCODE_SET).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn escape_html_text(input: &str, out: &mut String) {
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

pub fn escape_html_attr(input: &str, out: &mut String) {
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
}

pub fn sanitize_epub_xhtml(
    raw: &str,
    book_id: &str,
    chapter_href: &str,
    purifier: &TextPurifier,
    zh_mode: ZhConvertMode,
) -> AppResult<SanitizedChapter> {
    let preprocessed = preprocess_xhtml(raw);
    let doc = Document::parse(&preprocessed)
        .map_err(|e| AppError::EpubInvalid(format!("XHTML 解析失败（{chapter_href}）：{e}")))?;

    let title_fallback = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("title"))
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let root = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("body"))
        .unwrap_or_else(|| doc.root_element());

    let base_dir = epub_parent_dir(chapter_href);
    let mut html = String::with_capacity(raw.len() / 2);
    let mut chars = 0i64;
    for child in root.children() {
        write_sanitized_node(child, book_id, base_dir, purifier, zh_mode, &mut html, &mut chars);
    }

    Ok(SanitizedChapter {
        html,
        plain_text_chars: chars,
        title_fallback,
    })
}

fn write_sanitized_node(
    node: Node<'_, '_>,
    book_id: &str,
    base_dir: &str,
    purifier: &TextPurifier,
    zh_mode: ZhConvertMode,
    out: &mut String,
    char_count: &mut i64,
) {
    match node.node_type() {
        NodeType::Text => {
            if let Some(text) = node.text() {
                if text.is_empty() {
                    return;
                }
                let (purified, _) = purifier.apply(text);
                if purified.is_empty() {
                    return;
                }
                let converted = zh_mode.convert(&purified);
                *char_count += converted.chars().filter(|c| !c.is_whitespace()).count() as i64;
                escape_html_text(&converted, out);
            }
        }
        NodeType::Element => {
            let tag_lower = node.tag_name().name().to_ascii_lowercase();
            if DROP_SUBTREE_TAGS.contains(&tag_lower.as_str()) {
                return;
            }

            // SVG 封面/全页插图统一提取为受控 <img>
            if tag_lower == "svg" {
                for desc in node.descendants() {
                    if desc.is_element() && desc.tag_name().name().eq_ignore_ascii_case("image") {
                        if let Some(href) = desc
                            .attributes()
                            .find(|a| a.name().eq_ignore_ascii_case("href"))
                            .map(|a| a.value())
                        {
                            write_epub_img(href, "", book_id, base_dir, out);
                        }
                    }
                }
                return;
            }

            if tag_lower == "img" {
                if let Some(src) = node.attribute("src") {
                    let alt = node.attribute("alt").unwrap_or("");
                    let alt_conv = zh_mode.convert(alt);
                    write_epub_img(src, &alt_conv, book_id, base_dir, out);
                }
                return;
            }

            if !ALLOWED_TAGS.contains(&tag_lower.as_str()) {
                // 非白名单但非危险容器（如未知命名空间包装标签）：透传子节点文本与结构
                for child in node.children() {
                    write_sanitized_node(child, book_id, base_dir, purifier, zh_mode, out, char_count);
                }
                return;
            }

            out.push('<');
            out.push_str(&tag_lower);

            if let Some(id_val) = node.attribute("id") {
                let safe_id = sanitize_anchor_id(id_val);
                if !safe_id.is_empty() {
                    out.push_str(" id=\"");
                    out.push_str(&safe_id);
                    out.push('"');
                }
            }

            if tag_lower == "a" {
                if let Some(href) = node.attribute("href").map(str::trim) {
                    if is_safe_internal_epub_href(href) {
                        out.push_str(" data-epub-href=\"");
                        escape_html_attr(href, out);
                        out.push('"');
                    }
                }
            }

            if tag_lower == "td" || tag_lower == "th" {
                for span_attr in ["colspan", "rowspan"] {
                    if let Some(val) = node.attribute(span_attr) {
                        if let Ok(num) = val.trim().parse::<u16>() {
                            if (1..=32).contains(&num) {
                                out.push(' ');
                                out.push_str(span_attr);
                                out.push_str("=\"");
                                out.push_str(&num.to_string());
                                out.push('"');
                            }
                        }
                    }
                }
            }

            if VOID_OUTPUT_TAGS.contains(&tag_lower.as_str()) {
                out.push_str(" />");
                return;
            }

            out.push('>');
            for child in node.children() {
                write_sanitized_node(child, book_id, base_dir, purifier, zh_mode, out, char_count);
            }
            out.push_str("</");
            out.push_str(&tag_lower);
            out.push('>');
        }
        _ => {}
    }
}

fn is_safe_internal_epub_href(href: &str) -> bool {
    if href.is_empty() || href.contains('\0') {
        return false;
    }
    if href.starts_with('#') {
        return true;
    }
    let lower = href.to_ascii_lowercase();
    !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
        || lower.starts_with("file:")
        || lower.starts_with("//"))
}

fn write_epub_img(src: &str, alt: &str, book_id: &str, base_dir: &str, out: &mut String) {
    let Some(normalized) = normalize_epub_path(base_dir, src.trim()) else {
        return;
    };
    let encoded = encode_epub_url_path(&normalized);
    out.push_str("<img src=\"");
    out.push_str(crate::protocol::QUIETREAD_PROTOCOL_ORIGIN);
    out.push_str("/epub/");
    out.push_str(book_id);
    out.push('/');
    out.push_str(&encoded);
    out.push_str("\" alt=\"");
    escape_html_attr(alt, out);
    out.push_str("\" loading=\"lazy\" decoding=\"async\" />");
}

pub fn extract_xhtml_plain_text(
    raw: &str,
    purifier: &TextPurifier,
    zh_mode: ZhConvertMode,
) -> AppResult<String> {
    let preprocessed = preprocess_xhtml(raw);
    let doc = Document::parse(&preprocessed)
        .map_err(|e| AppError::EpubInvalid(format!("XHTML 文本提取失败：{e}")))?;
    let root = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("body"))
        .unwrap_or_else(|| doc.root_element());
    let mut text = String::new();
    collect_plain_text(root, purifier, zh_mode, &mut text);
    Ok(text)
}

fn collect_plain_text(
    node: Node<'_, '_>,
    purifier: &TextPurifier,
    zh_mode: ZhConvertMode,
    out: &mut String,
) {
    match node.node_type() {
        NodeType::Text => {
            if let Some(t) = node.text() {
                let (purified, _) = purifier.apply(t);
                if !purified.is_empty() {
                    out.push_str(&zh_mode.convert(&purified));
                }
            }
        }
        NodeType::Element => {
            let tag = node.tag_name().name();
            if DROP_SUBTREE_TAGS.iter().any(|d| d.eq_ignore_ascii_case(tag)) {
                return;
            }
            for child in node.children() {
                collect_plain_text(child, purifier, zh_mode, out);
            }
            if matches!(
                tag.to_ascii_lowercase().as_str(),
                "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "br" | "blockquote"
            ) && !out.ends_with('\n')
            {
                out.push('\n');
            }
        }
        _ => {}
    }
}
