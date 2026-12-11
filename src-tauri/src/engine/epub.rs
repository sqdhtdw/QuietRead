use crate::db::replace_file;
use crate::engine::converter::ZhConvertMode;
use crate::engine::html_sanitizer::{
    epub_parent_dir, extract_xhtml_plain_text, normalize_epub_path, preprocess_xhtml,
    sanitize_epub_xhtml,
};
use crate::engine::purifier::TextPurifier;
use crate::error::{AppError, AppResult};
use crate::models::{now_millis, ChapterRecord, NewChapter, ResolvedEpubTarget};
use roxmltree::{Document, Node};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

pub struct ParsedEpub {
    pub title: String,
    pub author: String,
    pub description: String,
    pub cover_rel_path: Option<String>,
    pub chapters: Vec<NewChapter>,
    pub total_chars: i64,
}

struct ManifestItem {
    href: String,
    media_type: String,
    properties: String,
}

struct TocEntry {
    title: String,
    href: String,
    fragment: Option<String>,
    level: i64,
}

pub fn allowed_image_mime(path: &str) -> Option<&'static str> {
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "avif" => Some("image/avif"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn extension_for_mime(mime: &str, href: &str) -> Option<&'static str> {
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/avif" => Some("avif"),
        "image/svg+xml" => Some("svg"),
        _ => match allowed_image_mime(href) {
            Some("image/jpeg") => Some("jpg"),
            Some("image/png") => Some("png"),
            Some("image/webp") => Some("webp"),
            Some("image/gif") => Some("gif"),
            Some("image/avif") => Some("avif"),
            Some("image/svg+xml") => Some("svg"),
            _ => None,
        },
    }
}

fn read_zip_bytes(archive: &mut ZipArchive<File>, inner_path: &str) -> AppResult<Vec<u8>> {
    let mut entry = archive
        .by_name(inner_path)
        .map_err(|_| AppError::NotFound(format!("EPUB 内部资源不存在：{inner_path}")))?;
    let mut buf = Vec::with_capacity(entry.size().min(16 * 1024 * 1024) as usize);
    entry.read_to_end(&mut buf)?;
    Ok(buf)
}

fn read_zip_utf8(archive: &mut ZipArchive<File>, inner_path: &str) -> AppResult<String> {
    let bytes = read_zip_bytes(archive, inner_path)?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|err| String::from_utf8_lossy(&err.into_bytes()).into_owned()))
}

pub fn parse_epub_package(
    epub_path: &Path,
    covers_dir: &Path,
    book_id: &str,
    fallback_title: &str,
    extract_cover: bool,
) -> AppResult<ParsedEpub> {
    let file = File::open(epub_path)?;
    let mut archive = ZipArchive::new(file)?;

    let container_xml = read_zip_utf8(&mut archive, "META-INF/container.xml")
        .map_err(|_| AppError::EpubInvalid("缺少 META-INF/container.xml".to_string()))?;
    let container_clean = preprocess_xhtml(&container_xml);
    let container_doc = Document::parse(&container_clean)
        .map_err(|e| AppError::EpubInvalid(format!("container.xml 解析失败：{e}")))?;

    let opf_raw_path = container_doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .ok_or_else(|| AppError::EpubInvalid("container.xml 未声明 rootfile 路径".to_string()))?;
    let opf_path = normalize_epub_path("", opf_raw_path)
        .ok_or_else(|| AppError::EpubInvalid("OPF 路径不合法".to_string()))?;
    let opf_dir = epub_parent_dir(&opf_path).to_string();

    let opf_xml = read_zip_utf8(&mut archive, &opf_path)?;
    let opf_clean = preprocess_xhtml(&opf_xml);
    let opf_doc = Document::parse(&opf_clean)
        .map_err(|e| AppError::EpubInvalid(format!("OPF 解析失败：{e}")))?;

    let mut title = String::new();
    let mut authors = Vec::new();
    let mut description = String::new();
    let mut epub2_cover_id: Option<String> = None;

    if let Some(meta_node) = opf_doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("metadata"))
    {
        for child in meta_node.children().filter(|n| n.is_element()) {
            let name = child.tag_name().name();
            if name.eq_ignore_ascii_case("title") && title.is_empty() {
                if let Some(t) = child.text().map(str::trim).filter(|s| !s.is_empty()) {
                    title = t.to_string();
                }
            } else if name.eq_ignore_ascii_case("creator") {
                if let Some(a) = child.text().map(str::trim).filter(|s| !s.is_empty()) {
                    authors.push(a.to_string());
                }
            } else if name.eq_ignore_ascii_case("description") && description.is_empty() {
                if let Some(d) = child.text().map(str::trim).filter(|s| !s.is_empty()) {
                    description = d.to_string();
                }
            } else if name.eq_ignore_ascii_case("meta")
                && child.attribute("name").map(|v| v.eq_ignore_ascii_case("cover")) == Some(true)
            {
                if let Some(content) = child.attribute("content").map(str::trim) {
                    if !content.is_empty() {
                        epub2_cover_id = Some(content.to_string());
                    }
                }
            }
        }
    }

    if title.is_empty() {
        title = fallback_title.to_string();
    }
    let author = authors.join(" / ");

    let mut manifest: HashMap<String, ManifestItem> = HashMap::new();
    let mut nav_href: Option<String> = None;
    let mut ncx_href_fallback: Option<String> = None;
    let mut epub3_cover_id: Option<String> = None;

    if let Some(manifest_node) = opf_doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("manifest"))
    {
        for item in manifest_node.children().filter(|n| n.is_element()) {
            let (Some(id), Some(raw_href)) = (item.attribute("id"), item.attribute("href")) else {
                continue;
            };
            let Some(resolved) = normalize_epub_path(&opf_dir, raw_href) else {
                continue;
            };
            let media_type = item.attribute("media-type").unwrap_or("").to_string();
            let properties = item.attribute("properties").unwrap_or("").to_string();
            let prop_tokens: Vec<&str> = properties.split_whitespace().collect();

            if nav_href.is_none() && prop_tokens.iter().any(|p| p.eq_ignore_ascii_case("nav")) {
                nav_href = Some(resolved.clone());
            }
            if ncx_href_fallback.is_none()
                && media_type.eq_ignore_ascii_case("application/x-dtbncx+xml")
            {
                ncx_href_fallback = Some(resolved.clone());
            }
            if epub3_cover_id.is_none()
                && prop_tokens
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case("cover-image"))
            {
                epub3_cover_id = Some(id.to_string());
            }

            manifest.insert(
                id.to_string(),
                ManifestItem {
                    href: resolved,
                    media_type,
                    properties,
                },
            );
        }
    }

    let spine_node = opf_doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("spine"))
        .ok_or_else(|| AppError::EpubInvalid("OPF 缺少 spine 节点".to_string()))?;

    let ncx_href = spine_node
        .attribute("toc")
        .and_then(|id| manifest.get(id))
        .map(|m| m.href.clone())
        .or(ncx_href_fallback);

    let mut spine_hrefs: Vec<String> = Vec::new();
    for itemref in spine_node.children().filter(|n| n.is_element()) {
        if !itemref.tag_name().name().eq_ignore_ascii_case("itemref") {
            continue;
        }
        if let Some(idref) = itemref.attribute("idref") {
            if let Some(item) = manifest.get(idref) {
                let is_nav = item
                    .properties
                    .split_whitespace()
                    .any(|p| p.eq_ignore_ascii_case("nav"));
                if !is_nav
                    || spine_node
                        .children()
                        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("itemref"))
                        .count()
                        == 1
                {
                    spine_hrefs.push(item.href.clone());
                }
            }
        }
    }

    if spine_hrefs.is_empty() {
        return Err(AppError::EpubInvalid("EPUB 不包含可阅读的章节内容".to_string()));
    }

    // 优先提取封面图片
    let cover_rel_path = if extract_cover {
        let cover_item = epub3_cover_id
            .as_deref()
            .and_then(|id| manifest.get(id))
            .or_else(|| epub2_cover_id.as_deref().and_then(|id| manifest.get(id)));
        if let Some(item) = cover_item {
            if let Some(ext) = extension_for_mime(&item.media_type, &item.href) {
                if let Ok(bytes) = read_zip_bytes(&mut archive, &item.href) {
                    fs::create_dir_all(covers_dir)?;
                    let file_name = format!("{book_id}.{ext}");
                    let dest = covers_dir.join(&file_name);
                    let tmp = covers_dir.join(format!("{book_id}.{}.{ext}.tmp", now_millis()));
                    fs::write(&tmp, &bytes)?;
                    replace_file(&tmp, &dest)?;
                    Some(format!("covers/{file_name}"))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    // 优先解析 EPUB 3 NAV，其次回退 EPUB 2 NCX
    let mut toc_entries = Vec::new();
    if let Some(href) = nav_href.as_deref() {
        if let Ok(xml) = read_zip_utf8(&mut archive, href) {
            toc_entries = parse_nav_toc(&xml, epub_parent_dir(href));
        }
    }
    if toc_entries.is_empty() {
        if let Some(href) = ncx_href.as_deref() {
            if let Ok(xml) = read_zip_utf8(&mut archive, href) {
                toc_entries = parse_ncx_toc(&xml, epub_parent_dir(href));
            }
        }
    }

    // 按 href 统计字数与回退标题
    let empty_purifier = TextPurifier::default();
    let mut spine_stats: HashMap<String, (i64, Option<String>)> = HashMap::new();
    let mut total_chars = 0i64;
    for href in &spine_hrefs {
        if spine_stats.contains_key(href) {
            continue;
        }
        let stat = match read_zip_utf8(&mut archive, href)
            .and_then(|raw| sanitize_epub_xhtml(&raw, book_id, href, &empty_purifier, ZhConvertMode::None))
        {
            Ok(sanitized) => {
                total_chars += sanitized.plain_text_chars;
                (sanitized.plain_text_chars, sanitized.title_fallback)
            }
            Err(_) => (0, None),
        };
        spine_stats.insert(href.clone(), stat);
    }

    let spine_set: HashSet<&str> = spine_hrefs.iter().map(String::as_str).collect();
    let mut toc_by_href: HashMap<String, Vec<TocEntry>> = HashMap::new();
    for entry in toc_entries {
        if spine_set.contains(entry.href.as_str()) {
            toc_by_href.entry(entry.href.clone()).or_default().push(entry);
        }
    }

    let mut chapters = Vec::new();
    let mut chapter_index = 0i64;
    for href in &spine_hrefs {
        let (char_count, title_fallback) = spine_stats
            .get(href)
            .cloned()
            .unwrap_or((0, None));

        if let Some(entries) = toc_by_href.remove(href) {
            for (idx, entry) in entries.into_iter().enumerate() {
                chapters.push(NewChapter {
                    chapter_index,
                    title: entry.title,
                    level: entry.level,
                    byte_start: 0,
                    byte_end: 0,
                    href: Some(entry.href),
                    fragment: entry.fragment,
                    char_count: if idx == 0 { char_count } else { 0 },
                });
                chapter_index += 1;
            }
        } else {
            let chapter_title = title_fallback.unwrap_or_else(|| format!("第 {} 章", chapter_index + 1));
            chapters.push(NewChapter {
                chapter_index,
                title: chapter_title,
                level: 0,
                byte_start: 0,
                byte_end: 0,
                href: Some(href.clone()),
                fragment: None,
                char_count,
            });
            chapter_index += 1;
        }
    }

    Ok(ParsedEpub {
        title,
        author,
        description,
        cover_rel_path,
        chapters,
        total_chars,
    })
}

fn split_href_fragment(base_dir: &str, raw_href: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw_href.trim();
    let (path_part, frag_part) = match trimmed.split_once('#') {
        Some((p, f)) => (p, Some(f.trim().to_string()).filter(|s| !s.is_empty())),
        None => (trimmed, None),
    };
    let normalized = normalize_epub_path(base_dir, path_part)?;
    Some((normalized, frag_part))
}

fn collect_node_label(node: Node<'_, '_>) -> String {
    let mut text = String::new();
    for desc in node.descendants() {
        if desc.is_text() {
            if let Some(t) = desc.text() {
                text.push_str(t);
            }
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_nav_toc(xml: &str, base_dir: &str) -> Vec<TocEntry> {
    let cleaned = preprocess_xhtml(xml);
    let Ok(doc) = Document::parse(&cleaned) else {
        return Vec::new();
    };
    let toc_nav = doc
        .descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name().eq_ignore_ascii_case("nav")
                && n.attributes().any(|a| {
                    (a.name().eq_ignore_ascii_case("type")
                        || a.name().eq_ignore_ascii_case("role"))
                        && a.value()
                            .split_whitespace()
                            .any(|v| v.eq_ignore_ascii_case("toc") || v.eq_ignore_ascii_case("doc-toc"))
                })
        })
        .or_else(|| {
            doc.descendants()
                .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("nav"))
        });

    let Some(nav) = toc_nav else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for child in nav.children().filter(|n| n.is_element()) {
        if child.tag_name().name().eq_ignore_ascii_case("ol") {
            walk_nav_list(child, base_dir, 0, &mut entries);
        }
    }
    entries
}

fn walk_nav_list(list_node: Node<'_, '_>, base_dir: &str, level: i64, out: &mut Vec<TocEntry>) {
    for li in list_node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("li"))
    {
        if let Some(anchor) = li
            .children()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("a"))
        {
            if let Some(raw_href) = anchor.attribute("href") {
                let label = collect_node_label(anchor);
                if !label.is_empty() {
                    if let Some((href, fragment)) = split_href_fragment(base_dir, raw_href) {
                        out.push(TocEntry {
                            title: label,
                            href,
                            fragment,
                            level,
                        });
                    }
                }
            }
        }
        for sub_ol in li
            .children()
            .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("ol"))
        {
            walk_nav_list(sub_ol, base_dir, (level + 1).min(4), out);
        }
    }
}

fn parse_ncx_toc(xml: &str, base_dir: &str) -> Vec<TocEntry> {
    let cleaned = preprocess_xhtml(xml);
    let Ok(doc) = Document::parse(&cleaned) else {
        return Vec::new();
    };
    let Some(nav_map) = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("navMap"))
    else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    walk_ncx_points(nav_map, base_dir, 0, &mut entries);
    entries
}

fn walk_ncx_points(parent: Node<'_, '_>, base_dir: &str, level: i64, out: &mut Vec<TocEntry>) {
    for point in parent
        .children()
        .filter(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("navPoint"))
    {
        let title = point
            .children()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("navLabel"))
            .map(collect_node_label)
            .unwrap_or_default();
        let src = point
            .children()
            .find(|n| n.is_element() && n.tag_name().name().eq_ignore_ascii_case("content"))
            .and_then(|n| n.attribute("src"));

        if !title.is_empty() {
            if let Some(raw_src) = src {
                if let Some((href, fragment)) = split_href_fragment(base_dir, raw_src) {
                    out.push(TocEntry {
                        title,
                        href,
                        fragment,
                        level,
                    });
                }
            }
        }
        walk_ncx_points(point, base_dir, (level + 1).min(4), out);
    }
}

pub fn read_epub_chapter_html(
    epub_path: &Path,
    book_id: &str,
    href: &str,
    purifier: &TextPurifier,
    zh_mode: ZhConvertMode,
) -> AppResult<String> {
    let file = File::open(epub_path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::NotFound("本地 EPUB 缓存缺失，请重新导入书籍".to_string())
        } else {
            AppError::Io(e)
        }
    })?;
    let mut archive = ZipArchive::new(file)?;
    let raw = read_zip_utf8(&mut archive, href)?;
    let sanitized = sanitize_epub_xhtml(&raw, book_id, href, purifier, zh_mode)?;
    Ok(sanitized.html)
}

pub fn read_epub_chapter_plain_text(
    archive: &mut ZipArchive<File>,
    href: &str,
    purifier: &TextPurifier,
    zh_mode: ZhConvertMode,
) -> AppResult<String> {
    let raw = read_zip_utf8(archive, href)?;
    extract_xhtml_plain_text(&raw, purifier, zh_mode)
}

/// 严格校验路径与图片 MIME 白名单后返回 EPUB 内嵌图片字节流
pub fn read_epub_image_resource(
    epub_path: &Path,
    raw_inner_path: &str,
) -> Result<(Vec<u8>, &'static str), ResourceError> {
    let normalized = normalize_epub_path("", raw_inner_path).ok_or(ResourceError::Forbidden)?;
    let mime = allowed_image_mime(&normalized).ok_or(ResourceError::Forbidden)?;
    let file = File::open(epub_path).map_err(|_| ResourceError::NotFound)?;
    let mut archive = ZipArchive::new(file).map_err(|_| ResourceError::NotFound)?;
    let bytes = read_zip_bytes(&mut archive, &normalized).map_err(|_| ResourceError::NotFound)?;
    Ok((bytes, mime))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceError {
    Forbidden,
    NotFound,
}

/// 解析 EPUB 书内相对链接（含 #fragment）到具体章节索引与规范化锚点
pub fn resolve_epub_relative_target(
    current_href: &str,
    target_href: &str,
    chapters: &[ChapterRecord],
) -> Option<ResolvedEpubTarget> {
    let trimmed = target_href.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (target_path, fragment) = if let Some(frag) = trimmed.strip_prefix('#') {
        (
            current_href.to_string(),
            Some(frag.trim().to_string()).filter(|s| !s.is_empty()),
        )
    } else {
        split_href_fragment(epub_parent_dir(current_href), trimmed)?
    };

    if let Some(frag) = fragment.as_deref() {
        if let Some(exact) = chapters
            .iter()
            .find(|c| c.href.as_deref() == Some(target_path.as_str()) && c.fragment.as_deref() == Some(frag))
        {
            return Some(ResolvedEpubTarget {
                chapter_index: exact.chapter_index,
                fragment: Some(frag.to_string()),
            });
        }
    }

    chapters
        .iter()
        .find(|c| c.href.as_deref() == Some(target_path.as_str()))
        .map(|ch| ResolvedEpubTarget {
            chapter_index: ch.chapter_index,
            fragment,
        })
}
