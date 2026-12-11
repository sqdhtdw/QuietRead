use crate::db::migrations::REQUIRED_TABLES;
use crate::db::{books_repo, chapters_repo, purify_repo, reader_repo, settings_repo, tags_repo, DbManager};
use crate::engine;
use crate::engine::chapter_splitter::{is_chapter_heading, scan_utf8_file_chapters};
use crate::engine::converter::ZhConvertMode;
use crate::engine::encoding::{detect_bytes_encoding, stream_decode_lines};
use crate::engine::epub::{
    parse_epub_package, read_epub_image_resource, resolve_epub_relative_target, ResourceError,
};
use crate::engine::html_sanitizer::{normalize_epub_path, preprocess_xhtml, sanitize_epub_xhtml};
use crate::engine::purifier::{test_single_rule, TextPurifier};
use crate::engine::search::{execute_book_search, MAX_SEARCH_LIMIT};
use crate::engine::txt::{normalize_txt_to_cache, read_raw_chapter_utf8, read_txt_chapter_paragraphs};
use crate::models::{
    AppSettingsPatch, BookMetaPatch, BookQuery, CreateBookmarkPayload, PurifyRule, PurifyRuleInput,
    ResolvedEpubTarget, SaveProgressPayload, SearchQuery,
};
use encoding_rs::{GB18030, GBK, UTF_16BE, UTF_16LE, UTF_8};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn setup_temp_env() -> (TempDir, DbManager) {
    let dir = TempDir::new().expect("create temp dir");
    let db = DbManager::open(dir.path().join("quietread.db")).expect("open db");
    (dir, db)
}

fn encode_utf16(text: &str, big_endian: bool, with_bom: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if with_bom {
        out.extend_from_slice(if big_endian { &[0xFE, 0xFF] } else { &[0xFF, 0xFE] });
    }
    for unit in text.encode_utf16() {
        out.extend_from_slice(&if big_endian {
            unit.to_be_bytes()
        } else {
            unit.to_le_bytes()
        });
    }
    out
}

fn build_sample_epub(path: &Path, epub3: bool) {
    let file = File::create(path).expect("create epub file");
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    zip.start_file("META-INF/container.xml", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    )
    .unwrap();

    let opf = if epub3 {
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>静读测试集</dc:title>
    <dc:creator>测试作者</dc:creator>
    <dc:description>一部 EPUB 3 测试样本</dc:description>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="cover-img" href="images/cover.png" media-type="image/png" properties="cover-image"/>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine>
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
  </spine>
</package>"#
    } else {
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>旧版测试集</dc:title>
    <dc:creator>作者甲</dc:creator>
    <meta name="cover" content="cover-img"/>
  </metadata>
  <manifest>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="cover-img" href="images/cover.png" media-type="image/png"/>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine toc="ncx">
    <itemref idref="ch1"/>
    <itemref idref="ch2"/>
  </spine>
</package>"#
    };
    zip.start_file("OEBPS/content.opf", opts).unwrap();
    zip.write_all(opf.as_bytes()).unwrap();

    if epub3 {
        zip.start_file("OEBPS/nav.xhtml", opts).unwrap();
        zip.write_all(
            r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<body>
  <nav epub:type="toc">
    <ol>
      <li><a href="text/ch1.xhtml">第一卷 起风</a>
        <ol><li><a href="text/ch2.xhtml#sec-2">第一节 山雨</a></li></ol>
      </li>
    </ol>
  </nav>
</body>
</html>"#
                .as_bytes(),
        )
        .unwrap();
    } else {
        zip.start_file("OEBPS/toc.ncx", opts).unwrap();
        zip.write_all(
            r#"<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <navMap>
    <navPoint id="p1" playOrder="1">
      <navLabel><text>第一章 启程</text></navLabel>
      <content src="text/ch1.xhtml"/>
      <navPoint id="p2" playOrder="2">
        <navLabel><text>第二章 远行</text></navLabel>
        <content src="text/ch2.xhtml#sec-2"/>
      </navPoint>
    </navPoint>
  </navMap>
</ncx>"#
                .as_bytes(),
        )
        .unwrap();
    }

    // 最小 PNG 头字节供读取测试
    let png_stub: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    zip.start_file("OEBPS/images/cover.png", opts).unwrap();
    zip.write_all(png_stub).unwrap();

    zip.start_file("OEBPS/text/ch1.xhtml", opts).unwrap();
    zip.write_all(
        r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html>
<head><title>备选标题</title><style>body { background: #fff; font-size: 12px; }</style></head>
<body bgcolor="white">
  <p style="color: red; font-size: 24px" class="legacy" onclick="alert(1)">晴日&nbsp;微风&mdash;繁體字測試<br>第二行</p>
  <hr class="line">
  <img src="../images/cover.png" alt="插图 a > b" width="500">
  <script>alert('xss')</script>
  <a href="ch2.xhtml#sec-2">下一节</a>
  <a href="javascript:alert(2)">危险链接</a>
</body>
</html>"#
            .as_bytes(),
    )
    .unwrap();

    zip.start_file("OEBPS/text/ch2.xhtml", opts).unwrap();
    zip.write_all(
        r#"<html><body><h2 id="sec-2">山雨欲来</h2><p>第二章正文内容。</p></body></html>"#
            .as_bytes(),
    )
    .unwrap();

    zip.finish().unwrap();
}

#[test]
fn db_wal_migration_idempotent_and_cascade() {
    let (dir, db) = setup_temp_env();
    let mode: String = db
        .with_read(|c| Ok(c.query_row("PRAGMA journal_mode;", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(mode.to_ascii_lowercase(), "wal");

    let fk: i64 = db
        .with_read(|c| Ok(c.query_row("PRAGMA foreign_keys;", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(fk, 1);

    let tables: HashSet<String> = db
        .with_read(|c| {
            let mut stmt = c.prepare("SELECT name FROM sqlite_master WHERE type='table';")?;
            let names = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .filter_map(Result::ok)
                .collect();
            Ok(names)
        })
        .unwrap();
    for req in REQUIRED_TABLES {
        assert!(tables.contains(*req), "缺少数据表：{req}");
    }

    let initial_rules = purify_repo::list_purify_rules(&db, None).unwrap();
    assert!(!initial_rules.is_empty());
    drop(db);

    // 重复打开验证迁移幂等
    let db = DbManager::open(dir.path().join("quietread.db")).unwrap();
    let reopened_rules = purify_repo::list_purify_rules(&db, None).unwrap();
    assert_eq!(initial_rules.len(), reopened_rules.len());

    // 插入书籍与关联数据，验证删除级联
    let txt_path = dir.path().join("cascade.txt");
    fs::write(&txt_path, "第一章 起点\n这是测试内容。\n").unwrap();
    let imported = engine::import_single_book(&db, dir.path(), txt_path.to_str().unwrap(), |_| {});
    let book_id = imported.book.unwrap().id;
    let tag = tags_repo::create_tag(&db, "玄幻").unwrap();
    tags_repo::set_book_tags(&db, &book_id, &[tag.id]).unwrap();
    reader_repo::create_bookmark(
        &db,
        &CreateBookmarkPayload {
            book_id: book_id.clone(),
            chapter_index: 0,
            scroll_ratio: 0.2,
            excerpt: "测试内容".to_string(),
            note: Some("批注".to_string()),
        },
    )
    .unwrap();
    purify_repo::save_purify_rule(
        &db,
        &PurifyRuleInput {
            id: None,
            name: "单书广告".to_string(),
            pattern: "广告".to_string(),
            replacement: String::new(),
            is_regex: false,
            is_enabled: true,
            scope: "book".to_string(),
            book_id: Some(book_id.clone()),
            priority: 50,
        },
    )
    .unwrap();

    engine::delete_book_and_assets(&db, dir.path(), &book_id).unwrap();
    assert!(chapters_repo::list_chapters_meta(&db, &book_id).unwrap().is_empty());
    assert!(reader_repo::list_bookmarks(&db, &book_id).unwrap().is_empty());
    let rules_after = purify_repo::list_purify_rules(&db, Some(&book_id)).unwrap();
    assert_eq!(rules_after.len(), initial_rules.len());
}

#[test]
fn db_export_and_import_backup_with_rollback() {
    let (dir, db) = setup_temp_env();
    let txt_path = dir.path().join("backup_sample.txt");
    fs::write(&txt_path, "第一章 山海\n备份恢复验证正文。\n").unwrap();
    let book = engine::import_single_book(&db, dir.path(), txt_path.to_str().unwrap(), |_| {})
        .book
        .unwrap();
    let tag = tags_repo::create_tag(&db, "收藏").unwrap();
    tags_repo::set_book_tags(&db, &book.id, &[tag.id]).unwrap();
    settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            theme: Some("sepia".to_string()),
            font_size: Some(22.0),
            ..Default::default()
        },
    )
    .unwrap();

    let backup_path = dir.path().join("quietread-backup.db");
    let exported = db.export_backup(&backup_path).unwrap();
    assert_eq!(exported.book_count, 1);
    assert_eq!(exported.tag_count, 1);
    assert!(backup_path.is_file());

    // 破坏性地清空书架并篡改主题
    engine::delete_book_and_assets(&db, dir.path(), &book.id).unwrap();
    settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            theme: Some("ink".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(books_repo::get_books(&db, &BookQuery::default()).unwrap().is_empty());

    // 非法文件应被拒绝且当前库保持完好
    let invalid_file = dir.path().join("not_a_db.db");
    fs::write(&invalid_file, b"plain text header").unwrap();
    let err = db.import_backup(&invalid_file).unwrap_err();
    assert_eq!(err.code(), "BACKUP_INVALID");
    assert_eq!(settings_repo::get_app_settings(&db).unwrap().theme, "ink");

    // 导入有效备份恢复数据
    let restored = db.import_backup(&backup_path).unwrap();
    assert_eq!(restored.book_count, 1);
    let books = books_repo::get_books(&db, &BookQuery::default()).unwrap();
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].title, "backup_sample");
    let settings = settings_repo::get_app_settings(&db).unwrap();
    assert_eq!(settings.theme, "sepia");
    assert_eq!(settings.font_size, 22.0);
}

#[test]
fn settings_ignored_update_version_roundtrip() {
    let (_dir, db) = setup_temp_env();
    let initial = settings_repo::get_app_settings(&db).unwrap();
    assert_eq!(initial.ignored_update_version, "");

    let updated = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            ignored_update_version: Some(" 1.0.2 ".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(updated.ignored_update_version, "1.0.2");
    assert_eq!(
        settings_repo::get_app_settings(&db)
            .unwrap()
            .ignored_update_version,
        "1.0.2"
    );

    let cleared = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            ignored_update_version: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(cleared.ignored_update_version, "");
}

#[test]
fn encoding_detection_and_streaming_decode() {
    let sample_text = "第一章 烟雨江南\r\n青山隐隐水迢迢，秋尽江南草未凋。中文编码测试。";

    // UTF-8 无 BOM
    let det_utf8 = detect_bytes_encoding(sample_text.as_bytes(), true);
    assert_eq!(det_utf8.encoding, UTF_8);
    assert_eq!(det_utf8.bom_len, 0);

    // UTF-8 有 BOM
    let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
    utf8_bom.extend_from_slice(sample_text.as_bytes());
    let det_bom = detect_bytes_encoding(&utf8_bom, true);
    assert_eq!(det_bom.encoding, UTF_8);
    assert_eq!(det_bom.bom_len, 3);

    // GBK（自动提升为 GB18030 超集）
    let (gbk_bytes, _, _) = GBK.encode(sample_text);
    let det_gbk = detect_bytes_encoding(&gbk_bytes, true);
    assert_eq!(det_gbk.encoding, GB18030);

    // UTF-16LE / UTF-16BE
    let le = encode_utf16(sample_text, false, true);
    assert_eq!(detect_bytes_encoding(&le, true).encoding, UTF_16LE);
    let be = encode_utf16(sample_text, true, true);
    assert_eq!(detect_bytes_encoding(&be, true).encoding, UTF_16BE);

    // 前 150KB 纯 ASCII、后部为 GBK 中文（验证乐观 UTF-8 自动回退重探测）
    let dir = TempDir::new().unwrap();
    let mixed_path = dir.path().join("ascii_then_gbk.txt");
    let mut raw = vec![b'A'; 150 * 1024];
    raw.push(b'\n');
    let (tail_gbk, _, _) = GBK.encode("第二章 后半段中文不能乱码");
    raw.extend_from_slice(&tail_gbk);
    fs::write(&mixed_path, &raw).unwrap();

    let mut file = File::open(&mixed_path).unwrap();
    let mut lines = Vec::new();
    let enc = stream_decode_lines(&mut file, |event| {
        match event {
            Some(line) => lines.push(line.to_string()),
            None => lines.clear(),
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(enc, GB18030);
    assert_eq!(lines.last().map(String::as_str), Some("第二章 后半段中文不能乱码"));
}

#[test]
fn chinese_complex_chapter_splitting() {
    let valid_headings = [
        "楔子",
        "序言 岁月如歌",
        "第一章 初入江湖",
        "第二章：风雨欲来",
        "第三章孤身赴约",
        "卷二 第十二回 暗流涌动",
        "第一千零二十四章 终战",
        "第999节 尾韵",
        "番外一 归途",
        "Chapter 14 Epilogue",
        "尾声",
    ];
    for h in valid_headings {
        assert!(is_chapter_heading(h, None), "应识别为章节标题：{h}");
    }

    let non_headings = [
        "第一章里他说了很多耐人寻味的话。",
        "“第一章你看了吗？”",
        "第一章怎么会这样",
        "这是一个普通的段落，提到第二章的内容。",
    ];
    for line in non_headings {
        assert!(!is_chapter_heading(line, None), "不应误判为章节标题：{line}");
    }

    let dir = TempDir::new().unwrap();
    let cache = dir.path().join("novel.utf8.txt");
    fs::write(
        &cache,
        "一段简洁的内容引子。\n第一章 起点\n内容一。\n卷二 第十二回 转折\n内容二。\n尾声\n全文完。\n",
    )
    .unwrap();
    let (chapters, total_chars) = scan_utf8_file_chapters(&cache, None).unwrap();
    let titles: Vec<&str> = chapters.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["前言", "第一章 起点", "卷二 第十二回 转折", "尾声"]);
    assert!(total_chars > 0);
}

#[test]
fn fallback_section_splitting_for_chapterless_text() {
    let dir = TempDir::new().unwrap();
    let cache = dir.path().join("short.utf8.txt");
    let para = "秋风拂过石阶，院中桂花悄然落满青苔，灯火微明。".repeat(20); // ~480 字/段
    let mut content = String::new();
    for _ in 0..16 {
        content.push_str(&para);
        content.push('\n');
    }
    fs::write(&cache, &content).unwrap();

    let (sections, _) = scan_utf8_file_chapters(&cache, None).unwrap();
    assert!(sections.len() >= 2, "应自动切片为多个小节，实际：{}", sections.len());
    assert_eq!(sections[0].title, "第 1 节");

    let mut rebuilt = String::new();
    for sec in &sections {
        let slice = read_raw_chapter_utf8(&cache, sec.byte_start, sec.byte_end).unwrap();
        rebuilt.push_str(&slice);
    }
    assert_eq!(rebuilt, content);

    // 极端超长无换行单行中文（> 12KB）安全按 UTF-8 字符边界切片
    let long_cache = dir.path().join("long_single_line.utf8.txt");
    let long_line = "漢".repeat(6000); // 18,000 字节
    fs::write(&long_cache, &long_line).unwrap();
    let (long_sections, _) = scan_utf8_file_chapters(&long_cache, None).unwrap();
    assert!(long_sections.len() >= 2);
    let mut long_rebuilt = String::new();
    for sec in &long_sections {
        long_rebuilt.push_str(&read_raw_chapter_utf8(&long_cache, sec.byte_start, sec.byte_end).unwrap());
    }
    assert_eq!(long_rebuilt, long_line);
}

#[test]
fn purify_ads_line_breaks_and_zh_convert() {
    let rule = PurifyRule {
        id: 1,
        name: "去推广".to_string(),
        pattern: r"^.*请记住本书首发.*$".to_string(),
        replacement: String::new(),
        is_regex: true,
        is_enabled: true,
        scope: "global".to_string(),
        book_id: None,
        priority: 1,
        is_builtin: false,
        created_at: 0,
        updated_at: 0,
    };
    let purifier = TextPurifier::compile(&[rule]).unwrap();

    let dir = TempDir::new().unwrap();
    let src = dir.path().join("dirty.txt");
    let cache = dir.path().join("clean.utf8.txt");
    fs::write(
        &src,
        "\u{3000}\u{3000}第一章 初雪\r\n\r\n  请记住本书首发 www.example.com  \r\n\r\n雪落无声，\r\n行人渐稀。\r\nHello\r\nWorld.\r\n",
    )
    .unwrap();

    let out = normalize_txt_to_cache(&src, &cache, &purifier, true, None).unwrap();
    let normalized = fs::read_to_string(&cache).unwrap();
    assert_eq!(out.chapters.len(), 1);
    assert_eq!(normalized, "第一章 初雪\n雪落无声，行人渐稀。\nHello World.\n");

    // 非法正则返回 INVALID_REGEX
    let err = test_single_rule("[未闭合", "", true, "样本").unwrap_err();
    assert_eq!(err.code(), "INVALID_REGEX");

    // 繁简转换
    assert_eq!(ZhConvertMode::T2s.convert("閱讀書籍與繁體字"), "阅读书籍与繁体字");
    assert_eq!(ZhConvertMode::S2t.convert("阅读"), "閱讀");
}

#[test]
fn txt_import_duplicate_slice_read_and_reparse() {
    let (dir, db) = setup_temp_env();
    let src = dir.path().join("《山河录》作者：清风.txt");
    let raw_text = "第一章 启程\r\n\u{3000}\u{3000}清晨薄雾笼罩山谷。\r\n第二章 渡口\r\n\u{3000}\u{3000}一叶扁舟顺流而下。\r\n";
    let (gbk_bytes, _, _) = GBK.encode(raw_text);
    fs::write(&src, &gbk_bytes).unwrap();

    let first = engine::import_single_book(&db, dir.path(), src.to_str().unwrap(), |_| {});
    assert_eq!(first.status, "imported");
    let book = first.book.unwrap();
    assert_eq!(book.title, "山河录");
    assert_eq!(book.author, "清风");
    assert_eq!(book.total_chapters, 2);

    // 重复导入防重
    let dup = engine::import_single_book(&db, dir.path(), src.to_str().unwrap(), |_| {});
    assert_eq!(dup.status, "duplicate");

    // 读取单章字节切片零乱码，并按需转繁体（不修改缓存原文）
    let rec = books_repo::get_book_record(&db, &book.id).unwrap();
    let ch2 = chapters_repo::get_chapter_record(&db, &book.id, 1).unwrap();
    let cache_abs = dir.path().join(&rec.cache_path);
    let paras = read_txt_chapter_paragraphs(
        &cache_abs,
        &ch2.title,
        ch2.byte_start,
        ch2.byte_end,
        ZhConvertMode::None,
    )
    .unwrap();
    assert_eq!(paras, vec!["一叶扁舟顺流而下。"]);

    let trad = read_txt_chapter_paragraphs(
        &cache_abs,
        &ch2.title,
        ch2.byte_start,
        ch2.byte_end,
        ZhConvertMode::S2t,
    )
    .unwrap();
    assert_eq!(trad, vec!["一葉扁舟順流而下。"]);
    assert!(fs::read_to_string(&cache_abs).unwrap().contains("一叶扁舟顺流而下。"));

    // 保存阅读进度后验证状态更新
    let prog = reader_repo::save_reading_progress(
        &db,
        &SaveProgressPayload {
            book_id: book.id.clone(),
            chapter_index: 1,
            scroll_ratio: 0.5,
            anchor_snippet: "一叶扁舟".to_string(),
        },
    )
    .unwrap();
    assert_eq!(prog.chapter_index, 1);
    assert_eq!(
        books_repo::get_book_detail(&db, &book.id)
            .unwrap()
            .summary
            .reading_status,
        "reading"
    );

    // 测试自定义分章正则重解析
    books_repo::update_book_meta(
        &db,
        &book.id,
        &BookMetaPatch {
            chapter_rule_override: Some(Some("^不存在的前缀".to_string())),
            ..Default::default()
        },
    )
    .unwrap();
    let reparsed = engine::reparse_book(&db, dir.path(), &book.id).unwrap();
    assert!(reparsed.used_source_file);
    assert_eq!(reparsed.book.summary.total_chapters, 1);
}

#[test]
fn epub_sanitizer_void_tags_xss_and_path_traversal() {
    let raw = r#"<html><body>
      <p style="font-size:28px;background:#000" class="c" onclick="evil()">繁體廣告詞<br>换&nbsp;行</br></p>
      <hr class="sep">
      <img src="../images/p1.png" alt="a > b" width="999">
      <svg xmlns:xlink="http://www.w3.org/1999/xlink"><image xlink:href="../images/p2.jpg" /></svg>
      <script>window.x = 1;</script>
      <style>p { color: red; }</style>
      <a href="javascript:alert(1)">bad</a>
      <a href="ch2.xhtml#top">ok</a>
    </body></html>"#;

    let preprocessed = preprocess_xhtml(raw);
    assert!(preprocessed.contains("<br />"));
    assert!(preprocessed.contains("<hr class=\"sep\" />"));
    assert!(preprocessed.contains("width=\"999\" />"));
    assert!(!preprocessed.contains("</br>"));

    let purifier = TextPurifier::compile(&[PurifyRule {
        id: 1,
        name: "去广告词".to_string(),
        pattern: "廣告詞".to_string(),
        replacement: String::new(),
        is_regex: false,
        is_enabled: true,
        scope: "global".to_string(),
        book_id: None,
        priority: 1,
        is_builtin: false,
        created_at: 0,
        updated_at: 0,
    }])
    .unwrap();

    let book_id = "0123456789abcdef01234567";
    let res = sanitize_epub_xhtml(raw, book_id, "OEBPS/text/ch1.xhtml", &purifier, ZhConvertMode::T2s)
        .unwrap();

    assert!(res.html.contains("繁体"));
    assert!(!res.html.contains("广告词"));
    assert!(!res.html.contains("font-size"));
    assert!(!res.html.contains("onclick"));
    assert!(!res.html.contains("<script"));
    assert!(!res.html.contains("<style"));
    assert!(!res.html.contains("javascript:"));
    assert!(res.html.contains("http://quietread.localhost/epub/0123456789abcdef01234567/OEBPS/images/p1.png"));
    assert!(res.html.contains("http://quietread.localhost/epub/0123456789abcdef01234567/OEBPS/images/p2.jpg"));
    assert!(res.html.contains("data-epub-href=\"ch2.xhtml#top\""));

    assert_eq!(normalize_epub_path("OEBPS/text", "../../../etc/passwd"), None);
    assert_eq!(normalize_epub_path("", "../etc/passwd"), None);
    assert_eq!(normalize_epub_path("OEBPS/text", r"..\images\a.png"), None);
    assert_eq!(normalize_epub_path("", "/etc/passwd"), None);
}

#[test]
fn epub_sanitizer_handles_missing_xlink_namespace() {
    let raw = r#"<html><body>
      <svg><image xlink:href="../images/legacy-cover.jpg" width="600" height="800"/></svg>
      <p>正文中的示例 xlink:href=keep 不应被改写</p>
    </body></html>"#;
    let book_id = "0123456789abcdef01234567";
    let res = sanitize_epub_xhtml(
        raw,
        book_id,
        "OEBPS/text/cover.xhtml",
        &TextPurifier::default(),
        ZhConvertMode::None,
    )
    .unwrap();
    assert!(res.html.contains(
        "http://quietread.localhost/epub/0123456789abcdef01234567/OEBPS/images/legacy-cover.jpg"
    ));
    assert!(res.html.contains("xlink:href=keep"));
}

#[test]
fn epub_package_parse_nav_ncx_and_image_protocol() {
    let dir = TempDir::new().unwrap();
    let covers_dir = dir.path().join("covers");
    let book_id = "abcdef0123456789abcdef01";

    let epub3_path = dir.path().join("sample3.epub");
    build_sample_epub(&epub3_path, true);
    let parsed3 = parse_epub_package(&epub3_path, &covers_dir, book_id, "fallback", true).unwrap();
    assert_eq!(parsed3.title, "静读测试集");
    assert_eq!(parsed3.author, "测试作者");
    assert!(parsed3.cover_rel_path.is_some());
    assert_eq!(parsed3.chapters.len(), 2);
    assert_eq!(parsed3.chapters[0].title, "第一卷 起风");
    assert_eq!(parsed3.chapters[1].level, 1);
    assert_eq!(parsed3.chapters[1].fragment.as_deref(), Some("sec-2"));

    let epub2_path = dir.path().join("sample2.epub");
    build_sample_epub(&epub2_path, false);
    let parsed2 = parse_epub_package(&epub2_path, &covers_dir, book_id, "fallback", false).unwrap();
    assert_eq!(parsed2.title, "旧版测试集");
    assert_eq!(parsed2.chapters[0].title, "第一章 启程");
    assert_eq!(parsed2.chapters[1].title, "第二章 远行");

    let (_, db) = setup_temp_env();
    let imported = engine::import_single_book(&db, dir.path(), epub3_path.to_str().unwrap(), |_| {});
    assert_eq!(imported.status, "imported");
    let bid = imported.book.unwrap().id;
    let records = chapters_repo::list_chapter_records(&db, &bid).unwrap();
    let target = resolve_epub_relative_target("OEBPS/text/ch1.xhtml", "ch2.xhtml#sec-2", &records);
    assert_eq!(
        target,
        Some(ResolvedEpubTarget {
            chapter_index: 1,
            fragment: Some("sec-2".to_string()),
        })
    );

    // 资源白名单与路径穿越拦截
    let (bytes, mime) = read_epub_image_resource(&epub3_path, "OEBPS/images/cover.png").unwrap();
    assert_eq!(mime, "image/png");
    assert_eq!(&bytes[..4], &[0x89, b'P', b'N', b'G']);
    assert_eq!(
        read_epub_image_resource(&epub3_path, "OEBPS/text/ch1.xhtml"),
        Err(ResourceError::Forbidden)
    );
    assert_eq!(
        read_epub_image_resource(&epub3_path, "../secret.png"),
        Err(ResourceError::Forbidden)
    );
}

#[test]
fn full_text_search_limit_200_unicode_scalar_indices_and_cancel() {
    let (dir, db) = setup_temp_env();
    let src = dir.path().join("search.txt");
    let mut text = String::from("第一章 检索测试\n");
    for i in 0..240 {
        text.push_str(&format!("第{i}行前导𠀀星光落在石桥上。\n"));
    }
    fs::write(&src, &text).unwrap();
    let book = engine::import_single_book(&db, dir.path(), src.to_str().unwrap(), |_| {})
        .book
        .unwrap();

    let conn = db.open_detached_readonly().unwrap();
    let cancel = AtomicBool::new(false);
    let result = execute_book_search(
        &conn,
        dir.path(),
        &SearchQuery {
            book_id: book.id.clone(),
            keyword: "星光".to_string(),
            is_regex: false,
            case_sensitive: false,
            limit: Some(500), // 应被硬限制为 200
        },
        &cancel,
    )
    .unwrap();
    assert_eq!(result.matches.len(), MAX_SEARCH_LIMIT);
    assert!(result.truncated);
    assert!(!result.cancelled);

    // 验证包含 4 字节标量 '𠀀' 时，按 Unicode 标量值索引切分结果精确等于 "星光"
    let first = &result.matches[0];
    let chars: Vec<char> = first.snippet.chars().collect();
    let highlighted: String = chars[first.highlight_start..first.highlight_end].iter().collect();
    assert_eq!(highlighted, "星光");

    // 取消令牌生效
    let cancelled_flag = AtomicBool::new(true);
    let cancelled_res = execute_book_search(
        &conn,
        dir.path(),
        &SearchQuery {
            book_id: book.id.clone(),
            keyword: "星光".to_string(),
            is_regex: false,
            case_sensitive: false,
            limit: None,
        },
        &cancelled_flag,
    )
    .unwrap();
    assert!(cancelled_res.cancelled);
    assert!(cancelled_res.matches.is_empty());

    // 非法正则返回 INVALID_REGEX
    let err = execute_book_search(
        &conn,
        dir.path(),
        &SearchQuery {
            book_id: book.id,
            keyword: "(".to_string(),
            is_regex: true,
            case_sensitive: false,
            limit: None,
        },
        &cancel,
    )
    .unwrap_err();
    assert_eq!(err.code(), "INVALID_REGEX");
}
