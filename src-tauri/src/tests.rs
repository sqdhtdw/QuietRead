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

#[test]
fn db_v1_to_v2_migration_adds_external_source_key() {
    use crate::db::migrations::{run_migrations, CURRENT_SCHEMA_VERSION};
    use rusqlite::{params, Connection};

    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("legacy_v1.db");
    let mut conn = Connection::open(&db_path).unwrap();
    // 构造不含 external_source_key 列的 v1 极简 books 表
    conn.execute_batch(
        "CREATE TABLE books (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            file_hash TEXT NOT NULL UNIQUE
        );
        INSERT INTO books (id, title, file_hash) VALUES ('000000000000000000000001', '旧书', 'hash1');
        PRAGMA user_version = 1;",
    )
    .unwrap();

    run_migrations(&mut conn).unwrap();
    // 再次执行应保持幂等
    run_migrations(&mut conn).unwrap();

    let version: i32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, CURRENT_SCHEMA_VERSION);

    let key: Option<String> = conn
        .query_row(
            "SELECT external_source_key FROM books WHERE id = '000000000000000000000001';",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(key, None);

    // 多条 NULL 外部键允许共存
    conn.execute(
        "INSERT INTO books (id, title, file_hash, external_source_key) VALUES (?1, ?2, ?3, NULL);",
        params!["000000000000000000000002", "本地书", "hash2"],
    )
    .unwrap();
    // 相同非空外部键受部分唯一索引约束
    conn.execute(
        "UPDATE books SET external_source_key = 'tomato:1001' WHERE id = '000000000000000000000001';",
        [],
    )
    .unwrap();
    let dup = conn.execute(
        "UPDATE books SET external_source_key = 'tomato:1001' WHERE id = '000000000000000000000002';",
        [],
    );
    assert!(dup.is_err());
}

#[test]
fn import_or_update_book_preserves_progress_bookmarks_tags_pin_and_cover() {
    use crate::engine::ImportOrUpdateOptions;

    let (dir, db) = setup_temp_env();
    let sample_v1 = dir.path().join("serial_v1.txt");
    fs::write(
        &sample_v1,
        "第一章 初入江湖\n少年背剑出门。\n第二章 风起青萍\n客栈听闻异事。\n",
    )
    .unwrap();

    let imported = engine::import_or_update_book(
        &db,
        dir.path(),
        sample_v1.to_str().unwrap(),
        ImportOrUpdateOptions {
            external_source_key: Some("tomato:7318247498772674083"),
            match_by_source_path: false,
            source_path_override: Some(""),
        },
        |_| {},
    );
    assert_eq!(imported.status, "imported");
    let book = imported.book.unwrap();
    assert_eq!(
        book.external_source_key.as_deref(),
        Some("tomato:7318247498772674083")
    );
    assert_eq!(book.total_chapters, 2);

    // 写入阅读进度、书签、标签、置顶、自定义书名与自定义封面
    reader_repo::save_reading_progress(
        &db,
        &SaveProgressPayload {
            book_id: book.id.clone(),
            chapter_index: 1,
            scroll_ratio: 0.45,
            anchor_snippet: "客栈听闻异事。".to_string(),
        },
    )
    .unwrap();
    reader_repo::create_bookmark(
        &db,
        &CreateBookmarkPayload {
            book_id: book.id.clone(),
            chapter_index: 1,
            scroll_ratio: 0.45,
            excerpt: "客栈听闻异事。".to_string(),
            note: Some("伏笔".to_string()),
        },
    )
    .unwrap();
    let tag = tags_repo::create_tag(&db, "追更").unwrap();
    tags_repo::set_book_tags(&db, &book.id, &[tag.id]).unwrap();
    books_repo::toggle_book_pin(&db, &book.id).unwrap();
    books_repo::update_book_meta(
        &db,
        &book.id,
        &BookMetaPatch {
            title: Some("我的自定义书名".to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    let covers_dir = dir.path().join("covers");
    fs::create_dir_all(&covers_dir).unwrap();
    let custom_cover_rel = format!("covers/{}.jpg", book.id);
    fs::write(dir.path().join(&custom_cover_rel), b"custom-cover-bytes").unwrap();
    db.with_write(|conn| {
        conn.execute(
            "UPDATE books SET cover_path = ?1 WHERE id = ?2;",
            rusqlite::params![custom_cover_rel, book.id],
        )?;
        Ok(())
    })
    .unwrap();

    // 哈希未变时直接返回 up_to_date
    let same = engine::import_or_update_book(
        &db,
        dir.path(),
        sample_v1.to_str().unwrap(),
        ImportOrUpdateOptions {
            external_source_key: Some("tomato:7318247498772674083"),
            match_by_source_path: false,
            source_path_override: Some(""),
        },
        |_| {},
    );
    assert_eq!(same.status, "up_to_date");

    // 写入追加章节的新版本并按 external_source_key 覆盖更新
    let sample_v2 = dir.path().join("serial_v2.txt");
    fs::write(
        &sample_v2,
        "第一章 初入江湖\n少年背剑出门。\n第二章 风起青萍\n客栈听闻异事。\n第三章 夜雨刀声\n长街决战。\n第四章 黎明将至\n重整行装。\n",
    )
    .unwrap();
    let updated = engine::import_or_update_book(
        &db,
        dir.path(),
        sample_v2.to_str().unwrap(),
        ImportOrUpdateOptions {
            external_source_key: Some("tomato:7318247498772674083"),
            match_by_source_path: false,
            source_path_override: Some(""),
        },
        |_| {},
    );
    assert_eq!(updated.status, "updated");
    let updated_book = updated.book.unwrap();
    assert_eq!(updated_book.id, book.id);
    assert_eq!(updated_book.total_chapters, 4);
    assert_eq!(updated_book.title, "我的自定义书名");
    assert!(updated_book.is_pinned);
    assert_eq!(updated_book.tag_ids, vec![tag.id]);
    assert!(updated_book.cover_url.is_some());

    let progress = reader_repo::get_reading_progress(&db, &book.id).unwrap();
    assert_eq!(progress.chapter_index, 1);
    assert!((progress.scroll_ratio - 0.45).abs() < 1e-6);
    assert_eq!(progress.anchor_snippet, "客栈听闻异事。");

    let bookmarks = reader_repo::list_bookmarks(&db, &book.id).unwrap();
    assert_eq!(bookmarks.len(), 1);
    assert_eq!(bookmarks[0].note, "伏笔");
    assert_eq!(
        fs::read(dir.path().join(format!("covers/{}.jpg", book.id))).unwrap(),
        b"custom-cover-bytes"
    );

    // 监听目录场景：按同源文件路径覆盖追更
    let watched_file = dir.path().join("watched_novel.txt");
    fs::write(&watched_file, "第一章 起\n内容一。\n").unwrap();
    let first = engine::import_or_update_book(
        &db,
        dir.path(),
        watched_file.to_str().unwrap(),
        ImportOrUpdateOptions {
            external_source_key: None,
            match_by_source_path: true,
            source_path_override: None,
        },
        |_| {},
    );
    assert_eq!(first.status, "imported");
    let first_id = first.book.unwrap().id;

    fs::write(&watched_file, "第一章 起\n内容一。\n第二章 承\n内容二。\n").unwrap();
    let second = engine::import_or_update_book(
        &db,
        dir.path(),
        watched_file.to_str().unwrap(),
        ImportOrUpdateOptions {
            external_source_key: None,
            match_by_source_path: true,
            source_path_override: None,
        },
        |_| {},
    );
    assert_eq!(second.status, "updated");
    let second_book = second.book.unwrap();
    assert_eq!(second_book.id, first_id);
    assert_eq!(second_book.total_chapters, 2);
}

#[test]
fn tomato_provider_deserialization_and_same_clock_selection() {
    use crate::provider::tomato::{
        parse_job_snapshot, parse_preview_response, parse_search_response,
        select_best_library_file, RemoteLibraryRow,
    };
    use crate::provider::RemoteJobState;
    use serde_json::json;

    // 缺少 official-api feature 应返回可读错误
    let tmp_provider_dir = tempfile::tempdir().unwrap();
    let _provider = crate::provider::tomato::TomatoProvider::new(tmp_provider_dir.path().to_path_buf());
    let no_api = json!({ "items": [], "error": "search requires `official-api` feature" });
    let err = parse_search_response(&no_api).unwrap_err();
    assert!(err.to_string().contains("official-api"));

    // 数字 book_id、缺失顶层 title 与松散 raw 字段应容错解析
    let search_json = json!({
        "items": [
            {
                "book_id": 7318247498772674083u64,
                "title": null,
                "author": "佚名",
                "raw": {
                    "book_name": "山河志",
                    "abstract": "一段悠远的故事。",
                    "word_number": 1250000,
                    "creation_status": "1",
                    "category": "历史"
                }
            },
            {
                "book_id": "",
                "title": "无效项"
            }
        ]
    });
    let items = parse_search_response(&search_json).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].external_source_key, "tomato:7318247498772674083");
    assert_eq!(items[0].title, "山河志");
    assert_eq!(items[0].status_text.as_deref(), Some("连载中"));
    assert_eq!(items[0].word_count_text.as_deref(), Some("125.0 万字"));
    assert_eq!(items[0].category.as_deref(), Some("历史"));
    assert_eq!(items[0].summary.as_deref(), Some("一段悠远的故事。"));

    // 预览缺省字段回退
    let (preview, cover_rel) = parse_preview_response(
        &json!({
            "book_name": "山河志",
            "original_book_name": "山河志",
            "chapter_count": 320,
            "finished": false,
            "cover_url": "/api/preview-cover/0123456789abcdef0123456789abcdef01234567"
        }),
        "7318247498772674083",
    );
    assert_eq!(preview.book_id, "7318247498772674083");
    assert_eq!(preview.original_title, None);
    assert_eq!(preview.chapter_count, 320);
    assert_eq!(preview.finished, Some(false));
    assert!(cover_rel.is_some());

    // 任务快照解析（含 PascalCase save_phase、进度百分比与交互候选项）
    let jobs_json = json!({
        "items": [
            {
                "id": 9,
                "book_id": "123",
                "title": "山河志",
                "state": "running",
                "created_ms": 1_700_000_010_000u64,
                "progress": {
                    "group_done": 2,
                    "group_total": 4,
                    "saved_chapters": 50,
                    "chapter_total": 200,
                    "save_phase": "TextSave"
                },
                "book_name_options": [{ "label": "主名", "value": "山河志" }],
                "format_options": [{ "label": "EPUB", "value": "epub" }]
            }
        ]
    });
    let snap = parse_job_snapshot(&jobs_json, 9);
    assert_eq!(snap.state, RemoteJobState::Running);
    assert_eq!(snap.percent, 25);
    assert_eq!(snap.created_ms, 1_700_000_010_000u64);
    assert_eq!(snap.book_name_options, vec!["山河志"]);
    assert_eq!(snap.format_options, vec!["epub"]);
    assert_eq!(parse_job_snapshot(&jobs_json, 999).state, RemoteJobState::Missing);

    // 同源时钟匹配：模拟服务端时钟落后本地数小时，依然严格依据 created_ms - 2000 选出正确成品
    let remote_created = 1_600_000_010_000u64;
    let rows = vec![
        RemoteLibraryRow {
            kind: "file".to_string(),
            name: "无关旧书.epub".to_string(),
            rel_path: "无关旧书.epub".to_string(),
            ext: "epub".to_string(),
            size: 1024,
            modified_ms: Some(1_600_000_000_000),
        },
        RemoteLibraryRow {
            kind: "file".to_string(),
            name: "山河志.txt".to_string(),
            rel_path: "山河志.txt".to_string(),
            ext: "txt".to_string(),
            size: 2048,
            modified_ms: Some(1_600_000_012_000),
        },
        RemoteLibraryRow {
            kind: "file".to_string(),
            name: "山河志.epub".to_string(),
            rel_path: "山河志.epub".to_string(),
            ext: "epub".to_string(),
            size: 4096,
            modified_ms: Some(1_600_000_011_500),
        },
    ];
    let hints = vec!["山河志".to_string()];
    let picked = select_best_library_file(&rows, "123", &hints, "epub", remote_created).unwrap();
    assert_eq!(picked.name, "山河志.epub");

    // 无新鲜文件且书名不匹配时不应误选无关旧书
    let unrelated = vec![rows[0].clone()];
    assert!(select_best_library_file(&unrelated, "123", &hints, "epub", remote_created).is_none());
}

#[test]
fn watch_folder_candidate_filter_ignores_temp_files() {
    use crate::system::watcher::is_candidate_book_path;
    use std::path::Path;

    assert!(is_candidate_book_path(Path::new("C:/books/novel.epub")));
    assert!(is_candidate_book_path(Path::new("C:/books/novel.TXT")));
    assert!(!is_candidate_book_path(Path::new("C:/books/novel.epub.crdownload")));
    assert!(!is_candidate_book_path(Path::new("C:/books/novel.txt.part")));
    assert!(!is_candidate_book_path(Path::new("C:/books/novel.tmp")));
    assert!(!is_candidate_book_path(Path::new("C:/books/.hidden.epub")));
    assert!(!is_candidate_book_path(Path::new("C:/books/~lock.txt")));
    assert!(!is_candidate_book_path(Path::new("C:/books/readme.pdf")));
}

#[test]
fn dpapi_secret_encrypt_decrypt_roundtrip_and_fallback() {
    use crate::system::secret::{decrypt_secret, encrypt_secret, is_encrypted_secret};

    // 空串保持原样
    assert_eq!(encrypt_secret("").unwrap(), "");
    assert_eq!(decrypt_secret(""), "");

    // 合法密码往返（Windows 下必须带 dpapi_hex: 前缀且不含明文）
    let raw = "QuietRead#Secret_2026!中文";
    let encrypted = encrypt_secret(raw).unwrap();
    #[cfg(windows)]
    {
        assert!(is_encrypted_secret(&encrypted));
        assert!(!encrypted.contains(raw));
    }
    assert_eq!(decrypt_secret(&encrypted), raw);

    // 历史明文兼容直接读取
    assert_eq!(decrypt_secret("legacy-plain-pass"), "legacy-plain-pass");

    // 损坏密文与非法十六进制均安全降级为空串
    assert_eq!(decrypt_secret("dpapi_hex:not-valid-hex"), "");
    assert_eq!(decrypt_secret("dpapi_hex:abc"), "");
    assert_eq!(decrypt_secret("dpapi_hex:deadbeef01020304"), "");
    assert_eq!(decrypt_secret("dpapi_hex:"), "");
}

#[test]
fn export_backup_strips_tomato_password_without_affecting_live_db() {
    use crate::system::secret::is_encrypted_secret;
    use rusqlite::{Connection, OptionalExtension};

    let (dir, db) = setup_temp_env();
    let secret_value = "SuperSecretTomatoPwd_9527";
    settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            theme: Some("sage".to_string()),
            tomato_password: Some(secret_value.to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    // 原库内存读取应还原明文，底层 SQLite 存储值在 Windows 下应为 DPAPI 密文
    assert_eq!(
        settings_repo::get_app_settings(&db).unwrap().tomato_password,
        secret_value
    );
    let stored_raw: String = db
        .with_read(|conn| {
            let val = conn.query_row(
                "SELECT value FROM app_settings WHERE key = 'tomatoPassword';",
                [],
                |row| row.get(0),
            )?;
            Ok(val)
        })
        .unwrap();
    let stored_decoded: String = serde_json::from_str(&stored_raw).unwrap();
    #[cfg(windows)]
    {
        assert!(is_encrypted_secret(&stored_decoded));
        assert!(!stored_raw.contains(secret_value));
    }

    // 导出备份：备份表中不应存在 tomatoPassword 键，且文件原始字节不含明文或原密文
    let backup_path = dir.path().join("sanitized-backup.db");
    db.export_backup(&backup_path).unwrap();

    let backup_conn = Connection::open(&backup_path).unwrap();
    let backup_entry: Option<String> = backup_conn
        .query_row(
            "SELECT value FROM app_settings WHERE key = 'tomatoPassword';",
            [],
            |row| row.get(0),
        )
        .optional()
        .unwrap();
    assert!(backup_entry.is_none());
    drop(backup_conn);

    let raw_bytes = fs::read(&backup_path).unwrap();
    assert!(!raw_bytes.windows(secret_value.len()).any(|w| w == secret_value.as_bytes()));
    assert!(!raw_bytes.windows(b"tomatoPassword".len()).any(|w| w == b"tomatoPassword"));
    assert!(!raw_bytes.windows(b"dpapi_hex:".len()).any(|w| w == b"dpapi_hex:"));

    // 原库读取不受影响
    assert_eq!(
        settings_repo::get_app_settings(&db).unwrap().tomato_password,
        secret_value
    );

    // 恢复不含密码的脱敏备份应正常通过且密码安全为空串
    db.import_backup(&backup_path).unwrap();
    let restored = settings_repo::get_app_settings(&db).unwrap();
    assert_eq!(restored.theme, "sage");
    assert_eq!(restored.tomato_password, "");
}

#[test]
fn windows_kill_on_close_job_create_and_drop() {
    use crate::provider::tomato::KillOnCloseJob;

    let job = KillOnCloseJob::create().expect("创建 KillOnCloseJob 失败");
    drop(job);
}

#[test]
fn epub_preprocess_handles_multibyte_chinese_inside_comment_and_declaration() {
    use crate::engine::html_sanitizer::preprocess_xhtml;

    // 精准覆盖原 strip_doctype 中 i + 9 落入多字节中文 '以'（3 字节）内部的全部字节相位
    for pad in 0..=6 {
        let prefix = "a".repeat(pad);
        let samples = [
            format!("<!DOCTYPE html><html><body>{prefix}<!-- 章节以测试 --><p>正文</p></body></html>"),
            format!("<html><body>{prefix}<!--以下为正文说明--><br><p>内容</p></body></html>"),
            format!("<html><body>{prefix}<!以非标准声明><p>内容</p></body></html>"),
            format!("<html><body>{prefix}<!-- <!DOCTYPE html> 以保留注释 --><p>内容</p></body></html>"),
            format!("<html><body>{prefix}<![CDATA[以<!DOCTYPE html>保留]]><p>内容</p></body></html>"),
            format!(
                "<html><body>{prefix}<!-- 章节以 --><svg><image xlink:href=\"../images/以.png\" /></svg></body></html>"
            ),
        ];
        for html in &samples {
            let processed = preprocess_xhtml(html);
            assert!(processed.contains("内容") || processed.contains("正文") || processed.contains("href="));
        }
        let with_doctype = preprocess_xhtml(&samples[0]);
        assert!(!with_doctype.contains("<!DOCTYPE"));
        assert!(with_doctype.contains("<!-- 章节以测试 -->"));
        let comment_doctype = preprocess_xhtml(&samples[3]);
        assert!(comment_doctype.contains("<!-- <!DOCTYPE html> 以保留注释 -->"));
        let cdata_doctype = preprocess_xhtml(&samples[4]);
        assert!(cdata_doctype.contains("<![CDATA[以<!DOCTYPE html>保留]]>"));
    }
}

#[test]
fn txt_long_single_line_multibyte_fallback_and_title_inference() {
    use crate::engine::txt::{infer_title_and_author, read_txt_chapter_paragraphs};
    use crate::engine::converter::ZhConvertMode;
    use std::path::Path;

    let (title, author) = infer_title_and_author(Path::new("C:/books/《以梦为马》作者：林清.txt"));
    assert_eq!(title, "以梦为马");
    assert_eq!(author, "林清");

    let (dir, db) = setup_temp_env();
    // 构造超过 12,000 字节且无换行的纯多字节中文 '以' 文本（1 字符 = 3 字节，确保触发 floor_char_boundary 对齐）
    let long_line = format!("a{}", "以".repeat(5_000));
    let txt_path = dir.path().join("long_multibyte.txt");
    fs::write(&txt_path, &long_line).unwrap();

    let imported = engine::import_single_book(&db, dir.path(), txt_path.to_str().unwrap(), |_| {});
    assert_eq!(imported.status, "imported");
    let book = imported.book.unwrap();
    assert!(book.total_chapters >= 2);

    let record = books_repo::get_book_record(&db, &book.id).unwrap();
    let cache_abs = dir.path().join(&record.cache_path);
    let mut rebuilt = String::new();
    for idx in 0..book.total_chapters {
        let ch = chapters_repo::get_chapter_record(&db, &book.id, idx).unwrap();
        let paras = read_txt_chapter_paragraphs(
            &cache_abs,
            &ch.title,
            ch.byte_start,
            ch.byte_end,
            ZhConvertMode::None,
        )
        .unwrap();
        for p in paras {
            rebuilt.push_str(&p);
        }
    }
    assert_eq!(rebuilt, long_line);
}

#[test]
fn watch_folder_scan_isolates_corrupt_file_and_imports_multibyte_epub() {
    use crate::system::watcher::scan_directory_files;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    let (dir, db) = setup_temp_env();
    let watch_dir = dir.path().join("watch");
    fs::create_dir_all(&watch_dir).unwrap();

    // 1. 含多字节中文注释边界（精确在 1100 字节处触发原 i + 9 落入 '以' 内部）的有效 EPUB
    let epub_path = watch_dir.join("comment_boundary.epub");
    let file = File::create(&epub_path).unwrap();
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();
    zip.start_file("META-INF/container.xml", opts).unwrap();
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#,
    )
    .unwrap();
    zip.start_file("OEBPS/content.opf", opts).unwrap();
    zip.write_all(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.0" xmlns="http://www.idpf.org/2007/opf">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>边界测试书</dc:title>
    <dc:creator>测试作者</dc:creator>
  </metadata>
  <manifest>
    <item id="ch1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="ch1"/></spine>
</package>"#
            .as_bytes(),
    )
    .unwrap();
    let filler = "x".repeat(980);
    let ch_xhtml = format!(
        "<!DOCTYPE html><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>第一章</title></head><body><p>{filler}</p><!-- 章以测试边界 --><p>正文内容正常导入。</p></body></html>"
    );
    zip.start_file("OEBPS/ch1.xhtml", opts).unwrap();
    zip.write_all(ch_xhtml.as_bytes()).unwrap();
    zip.finish().unwrap();

    // 2. 有效中文 TXT
    fs::write(
        watch_dir.join("valid_novel.txt"),
        "第一章 山风\n林间清风徐来。\n",
    )
    .unwrap();

    // 3. 损坏 EPUB（应隔离计入 failed，不中断其余文件）
    fs::write(watch_dir.join("broken.epub"), b"not a valid zip archive").unwrap();

    // 4. 临时下载后缀（应完全忽略）
    fs::write(watch_dir.join("downloading.epub.crdownload"), b"partial").unwrap();

    let (summary, event) = scan_directory_files(&db, dir.path(), watch_dir.to_str().unwrap()).unwrap();
    assert_eq!(summary.scanned, 3);
    assert_eq!(summary.imported, 2);
    assert_eq!(summary.updated, 0);
    assert_eq!(summary.skipped, 0);
    assert_eq!(summary.failed, 1);
    assert!(event.is_some());
    assert_eq!(books_repo::get_books(&db, &BookQuery::default()).unwrap().len(), 2);
}

#[test]
fn startup_log_creates_parent_sanitizes_newlines_and_rotates() {
    use crate::system::startup_log::append_log_to_path;

    let dir = TempDir::new().expect("create temp dir");
    let log_path = dir.path().join("logs").join("startup.log");

    append_log_to_path(&log_path, "ERROR", "setup.open_db", "line1\r\nline2", 1024);
    append_log_to_path(&log_path, "WARN", "setup.tray", "tray unavailable", 1024);

    let content = fs::read_to_string(&log_path).expect("read startup log");
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("[ERROR] [setup.open_db] line1  line2"));
    assert!(lines[0].starts_with("[20") && lines[0].contains("Z] [ERROR]"));
    assert!(lines[1].contains("[WARN] [setup.tray] tray unavailable"));

    // 触发超过上限的简单轮转，确认旧日志归档到 startup.log.1 且新日志写入当前文件
    append_log_to_path(&log_path, "ERROR", "panic", "after rotate", 16);
    let rotated = dir.path().join("logs").join("startup.log.1");
    assert!(rotated.is_file());
    let fresh = fs::read_to_string(&log_path).expect("read rotated current log");
    assert!(fresh.contains("[ERROR] [panic] after rotate"));
    assert!(!fresh.contains("setup.tray"));
}

#[test]
fn db_v2_to_v3_migration_creates_highlights_and_daily_stats_tables() {
    use crate::db::migrations::{run_migrations, CURRENT_SCHEMA_VERSION};
    use rusqlite::Connection;

    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    conn.execute_batch(
        "CREATE TABLE books (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            external_source_key TEXT
        );
        PRAGMA user_version = 2;",
    )
    .expect("seed v2 schema");

    run_migrations(&mut conn).expect("migrate v2 to v3");
    run_migrations(&mut conn).expect("migration v3 should be idempotent");

    let version: i32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .expect("read user_version");
    assert_eq!(version, CURRENT_SCHEMA_VERSION);
    assert!(version >= 3);

    let tables: HashSet<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table';")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(tables.contains("book_highlights"));
    assert!(tables.contains("daily_reading_stats"));

    let index_count: i64 = conn
        .query_row(
            "SELECT COUNT(1) FROM sqlite_master WHERE type = 'index' AND name = 'idx_book_highlights_book_chapter';",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(index_count, 1);

    // 验证 daily_reading_stats 写入约束
    conn.execute(
        "INSERT INTO daily_reading_stats (stat_date, duration_seconds, chapters_read, updated_at)
         VALUES ('2026-12-11', 600, 3, 1700000000000);",
        [],
    )
    .expect("insert daily reading stats");
}

#[test]
fn book_highlights_crud_and_cascade_on_book_delete() {
    use crate::models::CreateHighlightPayload;

    let (dir, db) = setup_temp_env();
    let sample_path = dir.path().join("hl_book.txt");
    fs::write(
        &sample_path,
        "第一章 夜雨\n窗外细雨绵绵，灯光柔和地洒在旧书页上。\n\n第二章 晨光\n清晨微风吹散薄雾。\n",
    )
    .expect("write sample txt");

    let imported =
        engine::import_single_book(&db, dir.path(), sample_path.to_str().unwrap(), |_| {});
    let book_id = imported.book.expect("book summary").id;

    // 校验空摘录与非法颜色被拒绝
    assert!(reader_repo::create_book_highlight(
        &db,
        &CreateHighlightPayload {
            book_id: book_id.clone(),
            chapter_index: 0,
            quote_text: "   ".to_string(),
            prefix_context: String::new(),
            suffix_context: String::new(),
            color: "amber".to_string(),
            note: None,
        },
    )
    .is_err());
    assert!(reader_repo::create_book_highlight(
        &db,
        &CreateHighlightPayload {
            book_id: book_id.clone(),
            chapter_index: 0,
            quote_text: "细雨绵绵".to_string(),
            prefix_context: "窗外".to_string(),
            suffix_context: "，灯光".to_string(),
            color: "purple".to_string(),
            note: None,
        },
    )
    .is_err());

    // 创建两条高亮
    let h1 = reader_repo::create_book_highlight(
        &db,
        &CreateHighlightPayload {
            book_id: book_id.clone(),
            chapter_index: 0,
            quote_text: "细雨绵绵".to_string(),
            prefix_context: "窗外".to_string(),
            suffix_context: "，灯光柔和".to_string(),
            color: "amber".to_string(),
            note: Some("初读印象".to_string()),
        },
    )
    .expect("create highlight 1");
    assert_eq!(h1.id.len(), 24);
    assert_eq!(h1.color, "amber");
    assert_eq!(h1.note, "初读印象");

    let h2 = reader_repo::create_book_highlight(
        &db,
        &CreateHighlightPayload {
            book_id: book_id.clone(),
            chapter_index: 1,
            quote_text: "微风吹散薄雾".to_string(),
            prefix_context: "清晨".to_string(),
            suffix_context: "。".to_string(),
            color: "sage".to_string(),
            note: None,
        },
    )
    .expect("create highlight 2");

    let list = reader_repo::list_book_highlights(&db, &book_id).expect("list highlights");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, h1.id);
    assert_eq!(list[1].id, h2.id);

    // 更新颜色与批注
    let updated = reader_repo::update_book_highlight(&db, &h1.id, Some("rose"), Some("二刷修订"))
        .expect("update highlight");
    assert_eq!(updated.color, "rose");
    assert_eq!(updated.note, "二刷修订");

    // 单条删除
    reader_repo::delete_book_highlight(&db, &h1.id).expect("delete highlight 1");
    assert_eq!(
        reader_repo::list_book_highlights(&db, &book_id)
            .expect("list after delete")
            .len(),
        1
    );

    // 删书时应级联清理剩余高亮
    books_repo::delete_book_record(&db, &book_id).expect("delete book");
    let remaining: i64 = db
        .with_read(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(1) FROM book_highlights WHERE book_id = ?1;",
                rusqlite::params![book_id],
                |row| row.get(0),
            )?)
        })
        .expect("count remaining highlights");
    assert_eq!(remaining, 0);
}

#[test]
fn reader_mode_and_auto_read_settings_clamp_and_reset() {
    let (_dir, db) = setup_temp_env();
    let defaults = settings_repo::get_app_settings(&db).expect("read default settings");
    assert_eq!(defaults.reading_mode, "scroll");
    assert_eq!(defaults.auto_scroll_speed, 48.0);
    assert_eq!(defaults.auto_flip_interval_sec, 8);

    // 非法阅读模式报错
    assert!(settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            reading_mode: Some("invalid".to_string()),
            ..Default::default()
        },
    )
    .is_err());

    // 合法更新与上下界钳制
    let saved = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            reading_mode: Some("paginated-dual".to_string()),
            auto_scroll_speed: Some(999.0),
            auto_flip_interval_sec: Some(1),
            ..Default::default()
        },
    )
    .expect("save reading settings");
    assert_eq!(saved.reading_mode, "paginated-dual");
    assert_eq!(saved.auto_scroll_speed, 240.0);
    assert_eq!(saved.auto_flip_interval_sec, 2);

    // 重置默认排版时恢复 readingMode 为 scroll，但保留自动阅读速度与翻页间隔
    let reset = settings_repo::reset_reader_settings(&db).expect("reset reader settings");
    assert_eq!(reset.reading_mode, "scroll");
    assert_eq!(reset.page_turn_mode, "scroll");
    assert_eq!(reset.auto_scroll_speed, 240.0);
    assert_eq!(reset.auto_flip_interval_sec, 2);
}

#[test]
fn page_turn_mode_settings_fallback_validation_and_reset() {
    let (_dir, db) = setup_temp_env();

    // 1. 反序列化缺少 pageTurnMode 字段的旧版 JSON 时安全回退到默认值
    let mut legacy_json =
        serde_json::to_value(crate::models::AppSettings::default()).expect("serialize defaults");
    legacy_json
        .as_object_mut()
        .expect("settings json object")
        .remove("pageTurnMode");
    let parsed: crate::models::AppSettings =
        serde_json::from_value(legacy_json).expect("deserialize legacy settings without pageTurnMode");
    assert_eq!(parsed.page_turn_mode, crate::models::default_page_turn_mode());

    // 2. 老库仅存 readingMode = paginated-dual 且缺失 pageTurnMode 键时自动平滑推导为 slide
    let legacy_saved = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            reading_mode: Some("paginated-dual".to_string()),
            ..Default::default()
        },
    )
    .expect("save legacy readingMode");
    assert_eq!(legacy_saved.reading_mode, "paginated-dual");
    assert_eq!(legacy_saved.page_turn_mode, "slide");

    // 3. 非法翻页模式报错
    assert!(settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            page_turn_mode: Some("flip3d".to_string()),
            ..Default::default()
        },
    )
    .is_err());

    // 4. 合法更新为 curl 并持久化，重置阅读设置后恢复平台默认
    let curl_saved = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            page_turn_mode: Some("curl".to_string()),
            ..Default::default()
        },
    )
    .expect("save curl pageTurnMode");
    assert_eq!(curl_saved.page_turn_mode, "curl");

    let reset = settings_repo::reset_reader_settings(&db).expect("reset reader settings");
    assert_eq!(reset.page_turn_mode, crate::models::default_page_turn_mode());
}

#[test]
fn reading_stats_heartbeat_accumulation_and_streak_boundaries() {
    use crate::db::reader_repo::{
        days_from_civil, format_date_from_days, get_reading_stats_as_of,
        record_reading_heartbeat_on_date,
    };

    let (dir, db) = setup_temp_env();
    let today = days_from_civil(2026, 12, 11);
    let today_str = format_date_from_days(today);
    let yesterday_str = format_date_from_days(today - 1);
    let two_days_ago_str = format_date_from_days(today - 2);
    let old_day_str = format_date_from_days(today - 20);

    // 20 天前历史记录应计入累计总时长，但不出现在近 14 天窗口中
    record_reading_heartbeat_on_date(&db, &old_day_str, 180, 1).expect("record old day");
    // 昨日与前日连续阅读（同时验证单次心跳上限钳制为 300s、0/负数被忽略）
    record_reading_heartbeat_on_date(&db, &two_days_ago_str, 999, 2).expect("record t-2 clamped");
    record_reading_heartbeat_on_date(&db, &yesterday_str, 120, 1).expect("record t-1 first");
    record_reading_heartbeat_on_date(&db, &yesterday_str, 90, 1).expect("record t-1 second");
    record_reading_heartbeat_on_date(&db, &yesterday_str, -30, 0).expect("ignore negative");

    // 标记一本书为已读完
    let book_path = dir.path().join("finished.txt");
    fs::write(&book_path, "第一章 终章\n完结撒花。\n").expect("write txt");
    let imported =
        engine::import_single_book(&db, dir.path(), book_path.to_str().unwrap(), |_| {});
    let book_id = imported.book.expect("book summary").id;
    books_repo::update_book_meta(
        &db,
        &book_id,
        &BookMetaPatch {
            reading_status: Some("finished".to_string()),
            ..Default::default()
        },
    )
    .expect("mark finished");

    // 边界 1：今日未读，但昨日与前日已读 -> 保留连续 2 天不提前清零
    let before_today = get_reading_stats_as_of(&db, today).expect("stats before today");
    assert_eq!(before_today.today_seconds, 0);
    assert_eq!(before_today.total_seconds, 180 + 300 + 210);
    assert_eq!(before_today.current_streak_days, 2);
    assert_eq!(before_today.finished_books_count, 1);
    assert_eq!(before_today.last_14_days.len(), 14);
    assert_eq!(before_today.last_14_days[11].duration_seconds, 300);
    assert_eq!(before_today.last_14_days[12].duration_seconds, 210);
    assert_eq!(before_today.last_14_days[12].chapters_read, 2);
    assert_eq!(before_today.last_14_days[13].date, today_str);
    assert_eq!(before_today.last_14_days[13].duration_seconds, 0);

    // 边界 2：今日产生阅读累加 -> 连续天数推进为 3 天
    record_reading_heartbeat_on_date(&db, &today_str, 45, 0).expect("record today 1");
    record_reading_heartbeat_on_date(&db, &today_str, 75, 1).expect("record today 2");
    let after_today = get_reading_stats_as_of(&db, today).expect("stats after today");
    assert_eq!(after_today.today_seconds, 120);
    assert_eq!(after_today.total_seconds, 180 + 300 + 210 + 120);
    assert_eq!(after_today.current_streak_days, 3);

    // 边界 3：间隔一整天未读（以 today + 2 查询）-> 断签归零
    let after_gap = get_reading_stats_as_of(&db, today + 2).expect("stats after gap");
    assert_eq!(after_gap.today_seconds, 0);
    assert_eq!(after_gap.current_streak_days, 0);
}

#[test]
fn mini_window_and_system_theme_settings_defaults_clamp_and_roundtrip() {
    let (_dir, db) = setup_temp_env();
    let d = settings_repo::get_app_settings(&db).expect("read defaults");
    assert_eq!(d.mini_window_width, 420);
    assert_eq!(d.mini_window_height, 260);
    assert_eq!(d.mini_window_opacity, 90);
    assert!(d.mini_window_always_on_top);
    assert!(!d.follow_system_theme);
    assert_eq!(d.day_theme, "paper");
    assert_eq!(d.night_theme, "ink");

    // 非法日间/夜间主题应拒绝
    assert!(settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            day_theme: Some("ink".to_string()),
            ..Default::default()
        },
    )
    .is_err());
    assert!(settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            night_theme: Some("neon".to_string()),
            ..Default::default()
        },
    )
    .is_err());

    // 下界/上界钳制与主题跟随持久化
    let low = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            mini_window_width: Some(120),
            mini_window_height: Some(80),
            mini_window_opacity: Some(10),
            mini_window_always_on_top: Some(false),
            follow_system_theme: Some(true),
            day_theme: Some("sage".to_string()),
            night_theme: Some("ink".to_string()),
            ..Default::default()
        },
    )
    .expect("save low clamped values");
    assert_eq!(low.mini_window_width, 280);
    assert_eq!(low.mini_window_height, 160);
    assert_eq!(low.mini_window_opacity, 30);
    assert!(!low.mini_window_always_on_top);
    assert!(low.follow_system_theme);
    assert_eq!(low.day_theme, "sage");
    assert_eq!(low.night_theme, "ink");

    let high = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            mini_window_width: Some(1400),
            mini_window_height: Some(1000),
            mini_window_opacity: Some(150),
            ..Default::default()
        },
    )
    .expect("save high clamped values");
    assert_eq!(high.mini_window_width, 900);
    assert_eq!(high.mini_window_height, 720);
    assert_eq!(high.mini_window_opacity, 100);

    // 重新读取确认持久化往返一致，且 reset_reader_settings 仅关闭 followSystemTheme 而保留小窗偏好
    let reloaded = settings_repo::get_app_settings(&db).expect("reload settings");
    assert_eq!(reloaded, high);
    let reset = settings_repo::reset_reader_settings(&db).expect("reset reader settings");
    assert!(!reset.follow_system_theme);
    assert_eq!(reset.mini_window_width, 900);
    assert_eq!(reset.mini_window_height, 720);
    assert_eq!(reset.mini_window_opacity, 100);
    assert!(!reset.mini_window_always_on_top);
}

#[test]
fn provider_mock_http_full_e2e_auth_queue_backoff_and_serial_update() {
    use crate::models::{CreateHighlightPayload, SaveProgressPayload};
    use crate::provider::{DownloadJobState, ProviderManager};
    use std::collections::HashMap;
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    struct MockJobRecord {
        id: u64,
        book_id: String,
        title: String,
        polls: u32,
        done: bool,
        created_ms: u64,
    }

    struct MockServerState {
        expected_password: String,
        active_token: String,
        login_count: u32,
        expire_after_first_search: bool,
        expired_once: bool,
        cleanup_called: bool,
        novel_format: String,
        bulk_files: bool,
        ask_format_after_download: bool,
        config_post_count: u32,
        rate_limit_remaining: u32,
        next_job_id: u64,
        in_flight_jobs: usize,
        max_concurrent_jobs: usize,
        submitted_book_ids: Vec<String>,
        jobs: Vec<MockJobRecord>,
        clock_ms: u64,
        files: HashMap<String, (String, u64, Vec<u8>)>, // rel_path -> (display_name, modified_ms, bytes)
    }

    fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, HashMap<String, String>, Vec<u8>)> {
        // Windows 上 accept() 返回的 socket 会继承 listener 的非阻塞属性，读取前切回阻塞模式防 WouldBlock 误关连接
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = Vec::new();
        let mut chunk = [0u8; 2048];
        let header_end = loop {
            let n = stream.read(&mut chunk).ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
            if buf.len() > 64 * 1024 {
                return None;
            }
        };
        let header_text = String::from_utf8_lossy(&buf[..header_end]);
        let mut lines = header_text.lines();
        let req_line = lines.next()?;
        let mut parts = req_line.split_whitespace();
        let method = parts.next()?.to_string();
        let target = parts.next()?.to_string();
        let mut headers = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let content_len = headers
            .get("content-length")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let mut body = buf[header_end..].to_vec();
        while body.len() < content_len {
            let n = stream.read(&mut chunk).ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(content_len);
        Some((method, target, headers, body))
    }

    fn write_http_response(
        stream: &mut TcpStream,
        status_line: &str,
        content_type: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
    ) {
        let mut head = format!(
            "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        for (k, v) in extra_headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
        let _ = stream.flush();
    }

    fn is_authed(headers: &HashMap<String, String>, expected_token: &str) -> bool {
        let Some(cookie) = headers.get("cookie") else {
            return false;
        };
        cookie
            .split(';')
            .map(str::trim)
            .any(|pair| pair == format!("tomato_session={expected_token}"))
    }

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock tomato server");
    let addr = listener.local_addr().expect("mock addr");
    listener.set_nonblocking(true).expect("set nonblocking");

    // 故意使用远早于本机的服务端时钟，实证基于 JobInfo.created_ms 的同源时钟匹配
    let base_server_clock = 1_600_000_050_000u64;
    let mut initial_files = HashMap::new();
    initial_files.insert(
        "7001_old.txt".to_string(),
        (
            "7001_青山录_旧缓存.txt".to_string(),
            base_server_clock - 40_000,
            "第一章 废弃旧稿\n不应被选中的旧文件。\n".as_bytes().to_vec(),
        ),
    );
    initial_files.insert(
        "7001_v1.txt".to_string(),
        (
            "7001_青山录.txt".to_string(),
            base_server_clock - 800, // 位于 created_ms - 2000ms 容差内
            "第一章 初入青山\n山路蜿蜒，云雾缭绕。\n\n第二章 竹林听风\n细雨敲打青竹，灯火微明。\n"
                .as_bytes()
                .to_vec(),
        ),
    );
    initial_files.insert(
        "7003_v1.txt".to_string(),
        (
            "7003_归舟记.txt".to_string(),
            base_server_clock + 500,
            "第一章 渡口\n孤舟泊于暮色之中。\n".as_bytes().to_vec(),
        ),
    );

    let server_state = Arc::new(Mutex::new(MockServerState {
        expected_password: "secret-pass".to_string(),
        active_token: "tok-v1".to_string(),
        login_count: 0,
        expire_after_first_search: true,
        expired_once: false,
        cleanup_called: false,
        novel_format: "epub".to_string(),
        bulk_files: true,
        ask_format_after_download: true,
        config_post_count: 0,
        rate_limit_remaining: 1,
        next_job_id: 100,
        in_flight_jobs: 0,
        max_concurrent_jobs: 0,
        submitted_book_ids: Vec::new(),
        jobs: Vec::new(),
        clock_ms: base_server_clock,
        files: initial_files,
    }));

    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_state = Arc::clone(&server_state);
    let thread_stop = Arc::clone(&stop_flag);
    let server_thread = thread::spawn(move || {
        while !thread_stop.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(5));
                continue;
            };
            let Some((method, target, headers, body)) = read_http_request(&mut stream) else {
                continue;
            };
            let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
            let mut st = thread_state.lock().expect("lock mock server state");

            if method == "POST" && path == "/api/login" {
                let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                let pwd = parsed.get("password").and_then(|v| v.as_str()).unwrap_or("");
                if pwd == st.expected_password {
                    st.login_count += 1;
                    let token = format!("tok-v{}", st.login_count);
                    st.active_token = token.clone();
                    let cookie = format!("tomato_session={token}; HttpOnly; Path=/");
                    write_http_response(
                        &mut stream,
                        "200 OK",
                        "application/json",
                        &[("Set-Cookie", cookie.as_str())],
                        br#"{"ok":true}"#,
                    );
                } else {
                    write_http_response(
                        &mut stream,
                        "401 Unauthorized",
                        "application/json",
                        &[],
                        br#"{"error":"bad password"}"#,
                    );
                }
                continue;
            }

            if !is_authed(&headers, &st.active_token) {
                write_http_response(
                    &mut stream,
                    "401 Unauthorized",
                    "application/json",
                    &[],
                    br#"{"error":"unauthorized"}"#,
                );
                continue;
            }

            match (method.as_str(), path) {
                ("GET", "/api/search") => {
                    let payload = serde_json::json!({
                        "items": [
                            { "title": "缺少ID脏记录" },
                            {
                                "book_id": "7001",
                                "title": "青山录",
                                "author": "沈墨",
                                "raw": {
                                    "creation_status": "1",
                                    "word_number": 125000,
                                    "category": "仙侠",
                                    "abstract": "山中岁月长。"
                                }
                            }
                        ]
                    });
                    if st.expire_after_first_search && !st.expired_once {
                        // 主动轮换服务端令牌，验证下一次请求遇 401 后自动重登重试
                        st.expired_once = true;
                        st.active_token = "tok-expired-rotated".to_string();
                    }
                    let bytes = serde_json::to_vec(&payload).unwrap();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], &bytes);
                }
                ("GET", "/api/preview/7001") => {
                    let payload = serde_json::json!({
                        "book_id": "7001",
                        "book_name": "青山录",
                        "author": "沈墨",
                        "description": "一部连载测试小说。",
                        "tags": ["仙侠", "慢热"],
                        "finished": false,
                        "chapter_count": 2,
                        "word_count": 125000
                    });
                    let bytes = serde_json::to_vec(&payload).unwrap();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], &bytes);
                }
                ("POST", "/api/preview/7001/cleanup") => {
                    st.cleanup_called = true;
                    write_http_response(&mut stream, "200 OK", "application/json", &[], br#"{"ok":true}"#);
                }
                ("GET", "/api/config") => {
                    let payload = serde_json::json!({
                        "novel_format": st.novel_format,
                        "bulk_files": st.bulk_files,
                        "ask_format_after_download": st.ask_format_after_download
                    });
                    let bytes = serde_json::to_vec(&payload).unwrap();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], &bytes);
                }
                ("POST", "/api/config") => {
                    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                    if let Some(fmt) = parsed.get("novel_format").and_then(|v| v.as_str()) {
                        st.novel_format = fmt.to_string();
                    }
                    if let Some(bulk) = parsed.get("bulk_files").and_then(|v| v.as_bool()) {
                        st.bulk_files = bulk;
                    }
                    if let Some(ask) = parsed.get("ask_format_after_download").and_then(|v| v.as_bool()) {
                        st.ask_format_after_download = ask;
                    }
                    st.config_post_count += 1;
                    write_http_response(&mut stream, "200 OK", "application/json", &[], br#"{"ok":true}"#);
                }
                ("POST", "/api/jobs") => {
                    if st.rate_limit_remaining > 0 {
                        st.rate_limit_remaining -= 1;
                        write_http_response(
                            &mut stream,
                            "429 Too Many Requests",
                            "application/json",
                            &[],
                            br#"{"error":"busy"}"#,
                        );
                        continue;
                    }
                    let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                    let book_id = parsed
                        .get("book_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    st.next_job_id += 1;
                    let id = st.next_job_id;
                    let created_ms = st.clock_ms;
                    st.in_flight_jobs += 1;
                    if st.in_flight_jobs > st.max_concurrent_jobs {
                        st.max_concurrent_jobs = st.in_flight_jobs;
                    }
                    st.submitted_book_ids.push(book_id.clone());
                    let title = if book_id == "7001" {
                        "青山录"
                    } else {
                        "归舟记"
                    }
                    .to_string();
                    st.jobs.push(MockJobRecord {
                        id,
                        book_id,
                        title,
                        polls: 0,
                        done: false,
                        created_ms,
                    });
                    let bytes = serde_json::to_vec(&serde_json::json!({ "id": id })).unwrap();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], &bytes);
                }
                ("GET", "/api/jobs") => {
                    let target_id = query
                        .split('&')
                        .find_map(|kv| kv.strip_prefix("id="))
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(0);
                    let mut finished_now = false;
                    let mut items = Vec::new();
                    for job in &mut st.jobs {
                        if job.id == target_id {
                            job.polls += 1;
                            if job.polls >= 2 && !job.done {
                                job.done = true;
                                finished_now = true;
                            }
                        }
                        let state_str = if job.done { "done" } else { "running" };
                        let saved = if job.done { 2 } else { 1 };
                        items.push(serde_json::json!({
                            "id": job.id,
                            "book_id": job.book_id,
                            "title": job.title,
                            "author": "沈墨",
                            "state": state_str,
                            "created_ms": job.created_ms,
                            "progress": {
                                "group_done": saved,
                                "group_total": 2,
                                "saved_chapters": saved,
                                "chapter_total": 2
                            }
                        }));
                    }
                    if finished_now && st.in_flight_jobs > 0 {
                        st.in_flight_jobs -= 1;
                    }
                    let bytes = serde_json::to_vec(&serde_json::json!({ "items": items })).unwrap();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], &bytes);
                }
                ("GET", "/api/library") => {
                    let items: Vec<serde_json::Value> = st
                        .files
                        .iter()
                        .map(|(rel, (name, modified_ms, content))| {
                            serde_json::json!({
                                "kind": "file",
                                "name": name,
                                "rel_path": rel,
                                "ext": "txt",
                                "size": content.len() as u64,
                                "modified_ms": modified_ms
                            })
                        })
                        .collect();
                    let payload = serde_json::json!({
                        "items": items,
                        "running": false,
                        "started_ms": st.clock_ms + 1_000
                    });
                    let bytes = serde_json::to_vec(&payload).unwrap();
                    write_http_response(&mut stream, "200 OK", "application/json", &[], &bytes);
                }
                ("GET", p) if p.starts_with("/download/") => {
                    let rel = p.trim_start_matches("/download/");
                    if let Some((_, _, content)) = st.files.get(rel).cloned() {
                        write_http_response(
                            &mut stream,
                            "200 OK",
                            "application/octet-stream",
                            &[],
                            &content,
                        );
                    } else {
                        write_http_response(&mut stream, "404 Not Found", "text/plain", &[], b"not found");
                    }
                }
                _ => {
                    write_http_response(&mut stream, "404 Not Found", "text/plain", &[], b"unknown route");
                }
            }
        }
    });

    struct StopGuard {
        flag: Arc<AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }
    impl Drop for StopGuard {
        fn drop(&mut self) {
            self.flag.store(true, Ordering::Relaxed);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }
    let _guard = StopGuard {
        flag: stop_flag,
        handle: Some(server_thread),
    };

    let (dir, db_raw) = setup_temp_env();
    let db = Arc::new(db_raw);
    let data_dir = dir.path().to_path_buf();
    let base_url = format!("http://{addr}");
    let settings = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            tomato_bridge_mode: Some("external".to_string()),
            tomato_server_url: Some(base_url),
            tomato_password: Some("secret-pass".to_string()),
            tomato_output_format: Some("txt".to_string()),
            ..Default::default()
        },
    )
    .expect("save external tomato settings");

    let rt = tokio::runtime::Runtime::new().expect("create tokio runtime");
    rt.block_on(async {
        let manager = ProviderManager::new(data_dir.clone());
        let provider = manager.resolve_provider(Some("tomato")).expect("resolve tomato");

        // 1. 首次搜索触发 401 -> 登录拿 tok-v1 -> 搜索容错过滤脏项
        let results = provider
            .search_books(&settings, "青山")
            .await
            .expect("search books");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].book_id, "7001");
        assert_eq!(results[0].title, "青山录");
        assert_eq!(results[0].status_text.as_deref(), Some("连载中"));

        // 2. 服务端已轮换令牌 -> 预览接口遇 401 自动重登 tok-v2 并调用 cleanup
        let preview = provider
            .get_book_preview(&settings, "7001")
            .await
            .expect("get preview");
        assert_eq!(preview.title, "青山录");
        assert_eq!(preview.chapter_count, 2);
        {
            let st = server_state.lock().unwrap();
            assert_eq!(st.login_count, 2);
            assert!(st.cleanup_called);
        }

        // 3. 连续提交 3 个任务：7001（首次 429 退避）、7002（本地排队中取消）、7003（串行续跑）
        let j1 = manager
            .enqueue_download_detached(Arc::clone(&db), data_dir.clone(), &settings, Some("tomato"), "7001", Some("青山录"), Some("沈墨"))
            .expect("enqueue 7001");
        let j2 = manager
            .enqueue_download_detached(Arc::clone(&db), data_dir.clone(), &settings, Some("tomato"), "7002", Some("取消项"), Some("佚名"))
            .expect("enqueue 7002");
        let j3 = manager
            .enqueue_download_detached(Arc::clone(&db), data_dir.clone(), &settings, Some("tomato"), "7003", Some("归舟记"), Some("沈墨"))
            .expect("enqueue 7003");
        manager
            .cancel_download_detached(&db, &j2.job_id)
            .await
            .expect("cancel queued job 7002");

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let jobs = manager.list_jobs(Some("tomato"));
            let active = jobs.iter().any(|j| j.state.is_active());
            if !active {
                break;
            }
            assert!(Instant::now() < deadline, "mock provider jobs timed out: {jobs:?}");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        let jobs = manager.list_jobs(Some("tomato"));
        let find_job = |id: &str| jobs.iter().find(|j| j.job_id == id).cloned().unwrap();
        let j1_done = find_job(&j1.job_id);
        let j2_done = find_job(&j2.job_id);
        let j3_done = find_job(&j3.job_id);
        assert_eq!(j1_done.state, DownloadJobState::Done, "j1={j1_done:?}");
        assert_eq!(j1_done.import_status.as_deref(), Some("imported"));
        assert_eq!(j2_done.state, DownloadJobState::Canceled);
        assert_eq!(j3_done.state, DownloadJobState::Done, "j3={j3_done:?}");

        {
            let st = server_state.lock().unwrap();
            assert_eq!(st.novel_format, "txt");
            assert!(!st.bulk_files);
            assert!(!st.ask_format_after_download);
            assert!(st.config_post_count >= 1);
            assert_eq!(st.rate_limit_remaining, 0);
            assert_eq!(st.max_concurrent_jobs, 1);
            assert_eq!(st.submitted_book_ids, vec!["7001".to_string(), "7003".to_string()]);
        }

        // 校验 7001 选中了同源时钟窗口内的新版 2 章文件而非旧缓存
        let book_id = j1_done.imported_book_id.expect("imported book id");
        let detail_v1 = books_repo::get_book_detail(&db, &book_id).expect("detail v1");
        assert_eq!(detail_v1.summary.total_chapters, 2);
        assert_eq!(detail_v1.summary.external_source_key.as_deref(), Some("tomato:7001"));

        // 4. 写入进度、书签、标签、置顶与 book_highlights，再模拟连载追更至 3 章
        reader_repo::save_reading_progress(
            &db,
            &SaveProgressPayload {
                book_id: book_id.clone(),
                chapter_index: 1,
                scroll_ratio: 0.65,
                anchor_snippet: "细雨敲打青竹".to_string(),
            },
        )
        .expect("save progress");
        reader_repo::create_bookmark(
            &db,
            &CreateBookmarkPayload {
                book_id: book_id.clone(),
                chapter_index: 1,
                scroll_ratio: 0.65,
                excerpt: "细雨敲打青竹".to_string(),
                note: Some("追更前书签".to_string()),
            },
        )
        .expect("create bookmark");
        let tag = tags_repo::create_tag(&db, "追更中").expect("create tag");
        tags_repo::set_book_tags(&db, &book_id, &[tag.id]).expect("attach tag");
        books_repo::toggle_book_pin(&db, &book_id).expect("pin book");
        let hl = reader_repo::create_book_highlight(
            &db,
            &CreateHighlightPayload {
                book_id: book_id.clone(),
                chapter_index: 1,
                quote_text: "细雨敲打青竹".to_string(),
                prefix_context: String::new(),
                suffix_context: "，灯火微明。".to_string(),
                color: "sage".to_string(),
                note: Some("好句留存".to_string()),
            },
        )
        .expect("create highlight");

        {
            let mut st = server_state.lock().unwrap();
            let next_clock = base_server_clock + 60_000;
            st.clock_ms = next_clock;
            st.files.insert(
                "7001_v2.txt".to_string(),
                (
                    "7001_青山录.txt".to_string(),
                    next_clock + 200,
                    "第一章 初入青山\n山路蜿蜒，云雾缭绕。\n\n第二章 竹林听风\n细雨敲打青竹，灯火微明。\n\n第三章 雪夜访友\n踏雪而来，炉火正暖。\n"
                        .as_bytes()
                        .to_vec(),
                ),
            );
        }

        let j_update = manager
            .enqueue_download_detached(Arc::clone(&db), data_dir.clone(), &settings, Some("tomato"), "7001", Some("青山录"), Some("沈墨"))
            .expect("enqueue serial update");
        let update_deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let jobs = manager.list_jobs(Some("tomato"));
            if !jobs.iter().any(|j| j.job_id == j_update.job_id && j.state.is_active()) {
                break;
            }
            assert!(Instant::now() < update_deadline, "serial update timed out");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        let jobs_after = manager.list_jobs(Some("tomato"));
        let updated_job = jobs_after.into_iter().find(|j| j.job_id == j_update.job_id).unwrap();
        assert_eq!(updated_job.state, DownloadJobState::Done, "job={updated_job:?}");
        assert_eq!(updated_job.import_status.as_deref(), Some("updated"));
        assert_eq!(updated_job.imported_book_id.as_deref(), Some(book_id.as_str()));

        let detail_v2 = books_repo::get_book_detail(&db, &book_id).expect("detail v2");
        assert_eq!(detail_v2.summary.total_chapters, 3);
        assert!(detail_v2.summary.is_pinned);
        assert_eq!(detail_v2.summary.tag_ids, vec![tag.id]);

        let progress_after = reader_repo::get_reading_progress(&db, &book_id).expect("progress after");
        assert_eq!(progress_after.chapter_index, 1);
        assert!((progress_after.scroll_ratio - 0.65).abs() < 0.05);

        let bookmarks_after = reader_repo::list_bookmarks(&db, &book_id).expect("bookmarks after");
        assert_eq!(bookmarks_after.len(), 1);
        assert_eq!(bookmarks_after[0].note, "追更前书签");

        let highlights_after = reader_repo::list_book_highlights(&db, &book_id).expect("highlights after");
        assert_eq!(highlights_after.len(), 1);
        assert_eq!(highlights_after[0].id, hl.id);
        assert_eq!(highlights_after[0].color, "sage");
        assert_eq!(highlights_after[0].note, "好句留存");

        manager.shutdown();
    });

    // 确认临时下载目录无残留文件
    let tmp_root = data_dir.join("tmp-imports");
    if tmp_root.exists() {
        let leftovers: Vec<_> = fs::read_dir(tmp_root).unwrap().collect();
        assert!(leftovers.is_empty(), "expected cleaned tmp-imports, got {leftovers:?}");
    }
}

#[test]
fn opds_feed_parses_search_template_links_and_covers() {
    use crate::provider::opds::{
        expand_search_template, filter_entries_locally, parse_opds_feed,
        parse_opensearch_description,
    };

    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
    <feed xmlns="http://www.w3.org/2005/Atom">
      <title>静阅测试书库</title>
      <link rel="search" type="application/atom+xml;profile=opds-catalog" href="/opds/search?q={searchTerms}&amp;page={startPage?}" />
      <entry>
        <id>urn:book:nav</id>
        <title>纯导航分类</title>
        <link rel="subsection" type="application/atom+xml;profile=opds-catalog" href="/opds/new" />
      </entry>
      <entry>
        <id>urn:book:1</id>
        <title>山海夜谈</title>
        <author><name>林墨</name></author>
        <category label="奇幻" />
        <summary type="html">&lt;p&gt;一段&lt;b&gt;温暖&lt;/b&gt;故事&amp;amp;旅途&lt;/p&gt;</summary>
        <link rel="http://opds-spec.org/image" type="image/jpeg" href="../covers/1.jpg" />
        <link rel="http://opds-spec.org/image/thumbnail" type="image/png" href="../covers/1-thumb.png" />
        <link rel="http://opds-spec.org/acquisition/buy" type="application/epub+zip" href="/buy/1.epub" />
        <link rel="http://opds-spec.org/acquisition" type="text/plain; charset=utf-8" href="/files/1.txt" />
        <link rel="http://opds-spec.org/acquisition" type="application/epub+zip" href="/files/1.epub" />
      </entry>
      <entry>
        <id>urn:book:2</id>
        <title>Rust Notes</title>
        <author><name>Alice</name></author>
        <link rel="http://opds-spec.org/acquisition" type="text/plain" href="/files/rust.txt" />
      </entry>
    </feed>"#;

    let feed = parse_opds_feed(xml, "https://books.example.com/opds/root.xml", Some(10))
        .expect("parse opds feed");
    assert_eq!(feed.title, "静阅测试书库");
    let tpl = feed.search_template.as_deref().expect("search template");
    assert_eq!(
        expand_search_template(tpl, "山海"),
        "https://books.example.com/opds/search?q=%E5%B1%B1%E6%B5%B7&page="
    );
    // 纯导航条目被过滤，仅保留可下载书籍
    assert_eq!(feed.entries.len(), 2);
    let first = &feed.entries[0];
    assert_eq!(first.title, "山海夜谈");
    assert_eq!(first.author, "林墨");
    assert_eq!(first.summary, "一段 温暖 故事&旅途");
    assert_eq!(first.file_ext, "epub");
    assert_eq!(first.download_url, "https://books.example.com/files/1.epub");
    assert_eq!(
        first.cover_url.as_deref(),
        Some("https://books.example.com/covers/1.jpg")
    );
    assert_eq!(
        first.thumbnail_url.as_deref(),
        Some("https://books.example.com/covers/1-thumb.png")
    );
    assert_eq!(feed.entries[1].file_ext, "txt");
    assert_eq!(feed.entries[1].download_url, "https://books.example.com/files/rust.txt");

    // 验证本地忽略大小写按书名/作者过滤
    assert_eq!(filter_entries_locally(&feed.entries, "alice").len(), 1);
    assert_eq!(filter_entries_locally(&feed.entries, "山海").len(), 1);
    assert!(filter_entries_locally(&feed.entries, "不存在").is_empty());

    // 验证 max_entries 限制（前 2 个 entry 节点含 1 个导航项与 1 本书）
    let limited = parse_opds_feed(xml, "https://books.example.com/opds/root.xml", Some(2))
        .expect("parse limited feed");
    assert_eq!(limited.entries.len(), 1);

    // 验证 OpenSearch 描述 XML 提取 Atom 模板
    let osdd = r#"<?xml version="1.0" encoding="UTF-8"?>
    <OpenSearchDescription xmlns="http://a9.com/-/spec/opensearch/1.1/">
      <Url type="text/html" template="/html?q={searchTerms}" />
      <Url type="application/atom+xml;profile=opds-catalog" template="/opds/find?term={searchTerms}" />
    </OpenSearchDescription>"#;
    let extracted = parse_opensearch_description(osdd, "https://books.example.com/opds/osd.xml")
        .expect("parse opensearch");
    assert_eq!(
        expand_search_template(extracted.as_deref().unwrap(), "abc"),
        "https://books.example.com/opds/find?term=abc"
    );
}

#[test]
fn opds_and_tts_secrets_encrypted_and_stripped_from_backup() {
    let (dir, db) = setup_temp_env();
    let opds_secret = "OpdsSecret!2026#XYZ";
    let tts_secret = "sk-quietread-custom-tts-998877";

    let saved = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            opds_base_url: Some("http://127.0.0.1:8080/opds".to_string()),
            opds_username: Some("reader".to_string()),
            opds_password: Some(opds_secret.to_string()),
            tts_engine: Some("custom".to_string()),
            tts_custom_url: Some("http://127.0.0.1:8880".to_string()),
            tts_custom_key: Some(tts_secret.to_string()),
            tts_custom_model: Some("kokoro".to_string()),
            tts_custom_voice: Some("zf_xiaoxiao".to_string()),
            ..Default::default()
        },
    )
    .expect("save opds and tts secrets");
    assert_eq!(saved.opds_password, opds_secret);
    assert_eq!(saved.tts_custom_key, tts_secret);

    // 校验 SQLite 原始存储已加密且不包含明文
    let (raw_opds, raw_tts): (String, String) = db
        .with_read(|conn| {
            let p: String = conn.query_row(
                "SELECT value FROM app_settings WHERE key = 'opdsPassword';",
                [],
                |row| row.get(0),
            )?;
            let k: String = conn.query_row(
                "SELECT value FROM app_settings WHERE key = 'ttsCustomKey';",
                [],
                |row| row.get(0),
            )?;
            Ok((p, k))
        })
        .expect("read raw encrypted settings");
    assert!(!raw_opds.contains(opds_secret));
    assert!(!raw_tts.contains(tts_secret));
    #[cfg(windows)]
    {
        assert!(raw_opds.contains("dpapi_hex:"));
        assert!(raw_tts.contains("dpapi_hex:"));
    }

    // 导出备份并校验备份中无键且无明文字节残留
    let backup_path = dir.path().join("sanitized-v12.db");
    db.export_backup(&backup_path).expect("export backup");
    let backup_conn = rusqlite::Connection::open(&backup_path).expect("open backup db");
    let secret_rows: i64 = backup_conn
        .query_row(
            "SELECT COUNT(1) FROM app_settings WHERE key IN ('tomatoPassword', 'opdsPassword', 'ttsCustomKey');",
            [],
            |row| row.get(0),
        )
        .expect("count secrets in backup");
    assert_eq!(secret_rows, 0);
    drop(backup_conn);

    let raw_bytes = fs::read(&backup_path).expect("read backup raw bytes");
    assert!(
        !raw_bytes.windows(opds_secret.len()).any(|w| w == opds_secret.as_bytes()),
        "backup must not leak opdsPassword"
    );
    assert!(
        !raw_bytes.windows(tts_secret.len()).any(|w| w == tts_secret.as_bytes()),
        "backup must not leak ttsCustomKey"
    );

    // 原数据库读取不受影响
    let current = settings_repo::get_app_settings(&db).expect("reload settings");
    assert_eq!(current.opds_password, opds_secret);
    assert_eq!(current.tts_custom_key, tts_secret);
}

#[test]
fn tts_ssml_escape_rate_mapping_and_custom_url_normalization() {
    use crate::system::tts::{
        build_edge_ssml, compute_retry_token_from_date, compute_sec_ms_gec, escape_ssml_text,
        format_edge_rate, normalize_custom_tts_url, parse_http_date_unix, DEFAULT_EDGE_VOICE,
    };

    assert_eq!(
        escape_ssml_text("A & B <tag> \"hi\" 'ok'\u{0000}\u{0007}\n第二行\u{007F}"),
        "A &amp; B &lt;tag&gt; &quot;hi&quot; &apos;ok&apos;\n第二行"
    );
    assert_eq!(format_edge_rate(0.8), "-20%");
    assert_eq!(format_edge_rate(1.0), "+0%");
    assert_eq!(format_edge_rate(1.2), "+20%");
    assert_eq!(format_edge_rate(2.0), "+100%");
    assert_eq!(format_edge_rate(3.5), "+100%");
    assert_eq!(format_edge_rate(0.1), "-50%");
    assert_eq!(format_edge_rate(f64::NAN), "+0%");

    let ssml = build_edge_ssml("你好 <世界>", "zh-CN-YunxiNeural", 1.2);
    assert!(ssml.contains("xml:lang='zh-CN'"));
    assert!(ssml.contains("name='zh-CN-YunxiNeural'"));
    assert!(ssml.contains("rate='+20%'"));
    assert!(ssml.contains("你好 &lt;世界&gt;"));

    let safe_ssml = build_edge_ssml("测试", "bad'><voice>", 1.0);
    assert!(safe_ssml.contains(&format!("name='{DEFAULT_EDGE_VOICE}'")));

    assert_eq!(
        normalize_custom_tts_url("http://127.0.0.1:8880").unwrap(),
        "http://127.0.0.1:8880/v1/audio/speech"
    );
    assert_eq!(
        normalize_custom_tts_url("http://127.0.0.1:8880/v1/").unwrap(),
        "http://127.0.0.1:8880/v1/audio/speech"
    );
    assert_eq!(
        normalize_custom_tts_url("https://api.example.com/v1/audio/speech").unwrap(),
        "https://api.example.com/v1/audio/speech"
    );
    assert_eq!(
        normalize_custom_tts_url("http://127.0.0.1:9880/tts").unwrap(),
        "http://127.0.0.1:9880/tts"
    );
    assert!(normalize_custom_tts_url("").is_err());
    assert!(normalize_custom_tts_url("ftp://127.0.0.1:8880").is_err());

    // 校验 Sec-MS-GEC v2 复合令牌格式：<16位大写hex>-<64位大写hex>
    let gec_a = compute_sec_ms_gec(1_700_000_100);
    let gec_b = compute_sec_ms_gec(1_700_000_250);
    let gec_next = compute_sec_ms_gec(1_700_000_400);
    assert_eq!(gec_a, gec_b);
    assert_ne!(gec_a, gec_next);
    let (cs64_part, sha_part) = gec_a.split_once('-').expect("v2 token should contain hyphen");
    assert_eq!(cs64_part.len(), 16);
    assert_eq!(sha_part.len(), 64);
    assert!(cs64_part
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase()));
    assert!(sha_part
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase()));

    // 校验 RFC 2616 Date 解析与时钟偏差刷新（同 5 分钟窗口返回 None 防止盲目重试）
    let parsed_ts = parse_http_date_unix("Fri, 11 Dec 2026 15:45:00 GMT").expect("parse rfc2616");
    assert_eq!(parsed_ts, 1_797_003_900);
    assert_eq!(parse_http_date_unix("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
    assert_eq!(parse_http_date_unix("not-a-date"), None);

    let same_window_token = compute_sec_ms_gec((parsed_ts + 30) as u64);
    assert!(
        compute_retry_token_from_date(
            &same_window_token,
            parsed_ts + 30,
            "Fri, 11 Dec 2026 15:45:00 GMT"
        )
        .is_none(),
        "identical v2 token must suppress redundant retry"
    );

    let skewed_client = parsed_ts - 900;
    let skewed_token = compute_sec_ms_gec(skewed_client as u64);
    let (skew, refreshed) = compute_retry_token_from_date(
        &skewed_token,
        skewed_client,
        "Fri, 11 Dec 2026 15:45:00 GMT",
    )
    .expect("skewed clock should yield refreshed v2 token");
    assert_eq!(skew, 900);
    assert_eq!(refreshed, compute_sec_ms_gec(parsed_ts as u64));
}

#[test]
fn db_v3_to_v4_migration_and_book_ai_messages_crud_cascade() {
    use crate::db::ai_repo;
    use crate::db::migrations::{run_migrations, CURRENT_SCHEMA_VERSION};
    use rusqlite::Connection;

    let mut conn = Connection::open_in_memory().expect("open in-memory db");
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE books (id TEXT PRIMARY KEY, title TEXT NOT NULL);
         INSERT INTO books (id, title) VALUES ('b1', '测试书');
         PRAGMA user_version = 3;",
    )
    .expect("seed v3 schema");

    run_migrations(&mut conn).expect("migrate v3 to v4");
    run_migrations(&mut conn).expect("migration v4 should be idempotent");

    let version: i32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .expect("read user_version");
    assert_eq!(version, CURRENT_SCHEMA_VERSION);
    assert!(version >= 4);

    let idx_count: i64 = conn
        .query_row(
            "SELECT COUNT(1) FROM sqlite_master WHERE type = 'index' AND name = 'idx_book_ai_messages_book_created';",
            [],
            |row| row.get(0),
        )
        .expect("check index");
    assert_eq!(idx_count, 1);

    // 校验 role CHECK 约束
    assert!(conn
        .execute(
            "INSERT INTO book_ai_messages (id, book_id, chapter_index, role, content, quote_text, created_at)
             VALUES ('m_bad', 'b1', 0, 'system', 'invalid', '', 1);",
            [],
        )
        .is_err());

    // 在完整数据库中验证读写、清空与删书级联清理
    let (dir, db) = setup_temp_env();
    let sample_path = dir.path().join("ai_book.txt");
    fs::write(&sample_path, "第一章 启程\n微风拂过青石板路，远山如黛。\n").expect("write txt");
    let imported =
        engine::import_single_book(&db, dir.path(), sample_path.to_str().unwrap(), |_| {});
    let book_id = imported.book.expect("imported book").id;

    let u1 = ai_repo::insert_book_ai_message(&db, &book_id, 0, "user", "这段氛围如何？", "远山如黛")
        .expect("insert user msg");
    let a1 = ai_repo::insert_book_ai_message(&db, &book_id, 0, "assistant", "宁静淡雅。", "")
        .expect("insert assistant msg");
    let list = ai_repo::list_book_ai_messages(&db, &book_id).expect("list ai messages");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0], u1);
    assert_eq!(list[1], a1);
    assert_eq!(list[0].quote_text, "远山如黛");

    let cleared = ai_repo::clear_book_ai_messages(&db, &book_id).expect("clear ai messages");
    assert_eq!(cleared, 2);
    assert!(ai_repo::list_book_ai_messages(&db, &book_id).unwrap().is_empty());

    // 重新插入一条并在删书时确认级联清理
    ai_repo::insert_book_ai_message(&db, &book_id, 0, "user", "级联检查", "")
        .expect("reinsert user msg");
    books_repo::delete_book_record(&db, &book_id).expect("delete book");
    let remaining: i64 = db
        .with_read(|c| {
            Ok(c.query_row(
                "SELECT COUNT(1) FROM book_ai_messages WHERE book_id = ?1;",
                rusqlite::params![book_id],
                |row| row.get(0),
            )?)
        })
        .expect("count remaining ai messages");
    assert_eq!(remaining, 0);
}

#[test]
fn ai_api_key_encrypted_stripped_from_backup_and_preserved_on_reader_reset() {
    let (dir, db) = setup_temp_env();
    let secret_key = "sk-deepseek-secret-unit-test-445566";
    let custom_prompt = "仅用三句话概括。";

    let saved = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            ai_base_url: Some("https://api.deepseek.com/v1".to_string()),
            ai_api_key: Some(secret_key.to_string()),
            ai_model: Some("deepseek-chat".to_string()),
            ai_system_prompt: Some(custom_prompt.to_string()),
            font_size: Some(26.0),
            ..Default::default()
        },
    )
    .expect("save ai settings");
    assert_eq!(saved.ai_api_key, secret_key);
    assert_eq!(saved.ai_model, "deepseek-chat");
    assert_eq!(saved.ai_system_prompt, custom_prompt);

    let raw_key: String = db
        .with_read(|conn| {
            Ok(conn.query_row(
                "SELECT value FROM app_settings WHERE key = 'aiApiKey';",
                [],
                |row| row.get(0),
            )?)
        })
        .expect("read raw aiApiKey");
    assert!(!raw_key.contains(secret_key));
    #[cfg(windows)]
    assert!(raw_key.contains("dpapi_hex:"));

    // reset_reader_settings 不应重置 4 项 AI 配置
    let after_reset = settings_repo::reset_reader_settings(&db).expect("reset reader settings");
    assert_eq!(after_reset.font_size, 19.0);
    assert_eq!(after_reset.ai_base_url, "https://api.deepseek.com/v1");
    assert_eq!(after_reset.ai_api_key, secret_key);
    assert_eq!(after_reset.ai_model, "deepseek-chat");
    assert_eq!(after_reset.ai_system_prompt, custom_prompt);

    // 导出备份需清除 aiApiKey 且文件字节流无明文残留
    let backup_path = dir.path().join("sanitized-ai.db");
    db.export_backup(&backup_path).expect("export backup");
    let backup_conn = rusqlite::Connection::open(&backup_path).expect("open backup");
    let key_rows: i64 = backup_conn
        .query_row(
            "SELECT COUNT(1) FROM app_settings WHERE key = 'aiApiKey';",
            [],
            |row| row.get(0),
        )
        .expect("count aiApiKey in backup");
    assert_eq!(key_rows, 0);
    drop(backup_conn);

    let raw_bytes = fs::read(&backup_path).expect("read backup bytes");
    assert!(
        !raw_bytes.windows(secret_key.len()).any(|w| w == secret_key.as_bytes()),
        "backup must not contain plaintext aiApiKey"
    );
    assert_eq!(
        settings_repo::get_app_settings(&db).unwrap().ai_api_key,
        secret_key
    );
}

#[test]
fn ai_sse_multibyte_parser_and_mock_http_stream_e2e_with_cancel() {
    use crate::db::ai_repo;
    use crate::models::{AiHistoryMessage, AppSettings};
    use crate::system::ai::{
        build_chat_messages, normalize_chat_completions_url, run_chat_stream, test_connection,
        AiStreamManager, SseEvent, SseLineParser, StreamChatParams, MAX_CONTEXT_CHARS,
        MAX_HISTORY_MESSAGES,
    };
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    // 1. URL 规范化
    assert_eq!(
        normalize_chat_completions_url("https://api.deepseek.com").unwrap(),
        "https://api.deepseek.com/v1/chat/completions"
    );
    assert_eq!(
        normalize_chat_completions_url("https://api.deepseek.com/v1").unwrap(),
        "https://api.deepseek.com/v1/chat/completions"
    );
    assert_eq!(
        normalize_chat_completions_url("https://api.example.com/api/v3").unwrap(),
        "https://api.example.com/api/v3/chat/completions"
    );
    assert_eq!(
        normalize_chat_completions_url("http://127.0.0.1:11434/v1/chat/completions").unwrap(),
        "http://127.0.0.1:11434/v1/chat/completions"
    );

    // 2. 跨 chunk 拆分多字节 UTF-8 字符的 SSE 解析
    let sse_line = "data: {\"choices\":[{\"delta\":{\"content\":\"山海夜谈，风起云涌\"}}]}\n\n".as_bytes();
    let split_pos = sse_line
        .windows(3)
        .position(|w| w == "夜".as_bytes())
        .expect("find chinese bytes")
        + 1;
    let mut parser = SseLineParser::new();
    assert!(parser.push_chunk(&sse_line[..split_pos]).unwrap().is_empty());
    let evs = parser.push_chunk(&sse_line[split_pos..]).unwrap();
    assert_eq!(evs, vec![SseEvent::Delta("山海夜谈，风起云涌".to_string())]);
    assert_eq!(
        parser.push_chunk(b"data: {\"error\":{\"message\":\"quota exceeded\"}}\n").unwrap(),
        vec![SseEvent::Error("quota exceeded".to_string())]
    );
    assert_eq!(parser.push_chunk(b"data: [DONE]\n").unwrap(), vec![SseEvent::Done]);

    // 3. 上下文 12,000 字截断与最近 12 条历史裁剪
    let long_ctx = "文".repeat(MAX_CONTEXT_CHARS + 500);
    let history: Vec<AiHistoryMessage> = (0..16)
        .map(|i| AiHistoryMessage {
            role: if i % 2 == 0 { "user" } else { "assistant" }.to_string(),
            content: format!("历史-{i}"),
        })
        .collect();
    let built = build_chat_messages(&AppSettings::default(), "摘录", "提问", &long_ctx, &history);
    assert_eq!(built.len(), 2 + MAX_HISTORY_MESSAGES + 1);
    assert!(built[1]["content"].as_str().unwrap().contains("超长已截断"));
    assert_eq!(built[2]["content"].as_str().unwrap(), "历史-4");

    // 4. 启动本地 Mock OpenAI HTTP 服务端到端验证连通性测试、流式回复落盘与取消留存
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock ai server");
    let addr = listener.local_addr().unwrap();
    let (cancel_tx, cancel_rx) = std::sync::mpsc::channel::<()>();

    let server_handle = thread::spawn(move || {
        for req_idx in 0..3 {
            let (mut stream, _) = listener.accept().expect("accept client");
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 2048];
            let mut header_end = None;
            let mut content_len = 0usize;
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&raw[..pos]);
                        for line in headers.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if raw.len() >= end + content_len {
                        break;
                    }
                }
            }
            let body_str = header_end
                .map(|end| String::from_utf8_lossy(&raw[end..]).into_owned())
                .unwrap_or_default();

            if req_idx == 0 {
                assert!(body_str.contains("\"max_tokens\":16"), "body={body_str}");
                let resp_body = r#"{"id":"cmpl-1","choices":[{"message":{"role":"assistant","content":"ok"}}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if req_idx == 1 {
                let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(header.as_bytes());
                let part1 = "data: {\"choices\":[{\"delta\":{\"content\":\"第一句\"}}]}\n\n".as_bytes();
                let mid = part1.len() - 10;
                let _ = stream.write_all(&part1[..mid]);
                let _ = stream.flush();
                thread::sleep(Duration::from_millis(20));
                let _ = stream.write_all(&part1[mid..]);
                let _ = stream.write_all(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"第二句。\"}}]}\n\ndata: [DONE]\n\n"
                        .as_bytes(),
                );
                let _ = stream.flush();
            } else {
                let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"半截回复\"}}]}\n\n".as_bytes(),
                );
                let _ = stream.flush();
                let _ = cancel_tx.send(());
                thread::sleep(Duration::from_secs(2));
            }
        }
    });

    let (dir, db_raw) = setup_temp_env();
    let db = Arc::new(db_raw);
    let sample_path = dir.path().join("ai_stream.txt");
    fs::write(&sample_path, "第一章 序幕\n灯火阑珊。\n").expect("write txt");
    let book_id = engine::import_single_book(&db, dir.path(), sample_path.to_str().unwrap(), |_| {})
        .book
        .expect("book")
        .id;

    let settings = AppSettings {
        ai_base_url: format!("http://{addr}/v1"),
        ai_api_key: String::new(), // 回环地址允许空密钥
        ai_model: "mock-model".to_string(),
        ..AppSettings::default()
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(async {
        let ping_msg = test_connection(&settings).await.expect("test ai connection");
        assert!(ping_msg.contains("mock-model"));

        let manager = Arc::new(AiStreamManager::new());
        let token1 = manager.register("req-1");
        let out1 = run_chat_stream(
            None,
            Arc::clone(&db),
            Arc::clone(&manager),
            settings.clone(),
            StreamChatParams {
                request_id: "req-1".to_string(),
                book_id: book_id.clone(),
                chapter_index: 0,
                quote_text: String::new(),
                user_prompt: "速览本章".to_string(),
                context_text: "灯火阑珊。".to_string(),
                history_messages: Vec::new(),
            },
            token1,
        )
        .await;
        assert!(!out1.canceled);
        assert!(out1.error.is_none());
        assert_eq!(out1.saved_message.as_ref().unwrap().content, "第一句第二句。");

        let token2 = manager.register("req-2");
        let mgr_for_cancel = Arc::clone(&manager);
        let cancel_handle = tokio::task::spawn_blocking(move || {
            let _ = cancel_rx.recv_timeout(Duration::from_secs(3));
            thread::sleep(Duration::from_millis(60));
            mgr_for_cancel.cancel("req-2");
        });
        let out2 = run_chat_stream(
            None,
            Arc::clone(&db),
            Arc::clone(&manager),
            settings.clone(),
            StreamChatParams {
                request_id: "req-2".to_string(),
                book_id: book_id.clone(),
                chapter_index: 0,
                quote_text: "灯火阑珊".to_string(),
                user_prompt: "展开分析".to_string(),
                context_text: String::new(),
                history_messages: Vec::new(),
            },
            token2,
        )
        .await;
        let _ = cancel_handle.await;
        assert!(out2.canceled);
        let partial = out2.saved_message.expect("partial message persisted on cancel");
        assert!(partial.content.starts_with("半截回复"));
        assert!(partial.content.contains("已停止生成"));

        let stored = ai_repo::list_book_ai_messages(&db, &book_id).expect("list stored");
        assert_eq!(stored.len(), 2);
    });

    let _ = server_handle.join();
}

#[test]
fn webdav_password_encrypted_stripped_from_backup_and_preserved_on_reader_reset() {
    let (dir, db) = setup_temp_env();
    let webdav_secret = "WebDav-AppPwd-123pan!9988";

    let saved = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            webdav_enabled: Some(true),
            webdav_url: Some("https://webdav.123pan.cn/webdav/".to_string()),
            webdav_username: Some("reader@example.com".to_string()),
            webdav_password: Some(webdav_secret.to_string()),
            webdav_sync_books: Some(true),
            webdav_last_sync_at: Some(1_797_000_123_000),
            font_size: Some(25.0),
            ..Default::default()
        },
    )
    .expect("save webdav settings");

    assert!(saved.webdav_enabled);
    assert_eq!(saved.webdav_url, "https://webdav.123pan.cn/webdav/");
    assert_eq!(saved.webdav_username, "reader@example.com");
    assert_eq!(saved.webdav_password, webdav_secret);
    assert!(saved.webdav_sync_books);
    assert_eq!(saved.webdav_last_sync_at, 1_797_000_123_000);

    // 校验 SQLite 中密文落盘且不含明文
    let raw_pwd: String = db
        .with_read(|conn| {
            Ok(conn.query_row(
                "SELECT value FROM app_settings WHERE key = 'webdavPassword';",
                [],
                |row| row.get(0),
            )?)
        })
        .expect("read raw webdavPassword");
    assert!(!raw_pwd.contains(webdav_secret));
    #[cfg(windows)]
    assert!(raw_pwd.contains("dpapi_hex:"));

    // 校验 reset_reader_settings 保留全部 6 项 WebDAV 配置
    let after_reset = settings_repo::reset_reader_settings(&db).expect("reset reader settings");
    assert_eq!(after_reset.font_size, 19.0);
    assert!(after_reset.webdav_enabled);
    assert_eq!(after_reset.webdav_url, "https://webdav.123pan.cn/webdav/");
    assert_eq!(after_reset.webdav_username, "reader@example.com");
    assert_eq!(after_reset.webdav_password, webdav_secret);
    assert!(after_reset.webdav_sync_books);
    assert_eq!(after_reset.webdav_last_sync_at, 1_797_000_123_000);

    // 校验导出备份将 webdavPassword 与其余 4 项凭据彻底清除并 VACUUM 无残留
    let backup_path = dir.path().join("sanitized-webdav.db");
    db.export_backup(&backup_path).expect("export backup");
    let backup_conn = rusqlite::Connection::open(&backup_path).expect("open backup");
    let secret_rows: i64 = backup_conn
        .query_row(
            "SELECT COUNT(1) FROM app_settings WHERE key IN ('tomatoPassword', 'opdsPassword', 'ttsCustomKey', 'aiApiKey', 'webdavPassword');",
            [],
            |row| row.get(0),
        )
        .expect("count secrets in backup");
    assert_eq!(secret_rows, 0);
    drop(backup_conn);

    let raw_bytes = fs::read(&backup_path).expect("read backup bytes");
    assert!(
        !raw_bytes
            .windows(webdav_secret.len())
            .any(|w| w == webdav_secret.as_bytes()),
        "backup must not leak plaintext webdavPassword"
    );
    assert_eq!(
        settings_repo::get_app_settings(&db).unwrap().webdav_password,
        webdav_secret
    );
}

#[test]
fn webdav_mock_server_bidirectional_merge_tombstones_and_zero_secret_leak() {
    use crate::db::{ai_repo, books_repo, purify_repo, reader_repo, settings_repo};
    use crate::engine::ImportOrUpdateOptions;
    use crate::models::{
        now_millis, AppSettingsPatch, BookMetaPatch, CreateBookmarkPayload, CreateHighlightPayload,
        PurifyRuleInput, SaveProgressPayload,
    };
    use crate::system::webdav::{
        run_sync, test_connection, PRE_SYNC_BACKUP_FILE, TOMBSTONE_TTL_MS,
    };
    use base64::Engine as _;
    use std::collections::{HashMap, HashSet};
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;
    use tokio::sync::Mutex as AsyncMutex;

    #[derive(Default)]
    struct MockWebDavState {
        dirs: HashSet<String>,
        files: HashMap<String, (Vec<u8>, String)>,
        etag_seq: u64,
        mkcol_405_count: usize,
        get_304_count: usize,
        put_state_count: usize,
    }

    let expected_auth = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode("davuser:DavPass!2026")
    );
    let server_state = Arc::new(Mutex::new(MockWebDavState::default()));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock webdav server");
    listener
        .set_nonblocking(true)
        .expect("set nonblocking listener");
    let addr = listener.local_addr().unwrap();

    let state_clone = Arc::clone(&server_state);
    let stop_clone = Arc::clone(&stop_flag);
    let auth_clone = expected_auth.clone();
    let server_handle = thread::spawn(move || {
        while !stop_clone.load(Ordering::Relaxed) {
            let (mut stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(8));
                    continue;
                }
                Err(_) => break,
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));

            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut header_end = None;
            let mut content_len = 0usize;
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&raw[..pos]);
                        for line in headers.lines().skip(1) {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if raw.len() >= end + content_len {
                        break;
                    }
                }
            }

            let Some(end) = header_end else {
                continue;
            };
            let head_str = String::from_utf8_lossy(&raw[..end - 4]);
            let mut lines = head_str.lines();
            let req_line = lines.next().unwrap_or_default();
            let mut req_parts = req_line.split_whitespace();
            let method = req_parts.next().unwrap_or_default().to_string();
            let path = req_parts.next().unwrap_or_default().to_string();

            let mut headers_map: HashMap<String, String> = HashMap::new();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    headers_map.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let body = raw[end..end.saturating_add(content_len).min(raw.len())].to_vec();

            if headers_map.get("authorization").map(String::as_str) != Some(auth_clone.as_str()) {
                let resp = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
                continue;
            }

            let mut st = state_clone.lock().unwrap();
            match method.as_str() {
                "MKCOL" => {
                    let norm = path.trim_end_matches('/').to_string();
                    if st.dirs.contains(&norm) {
                        st.mkcol_405_count += 1;
                        let _ = stream.write_all(
                            b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    } else {
                        st.dirs.insert(norm);
                        let _ = stream.write_all(
                            b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
                "HEAD" => {
                    if let Some((data, etag)) = st.files.get(&path) {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
                "GET" => {
                    if let Some((data, etag)) = st.files.get(&path).cloned() {
                        if headers_map.get("if-none-match").map(String::as_str) == Some(etag.as_str())
                        {
                            st.get_304_count += 1;
                            let resp = format!(
                                "HTTP/1.1 304 Not Modified\r\nETag: {etag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                            let _ = stream.write_all(resp.as_bytes());
                        } else {
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                data.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            let _ = stream.write_all(&data);
                        }
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
                "PUT" => {
                    st.etag_seq += 1;
                    let etag = format!("\"etag-{}\"", st.etag_seq);
                    if path.ends_with("/QuietRead/sync-state.json") {
                        st.put_state_count += 1;
                    }
                    st.files.insert(path, (body, etag.clone()));
                    let resp = format!(
                        "HTTP/1.1 201 Created\r\nETag: {etag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(resp.as_bytes());
                }
                _ => {
                    let _ = stream.write_all(
                        b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        }
    });

    // 构建设备 A 与设备 B 两套独立本地数据库
    let (dir_a, db_a_raw) = setup_temp_env();
    let (dir_b, db_b_raw) = setup_temp_env();
    let db_a = Arc::new(db_a_raw);
    let db_b = Arc::new(db_b_raw);
    let webdav_base = format!("http://{addr}/webdav/");

    let secret_ai = "sk-ai-secret-NEVER-LEAK";
    let secret_tts = "sk-tts-secret-NEVER-LEAK";
    let secret_opds = "opds-secret-NEVER-LEAK";
    let secret_tomato = "tomato-secret-NEVER-LEAK";
    let secret_webdav = "DavPass!2026";

    for db in [&db_a, &db_b] {
        settings_repo::update_app_settings(
            db,
            &AppSettingsPatch {
                ai_api_key: Some(secret_ai.to_string()),
                tts_custom_key: Some(secret_tts.to_string()),
                opds_password: Some(secret_opds.to_string()),
                tomato_password: Some(secret_tomato.to_string()),
                webdav_enabled: Some(true),
                webdav_url: Some(webdav_base.clone()),
                webdav_username: Some("davuser".to_string()),
                webdav_password: Some(secret_webdav.to_string()),
                webdav_sync_books: Some(false),
                ..Default::default()
            },
        )
        .expect("configure device secrets and webdav");
    }

    // 书籍 1：两端通过 external_source_key 对齐（即便书名微调也能对齐）
    let book1_txt = "第一章 初见\n微风轻拂山林。\n\n第二章 问道\n云海翻涌，明月高悬。\n\n第三章 归途\n灯火阑珊处。\n";
    let b1_a_path = dir_a.path().join("book1_a.txt");
    let b1_b_path = dir_b.path().join("book1_b.txt");
    fs::write(&b1_a_path, book1_txt).unwrap();
    fs::write(&b1_b_path, book1_txt).unwrap();

    let b1_a = engine::import_or_update_book(
        &db_a,
        dir_a.path(),
        b1_a_path.to_str().unwrap(),
        ImportOrUpdateOptions {
            external_source_key: Some("tomato:9001"),
            ..Default::default()
        },
        |_| {},
    )
    .book
    .unwrap()
    .id;
    books_repo::update_book_meta(
        &db_a,
        &b1_a,
        &BookMetaPatch {
            title: Some("青山问道录（精校）".to_string()),
            author: Some("沈墨".to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    let b1_b = engine::import_or_update_book(
        &db_b,
        dir_b.path(),
        b1_b_path.to_str().unwrap(),
        ImportOrUpdateOptions {
            external_source_key: Some("tomato:9001"),
            ..Default::default()
        },
        |_| {},
    )
    .book
    .unwrap()
    .id;
    books_repo::update_book_meta(
        &db_b,
        &b1_b,
        &BookMetaPatch {
            title: Some("青山问道录".to_string()),
            author: Some("沈墨".to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    // 书籍 2：无 external_source_key，两端通过标准化 title + author 对齐（且文件内容略有差异模拟不同版本）
    let b2_a_path = dir_a.path().join("b2_a.txt");
    let b2_b_path = dir_b.path().join("b2_b.txt");
    fs::write(&b2_a_path, "第一章 晨雾\n白雾漫过青石桥。\n\n第二章 夜雨\n细雨无声润青苔。\n").unwrap();
    fs::write(&b2_b_path, "第一章 晨雾\n白雾漫过青石桥（修订）。\n\n第二章 夜雨\n细雨无声润青苔。\n").unwrap();
    let b2_a = engine::import_single_book(&db_a, dir_a.path(), b2_a_path.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;
    let b2_b = engine::import_single_book(&db_b, dir_b.path(), b2_b_path.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;
    books_repo::update_book_meta(
        &db_a,
        &b2_a,
        &BookMetaPatch {
            title: Some("《长街 夜话》".to_string()),
            author: Some("林 清".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    books_repo::update_book_meta(
        &db_b,
        &b2_b,
        &BookMetaPatch {
            title: Some("长街夜话".to_string()),
            author: Some("林清".to_string()),
            ..Default::default()
        },
    )
    .unwrap();

    // 准备双端冲突数据：
    // - 书 1：设备 A 进度更新（last_read_at 更新），设备 B 进度较旧
    let base_ts = now_millis() - 60_000;
    reader_repo::save_reading_progress(
        &db_a,
        &SaveProgressPayload {
            book_id: b1_a.clone(),
            chapter_index: 2,
            scroll_ratio: 0.55,
            anchor_snippet: "灯火阑珊处".to_string(),
        },
    )
    .unwrap();
    db_a.with_write(|conn| {
        conn.execute(
            "UPDATE books SET last_read_at = ?1 WHERE id = ?2;",
            rusqlite::params![base_ts + 20_000, b1_a],
        )?;
        Ok(())
    })
    .unwrap();

    reader_repo::save_reading_progress(
        &db_b,
        &SaveProgressPayload {
            book_id: b1_b.clone(),
            chapter_index: 0,
            scroll_ratio: 0.2,
            anchor_snippet: "微风轻拂".to_string(),
        },
    )
    .unwrap();
    db_b.with_write(|conn| {
        conn.execute(
            "UPDATE books SET last_read_at = ?1 WHERE id = ?2;",
            rusqlite::params![base_ts + 2_000, b1_b],
        )?;
        Ok(())
    })
    .unwrap();

    // - 书 2：设备 A 未读（last_read_at = NULL），设备 B 已读完
    reader_repo::save_reading_progress(
        &db_b,
        &SaveProgressPayload {
            book_id: b2_b.clone(),
            chapter_index: 1,
            scroll_ratio: 1.0,
            anchor_snippet: "细雨无声".to_string(),
        },
    )
    .unwrap();
    db_b.with_write(|conn| {
        conn.execute(
            "UPDATE books SET reading_status = 'finished', last_read_at = ?1 WHERE id = ?2;",
            rusqlite::params![base_ts + 30_000, b2_b],
        )?;
        Ok(())
    })
    .unwrap();

    // - 书签：A、B 各建一条不同书签（验证并集且不碰自增 id）
    let bm_a = reader_repo::create_bookmark(
        &db_a,
        &CreateBookmarkPayload {
            book_id: b1_a.clone(),
            chapter_index: 1,
            scroll_ratio: 0.4,
            excerpt: "云海翻涌".to_string(),
            note: Some("来自设备 A".to_string()),
        },
    )
    .unwrap();
    let _bm_b = reader_repo::create_bookmark(
        &db_b,
        &CreateBookmarkPayload {
            book_id: b1_b.clone(),
            chapter_index: 0,
            scroll_ratio: 0.3,
            excerpt: "微风轻拂".to_string(),
            note: Some("来自设备 B".to_string()),
        },
    )
    .unwrap();

    // - 高亮：A 建一条高亮，稍后验证同 ID 按 updated_at 较新者生效
    let hl_a = reader_repo::create_book_highlight(
        &db_a,
        &CreateHighlightPayload {
            book_id: b1_a.clone(),
            chapter_index: 1,
            quote_text: "明月高悬".to_string(),
            prefix_context: "云海翻涌，".to_string(),
            suffix_context: "。".to_string(),
            color: "amber".to_string(),
            note: Some("旧批注".to_string()),
        },
    )
    .unwrap();
    // 在 B 上预置同 id 但 updated_at 更晚的标注
    db_b.with_write(|conn| {
        conn.execute(
            "INSERT INTO book_highlights (id, book_id, chapter_index, quote_text, prefix_context, suffix_context, color, note, created_at, updated_at)
             VALUES (?1, ?2, 1, '明月高悬', '云海翻涌，', '。', 'sage', '设备 B 较新批注', ?3, ?4);",
            rusqlite::params![hl_a.id, b1_b, hl_a.created_at, hl_a.updated_at + 50_000],
        )?;
        Ok(())
    })
    .unwrap();

    // - AI 对话：A、B 各建一条
    let ai_a = ai_repo::insert_book_ai_message(&db_a, &b1_a, 1, "user", "设备A提问", "云海翻涌")
        .unwrap();
    let _ai_b = ai_repo::insert_book_ai_message(&db_b, &b1_b, 1, "assistant", "设备B回答", "")
        .unwrap();

    // - 自定义全局净化规则：A 建一条
    let rule_a = purify_repo::save_purify_rule(
        &db_a,
        &PurifyRuleInput {
            id: None,
            name: "屏蔽测试广告".to_string(),
            pattern: "TEST_AD_LINE".to_string(),
            replacement: String::new(),
            is_regex: false,
            is_enabled: true,
            scope: "global".to_string(),
            book_id: None,
            priority: 88,
        },
    )
    .unwrap();

    // - 每日阅读统计：同日 A=300s, B=720s；另各有独有日期
    reader_repo::record_reading_heartbeat_on_date(&db_a, "2026-12-10", 300, 2).unwrap();
    reader_repo::record_reading_heartbeat_on_date(&db_a, "2026-12-11", 180, 1).unwrap();
    reader_repo::record_reading_heartbeat_on_date(&db_b, "2026-12-10", 300, 1).unwrap();
    reader_repo::record_reading_heartbeat_on_date(&db_b, "2026-12-10", 300, 2).unwrap();
    reader_repo::record_reading_heartbeat_on_date(&db_b, "2026-12-10", 120, 1).unwrap();

    // 在设备 A 写入一条超过 30 天的过期墓碑，验证自动裁剪
    db_a.with_write(|conn| {
        crate::db::record_sync_tombstone(
            conn,
            "highlight",
            "expired_tombstone_000001",
            now_millis() - TOMBSTONE_TTL_MS - 10_000,
        )
    })
    .unwrap();

    let lock_a = Arc::new(AsyncMutex::new(()));
    let lock_b = Arc::new(AsyncMutex::new(()));

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    rt.block_on(async {
        // 1. 测试连接
        let s_a = settings_repo::get_app_settings(&db_a).unwrap();
        let conn_msg = test_connection(&s_a).await.expect("test webdav connection");
        assert!(conn_msg.contains("连接成功"), "conn_msg={conn_msg}");

        // 2. 设备 A 首次同步上传
        let res_a1 = run_sync(
            None,
            Arc::clone(&db_a),
            dir_a.path().to_path_buf(),
            Arc::clone(&lock_a),
            false,
        )
        .await
        .expect("device A first sync");
        assert!(res_a1.uploaded_snapshot);

        // 校验云端 sync-state.json 严格零凭据泄露、零本机路径泄露，且过期墓碑未上传
        {
            let st = server_state.lock().unwrap();
            assert!(st.mkcol_405_count >= 1, "repeated MKCOL should succeed on 405");
            let (raw_json, _) = st
                .files
                .get("/webdav/QuietRead/sync-state.json")
                .expect("remote sync-state.json must exist");
            let text = String::from_utf8_lossy(raw_json);
            for forbidden in [
                secret_ai,
                secret_tts,
                secret_opds,
                secret_tomato,
                secret_webdav,
                "aiApiKey",
                "ttsCustomKey",
                "opdsPassword",
                "tomatoPassword",
                "webdavPassword",
                "expired_tombstone_000001",
                b1_a_path.to_str().unwrap(),
            ] {
                assert!(
                    !text.contains(forbidden),
                    "sync-state.json must not leak `{forbidden}`"
                );
            }
        }

        // 3. 设备 B 拉取合并
        let res_b1 = run_sync(
            None,
            Arc::clone(&db_b),
            dir_b.path().to_path_buf(),
            Arc::clone(&lock_b),
            false,
        )
        .await
        .expect("device B first sync");
        assert_eq!(res_b1.books_matched, 2);
        assert_eq!(res_b1.progress_updated.len(), 1);
        assert_eq!(res_b1.progress_updated[0].book_id, b1_b);
        assert_eq!(res_b1.progress_updated[0].chapter_index, 2);
        assert!(res_b1.uploaded_snapshot);

        // 校验合并前滚动备份 pre-sync-backup.db 落盘且可正常打开校验
        let rolling_backup_b = dir_b.path().join(PRE_SYNC_BACKUP_FILE);
        assert!(rolling_backup_b.is_file(), "pre-sync-backup.db must exist");
        {
            let bak_conn = rusqlite::Connection::open(&rolling_backup_b).unwrap();
            let ok: String = bak_conn
                .query_row("PRAGMA quick_check;", [], |r| r.get(0))
                .unwrap();
            assert_eq!(ok.to_ascii_lowercase(), "ok");
        }

        // 验证 B 端合并结果
        let prog_b1 = reader_repo::get_reading_progress(&db_b, &b1_b).unwrap();
        assert_eq!(prog_b1.chapter_index, 2);
        assert!((prog_b1.scroll_ratio - 0.55).abs() < 0.001);
        assert_eq!(books_repo::get_book_record(&db_b, &b2_b).unwrap().reading_status, "finished");

        let bms_b = reader_repo::list_bookmarks(&db_b, &b1_b).unwrap();
        assert_eq!(bms_b.len(), 2);

        let hls_b = reader_repo::list_book_highlights(&db_b, &b1_b).unwrap();
        assert_eq!(hls_b.len(), 1);
        assert_eq!(hls_b[0].color, "sage");
        assert_eq!(hls_b[0].note, "设备 B 较新批注");

        let ais_b = ai_repo::list_book_ai_messages(&db_b, &b1_b).unwrap();
        assert_eq!(ais_b.len(), 2);

        let rules_b = purify_repo::list_purify_rules(&db_b, None).unwrap();
        assert!(rules_b.iter().any(|r| r.name == "屏蔽测试广告"));

        let day_10_secs: i64 = db_b
            .with_read(|c| {
                Ok(c.query_row(
                    "SELECT duration_seconds FROM daily_reading_stats WHERE stat_date = '2026-12-10';",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(day_10_secs, 720);
        let day_11_secs: i64 = db_b
            .with_read(|c| {
                Ok(c.query_row(
                    "SELECT duration_seconds FROM daily_reading_stats WHERE stat_date = '2026-12-11';",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(day_11_secs, 180);

        // 4. 设备 B 无变更再次同步：命中 304 且不重复 PUT
        let puts_before_304 = server_state.lock().unwrap().put_state_count;
        let res_b2 = run_sync(
            None,
            Arc::clone(&db_b),
            dir_b.path().to_path_buf(),
            Arc::clone(&lock_b),
            true,
        )
        .await
        .expect("device B 304 noop sync");
        assert!(res_b2.remote_not_modified);
        assert!(!res_b2.uploaded_snapshot);
        assert_eq!(server_state.lock().unwrap().put_state_count, puts_before_304);
        assert!(server_state.lock().unwrap().get_304_count >= 1);

        // 5. 设备 B 删除来自 A 的书签、高亮、清空 AI 对话并删除自定义净化规则 -> 即使 GET 命中 304 仍必须 PUT 推送变更与墓碑
        let bm_from_a_on_b = bms_b
            .iter()
            .find(|b| b.note == "来自设备 A")
            .expect("find bookmark from A on B");
        reader_repo::delete_bookmark(&db_b, bm_from_a_on_b.id).unwrap();
        reader_repo::delete_book_highlight(&db_b, &hl_a.id).unwrap();
        ai_repo::clear_book_ai_messages(&db_b, &b1_b).unwrap();
        let rule_on_b = rules_b
            .iter()
            .find(|r| r.name == "屏蔽测试广告")
            .expect("find custom rule on B");
        purify_repo::delete_purify_rule(&db_b, rule_on_b.id).unwrap();

        let res_b3 = run_sync(
            None,
            Arc::clone(&db_b),
            dir_b.path().to_path_buf(),
            Arc::clone(&lock_b),
            false,
        )
        .await
        .expect("device B 304 push tombstones");
        assert!(res_b3.remote_not_modified, "remote should still answer 304");
        assert!(
            res_b3.uploaded_snapshot,
            "local changes after 304 must still PUT snapshot"
        );
        assert_eq!(
            server_state.lock().unwrap().put_state_count,
            puts_before_304 + 1
        );

        // 6. 设备 A 拉取合并：验证墓碑阻止已删条目复活，且连续覆盖 pre-sync-backup.db 不报错，且书 2 状态同步为 finished
        let res_a2 = run_sync(
            None,
            Arc::clone(&db_a),
            dir_a.path().to_path_buf(),
            Arc::clone(&lock_a),
            false,
        )
        .await
        .expect("device A pull tombstones");
        assert_eq!(res_a2.books_matched, 2);
        assert!(dir_a.path().join(PRE_SYNC_BACKUP_FILE).is_file());

        // 再次写覆盖滚动备份，验证 VACUUM INTO 清理临时文件后替换不报错
        db_a.write_rolling_backup(&dir_a.path().join(PRE_SYNC_BACKUP_FILE))
            .expect("overwrite existing pre-sync-backup.db");

        let bms_a_after = reader_repo::list_bookmarks(&db_a, &b1_a).unwrap();
        assert_eq!(bms_a_after.len(), 1, "deleted bookmark must not resurrect");
        assert_ne!(bms_a_after[0].id, bm_a.id);
        assert_eq!(bms_a_after[0].note, "来自设备 B");

        assert!(
            reader_repo::list_book_highlights(&db_a, &b1_a)
                .unwrap()
                .is_empty(),
            "deleted highlight must not resurrect"
        );
        let ais_a_after = ai_repo::list_book_ai_messages(&db_a, &b1_a).unwrap();
        assert!(
            !ais_a_after.iter().any(|m| m.id == ai_a.id),
            "cleared AI messages must not resurrect"
        );
        let rules_a_after = purify_repo::list_purify_rules(&db_a, None).unwrap();
        assert!(
            !rules_a_after.iter().any(|r| r.id == rule_a.id),
            "deleted purify rule must not resurrect"
        );
        assert_eq!(
            books_repo::get_book_record(&db_a, &b2_a).unwrap().reading_status,
            "finished"
        );
        let a_day10: i64 = db_a
            .with_read(|c| {
                Ok(c.query_row(
                    "SELECT duration_seconds FROM daily_reading_stats WHERE stat_date = '2026-12-10';",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(a_day10, 720);

        // 7. 验证开启 webdavSyncBooks 后串行上传小体积原书并被另一端自动下载入库
        for db in [&db_a, &db_b] {
            settings_repo::update_app_settings(
                db,
                &AppSettingsPatch {
                    webdav_sync_books: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        let b3_a_path = dir_a.path().join("云同步新书.txt");
        fs::write(&b3_a_path, "第一章 远方来信\n清风穿堂过，书页微响。\n").unwrap();
        let b3_a = engine::import_single_book(&db_a, dir_a.path(), b3_a_path.to_str().unwrap(), |_| {})
            .book
            .unwrap()
            .id;
        reader_repo::save_reading_progress(
            &db_a,
            &SaveProgressPayload {
                book_id: b3_a.clone(),
                chapter_index: 0,
                scroll_ratio: 0.8,
                anchor_snippet: "清风穿堂过".to_string(),
            },
        )
        .unwrap();

        let res_a3 = run_sync(
            None,
            Arc::clone(&db_a),
            dir_a.path().to_path_buf(),
            Arc::clone(&lock_a),
            false,
        )
        .await
        .expect("device A upload book");
        assert!(res_a3.books_uploaded >= 1);

        let res_b4 = run_sync(
            None,
            Arc::clone(&db_b),
            dir_b.path().to_path_buf(),
            Arc::clone(&lock_b),
            false,
        )
        .await
        .expect("device B download and import book");
        assert_eq!(res_b4.books_imported, 1);
        let all_b_books = books_repo::get_books(&db_b, &Default::default()).unwrap();
        let synced_b3 = all_b_books
            .iter()
            .find(|b| b.title == "云同步新书")
            .expect("synced book should be imported into device B");
        let prog_b3 = reader_repo::get_reading_progress(&db_b, &synced_b3.id).unwrap();
        assert!((prog_b3.scroll_ratio - 0.8).abs() < 0.001);
    });

    stop_flag.store(true, Ordering::Relaxed);
    let _ = server_handle.join();
}

#[test]
fn shelf_groups_crud_dissolve_filter_sort_and_batch_operations() {
    use crate::db::{books_repo, reader_repo, settings_repo};
    use crate::models::{BookQuery, SaveProgressPayload};

    let (dir, db) = setup_temp_env();
    let p1 = dir.path().join("星海漫游.txt");
    let p2 = dir.path().join("古今闲谈.txt");
    let p3 = dir.path().join("山居笔记.txt");
    fs::write(&p1, "第一章 启航\n深空无垠。\n\n第二章 跃迁\n星光如瀑。\n").unwrap();
    fs::write(&p2, "第一章 序言\n古往今来。\n\n第二章 尾声\n时光荏苒。\n").unwrap();
    fs::write(&p3, "第一章 清晨\n松风入户。\n").unwrap();

    let b1 = engine::import_single_book(&db, dir.path(), p1.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;
    let b2 = engine::import_single_book(&db, dir.path(), p2.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;
    let b3 = engine::import_single_book(&db, dir.path(), p3.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;

    // 1. 分组创建、判重、重排与空分组保留
    let g1 = books_repo::create_shelf_group(&db, "科幻").expect("create sci-fi");
    assert_eq!(g1, vec!["科幻".to_string()]);
    assert!(books_repo::create_shelf_group(&db, "科幻").is_err());
    books_repo::create_shelf_group(&db, "历史").expect("create history");
    let g3 = books_repo::create_shelf_group(&db, "空分组").expect("create empty");
    assert_eq!(g3, vec!["科幻", "历史", "空分组"]);

    let reordered = books_repo::reorder_shelf_groups(
        &db,
        &["空分组".to_string(), "历史".to_string(), "科幻".to_string()],
    )
    .expect("reorder groups");
    assert_eq!(reordered, vec!["空分组", "历史", "科幻"]);

    // reset_reader_settings 保留 shelfGroups
    let after_reset = settings_repo::reset_reader_settings(&db).expect("reset reader");
    assert_eq!(after_reset.shelf_groups, vec!["空分组", "历史", "科幻"]);

    // 2. 单本/批量归类与重命名联动
    let moved = books_repo::set_books_group(&db, &[b1.clone(), b2.clone()], "科幻")
        .expect("batch move to sci-fi");
    assert_eq!(moved, 2);

    let items = books_repo::list_shelf_groups(&db).expect("list groups");
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].name, "空分组");
    assert_eq!(items[0].book_count, 0);
    assert_eq!(items[2].name, "科幻");
    assert_eq!(items[2].book_count, 2);

    books_repo::rename_shelf_group(&db, "科幻", "硬科幻").expect("rename group");
    assert_eq!(
        books_repo::get_book_record(&db, &b1).unwrap().group_name,
        "硬科幻"
    );

    // 3. 分组筛选、状态计数与阅读进度排序
    reader_repo::save_reading_progress(
        &db,
        &SaveProgressPayload {
            book_id: b1.clone(),
            chapter_index: 0,
            scroll_ratio: 0.4,
            anchor_snippet: "深空".to_string(),
        },
    )
    .unwrap();
    reader_repo::save_reading_progress(
        &db,
        &SaveProgressPayload {
            book_id: b2.clone(),
            chapter_index: 1,
            scroll_ratio: 0.9,
            anchor_snippet: "时光".to_string(),
        },
    )
    .unwrap();

    let grouped = books_repo::get_books(
        &db,
        &BookQuery {
            group_name: Some("硬科幻".to_string()),
            sort_by: Some("progress".to_string()),
            ..Default::default()
        },
    )
    .expect("filter by group and sort by progress");
    assert_eq!(grouped.len(), 2);
    assert_eq!(grouped[0].id, b2);
    assert_eq!(grouped[1].id, b1);

    let ungrouped = books_repo::get_books(
        &db,
        &BookQuery {
            ungrouped_only: Some(true),
            ..Default::default()
        },
    )
    .expect("filter ungrouped");
    assert_eq!(ungrouped.len(), 1);
    assert_eq!(ungrouped[0].id, b3);

    // 4. 删除分组安全解散：组内书籍自动归入未分组
    let remaining = books_repo::delete_shelf_group(&db, "硬科幻").expect("dissolve group");
    assert_eq!(remaining, vec!["空分组", "历史"]);
    assert_eq!(books_repo::get_book_record(&db, &b1).unwrap().group_name, "");
    assert_eq!(books_repo::get_book_record(&db, &b2).unwrap().group_name, "");

    // 5. 批量标记状态与状态计数校验
    let marked = books_repo::batch_update_books_status(&db, &[b1.clone(), b3.clone()], "finished")
        .expect("batch mark finished");
    assert_eq!(marked, 2);
    let counts = books_repo::get_book_status_counts(&db, &BookQuery::default()).unwrap();
    assert_eq!(counts.all, 3);
    assert_eq!(counts.finished, 2);
    assert_eq!(counts.reading, 1);
    assert_eq!(counts.unread, 0);

    books_repo::batch_update_books_status(&db, &[b1.clone()], "unread").expect("batch reset unread");
    let prog_b1 = reader_repo::get_reading_progress(&db, &b1).unwrap();
    assert_eq!(prog_b1.chapter_index, 0);
    assert_eq!(prog_b1.read_percent, 0.0);

    // 6. 批量移除：验证 delete_local_cache = false 保留缓存、true 清理缓存但保留原始源文件
    let cache_b1 = dir
        .path()
        .join(&books_repo::get_book_record(&db, &b1).unwrap().cache_path);
    let cache_b2 = dir
        .path()
        .join(&books_repo::get_book_record(&db, &b2).unwrap().cache_path);
    assert!(cache_b1.is_file() && cache_b2.is_file());

    let del_keep = engine::batch_delete_books(&db, dir.path(), &[b1.clone()], false)
        .expect("batch delete keeping cache");
    assert_eq!(del_keep, 1);
    assert!(cache_b1.is_file(), "cache must remain when delete_local_cache=false");
    assert!(books_repo::get_book_record(&db, &b1).is_err());

    let del_purge = engine::batch_delete_books(&db, dir.path(), &[b2.clone()], true)
        .expect("batch delete purging cache");
    assert_eq!(del_purge, 1);
    assert!(!cache_b2.exists(), "cache must be deleted when delete_local_cache=true");
    assert!(p2.is_file(), "original source file must never be deleted");
}

#[test]
fn book_custom_cover_resize_encode_cleanup_and_security_guards() {
    use crate::db::books_repo;
    use crate::engine::cover::{
        clear_book_cover, resolve_managed_cover_path, set_book_custom_cover, TARGET_COVER_WIDTH,
    };
    use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

    let (dir, db) = setup_temp_env();
    let txt_path = dir.path().join("封面测试书.txt");
    fs::write(&txt_path, "第一章 序章\n纸页清香。\n").unwrap();
    let book_id = engine::import_single_book(&db, dir.path(), txt_path.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;

    // 1. 构造 720x960 不透明 PNG，验证等比缩放至 360x480 并以 JPG 写入 covers/
    let png_src = dir.path().join("src_large.png");
    let mut rgb_img = RgbImage::new(720, 960);
    for (x, y, pixel) in rgb_img.enumerate_pixels_mut() {
        *pixel = Rgb([(x % 256) as u8, (y % 256) as u8, 128]);
    }
    rgb_img.save_with_format(&png_src, ImageFormat::Png).unwrap();

    let d1 = set_book_custom_cover(&db, dir.path(), &book_id, png_src.to_str().unwrap())
        .expect("set png cover");
    let url1 = d1.summary.cover_url.clone().expect("cover url 1");
    assert!(url1.contains("?v="));
    let rec1 = books_repo::get_book_record(&db, &book_id).unwrap();
    let cov1_rel = rec1.cover_path.clone().expect("cover_path 1");
    assert!(cov1_rel.starts_with("covers/") && cov1_rel.ends_with(".jpg"));
    let cov1_abs = dir.path().join(&cov1_rel);
    assert!(cov1_abs.is_file());

    let loaded1 = image::open(&cov1_abs).expect("decode saved cover 1");
    assert_eq!(loaded1.width(), TARGET_COVER_WIDTH);
    assert_eq!(loaded1.height(), 480);

    // 2. 构造带透明通道的 500x500 WebP，验证等比缩放至 360x360 并保留为 PNG，且旧封面被清理
    let webp_src = dir.path().join("src_alpha.webp");
    let mut rgba_img = RgbaImage::new(500, 500);
    for (_, _, p) in rgba_img.enumerate_pixels_mut() {
        *p = Rgba([80, 120, 90, 180]);
    }
    rgba_img
        .save_with_format(&webp_src, ImageFormat::WebP)
        .unwrap();

    // 稍微等待 2ms 确保时间戳文件名不同
    std::thread::sleep(std::time::Duration::from_millis(2));
    let d2 = set_book_custom_cover(&db, dir.path(), &book_id, webp_src.to_str().unwrap())
        .expect("set webp cover");
    let url2 = d2.summary.cover_url.clone().expect("cover url 2");
    assert_ne!(url1, url2, "cover url cache-busting query must change");
    let rec2 = books_repo::get_book_record(&db, &book_id).unwrap();
    let cov2_rel = rec2.cover_path.clone().expect("cover_path 2");
    assert!(cov2_rel.starts_with("covers/") && cov2_rel.ends_with(".png"));
    let cov2_abs = dir.path().join(&cov2_rel);
    assert!(cov2_abs.is_file());
    assert!(!cov1_abs.exists(), "old custom cover must be cleaned up");

    let loaded2 = image::open(&cov2_abs).expect("decode saved cover 2");
    assert_eq!(loaded2.width(), TARGET_COVER_WIDTH);
    assert_eq!(loaded2.height(), TARGET_COVER_WIDTH);

    // 3. 清除封面：数据库置空且清理文件
    let d3 = clear_book_cover(&db, dir.path(), &book_id).expect("clear cover");
    assert!(d3.summary.cover_url.is_none());
    assert!(!cov2_abs.exists());

    // 4. 安全路径防护：拒绝路径穿越与非法扩展/损坏文件
    let outside = dir.path().join("outside.png");
    fs::write(&outside, b"not-an-image").unwrap();
    assert!(resolve_managed_cover_path(dir.path(), "covers/../outside.png").is_none());
    assert!(resolve_managed_cover_path(dir.path(), "../outside.png").is_none());
    assert!(resolve_managed_cover_path(dir.path(), "covers\\bad.png").is_none());
    assert!(set_book_custom_cover(&db, dir.path(), &book_id, outside.to_str().unwrap()).is_err());
    assert!(outside.is_file(), "external file must never be removed");
}

#[test]
fn webdav_sync_preserves_and_resolves_shelf_groups_without_resurrection() {
    use crate::db::{books_repo, settings_repo};
    use crate::models::{now_millis, AppSettingsPatch};
    use crate::system::webdav::run_sync;
    use std::collections::{HashMap, HashSet};
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;
    use tokio::sync::Mutex as AsyncMutex;

    #[derive(Default)]
    struct DavStore {
        dirs: HashSet<String>,
        files: HashMap<String, (Vec<u8>, String)>,
        etag_seq: u64,
    }

    let store = Arc::new(Mutex::new(DavStore::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock dav");
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();

    let store_s = Arc::clone(&store);
    let stop_s = Arc::clone(&stop);
    let server = thread::spawn(move || {
        while !stop_s.load(Ordering::Relaxed) {
            let (mut stream, _) = match listener.accept() {
                Ok(p) => p,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(8));
                    continue;
                }
                Err(_) => break,
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut header_end = None;
            let mut content_len = 0usize;
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        for line in String::from_utf8_lossy(&raw[..pos]).lines().skip(1) {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if raw.len() >= end + content_len {
                        break;
                    }
                }
            }
            let Some(end) = header_end else {
                continue;
            };
            let head = String::from_utf8_lossy(&raw[..end - 4]);
            let mut lines = head.lines();
            let req_line = lines.next().unwrap_or_default();
            let mut parts = req_line.split_whitespace();
            let method = parts.next().unwrap_or_default().to_string();
            let path = parts.next().unwrap_or_default().to_string();
            let mut hdrs = HashMap::new();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    hdrs.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let body = raw[end..end.saturating_add(content_len).min(raw.len())].to_vec();

            let mut st = store_s.lock().unwrap();
            match method.as_str() {
                "MKCOL" => {
                    let norm = path.trim_end_matches('/').to_string();
                    if st.dirs.insert(norm) {
                        let _ = stream.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    } else {
                        let _ = stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
                "GET" => {
                    if let Some((data, etag)) = st.files.get(&path).cloned() {
                        if hdrs.get("if-none-match").map(String::as_str) == Some(etag.as_str()) {
                            let _ = stream.write_all(format!("HTTP/1.1 304 Not Modified\r\nETag: {etag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
                        } else {
                            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len()).as_bytes());
                            let _ = stream.write_all(&data);
                        }
                    } else {
                        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
                "PUT" => {
                    st.etag_seq += 1;
                    let etag = format!("\"g-{}\"", st.etag_seq);
                    st.files.insert(path, (body, etag.clone()));
                    let _ = stream.write_all(format!("HTTP/1.1 201 Created\r\nETag: {etag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
                }
                _ => {
                    let _ = stream.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
            }
        }
    });

    let (dir_a, db_a_raw) = setup_temp_env();
    let (dir_b, db_b_raw) = setup_temp_env();
    let db_a = Arc::new(db_a_raw);
    let db_b = Arc::new(db_b_raw);
    let dav_url = format!("http://{addr}/dav/");

    for db in [&db_a, &db_b] {
        settings_repo::update_app_settings(
            db,
            &AppSettingsPatch {
                webdav_enabled: Some(true),
                webdav_url: Some(dav_url.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    }

    let txt = "第一章 序\n月色如水。\n";
    let pa = dir_a.path().join("月夜集.txt");
    let pb = dir_b.path().join("月夜集.txt");
    fs::write(&pa, txt).unwrap();
    fs::write(&pb, txt).unwrap();
    let ba = engine::import_single_book(&db_a, dir_a.path(), pa.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;
    let bb = engine::import_single_book(&db_b, dir_b.path(), pb.to_str().unwrap(), |_| {})
        .book
        .unwrap()
        .id;

    // 设备 A 建立分组顺序并将书籍放入「科幻」
    books_repo::create_shelf_group(&db_a, "科幻").unwrap();
    books_repo::create_shelf_group(&db_a, "历史").unwrap();
    books_repo::create_shelf_group(&db_a, "待读").unwrap();
    books_repo::set_books_group(&db_a, &[ba.clone()], "科幻").unwrap();

    let lock_a = Arc::new(AsyncMutex::new(()));
    let lock_b = Arc::new(AsyncMutex::new(()));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        run_sync(None, Arc::clone(&db_a), dir_a.path().to_path_buf(), Arc::clone(&lock_a), false)
            .await
            .expect("A push groups");

        let b_pull = run_sync(None, Arc::clone(&db_b), dir_b.path().to_path_buf(), Arc::clone(&lock_b), false)
            .await
            .expect("B pull groups");
        assert!(b_pull.groups_updated);
        assert_eq!(
            settings_repo::get_app_settings(&db_b).unwrap().shelf_groups,
            vec!["科幻", "历史", "待读"]
        );
        assert_eq!(books_repo::get_book_record(&db_b, &bb).unwrap().group_name, "科幻");

        // 设备 B 稍晚删除「待读」、解散「科幻」（使书归入未分组）并调整分组列表，推送至云端
        let later = now_millis() + 5_000;
        books_repo::delete_shelf_group(&db_b, "待读").unwrap();
        books_repo::delete_shelf_group(&db_b, "科幻").unwrap();
        // 显式推进时间戳，模拟跨设备时钟先后
        db_b.with_write(|conn| {
            conn.execute(
                "UPDATE books SET group_updated_at = ?1 WHERE id = ?2;",
                rusqlite::params![later, bb],
            )?;
            settings_repo::set_shelf_groups_with_ts(conn, &["历史".to_string()], later)?;
            Ok(())
        })
        .unwrap();

        let b_push = run_sync(None, Arc::clone(&db_b), dir_b.path().to_path_buf(), Arc::clone(&lock_b), false)
            .await
            .expect("B push dissolved group");
        assert!(b_push.uploaded_snapshot);

        // 设备 A 拉取合并：验证被删除/解散的分组不会复活，书籍精确归回「未分组」
        let a_pull = run_sync(None, Arc::clone(&db_a), dir_a.path().to_path_buf(), Arc::clone(&lock_a), false)
            .await
            .expect("A pull dissolved group");
        assert!(a_pull.groups_updated);
        assert_eq!(
            settings_repo::get_app_settings(&db_a).unwrap().shelf_groups,
            vec!["历史"]
        );
        assert_eq!(
            books_repo::get_book_record(&db_a, &ba).unwrap().group_name,
            "",
            "book dissolved back to ungrouped must not resurrect old group"
        );
    });

    stop.store(true, Ordering::Relaxed);
    let _ = server.join();
}

#[test]
fn startup_args_extract_valid_book_paths_and_filter_noise() {
    use crate::system::single_instance::{extract_book_paths, extract_book_paths_with_cwd};
    use tempfile::TempDir;

    let dir = TempDir::new().expect("temp dir");
    let epub1 = dir.path().join("novel_one.epub");
    let sub_dir = dir.path().join("sub");
    fs::create_dir_all(&sub_dir).unwrap();
    let txt2 = sub_dir.join("NOVEL_TWO.TXT");
    let quoted_txt = dir.path().join("quoted book.txt");
    let uri_epub = dir.path().join("uri_book.epub");
    let ignored_pdf = dir.path().join("ignored.pdf");
    let fake_epub_dir = dir.path().join("folder.epub");

    fs::write(&epub1, b"epub-1").unwrap();
    fs::write(&txt2, b"txt-2").unwrap();
    fs::write(&quoted_txt, b"quoted").unwrap();
    fs::write(&uri_epub, b"uri").unwrap();
    fs::write(&ignored_pdf, b"pdf").unwrap();
    fs::create_dir_all(&fake_epub_dir).unwrap();

    let file_uri = url::Url::from_file_path(&uri_epub).unwrap().to_string();
    let dup_variant = epub1.to_string_lossy().to_uppercase();
    let args = vec![
        "--minimized".to_string(),
        "-v".to_string(),
        "   ".to_string(),
        epub1.to_string_lossy().to_string(),
        "sub\\NOVEL_TWO.TXT".to_string(),
        format!("\"{}\"", quoted_txt.to_string_lossy()),
        file_uri,
        ignored_pdf.to_string_lossy().to_string(),
        fake_epub_dir.to_string_lossy().to_string(),
        dir.path().join("missing.epub").to_string_lossy().to_string(),
        dup_variant,
    ];

    let extracted = extract_book_paths_with_cwd(args, Some(dir.path()));
    assert_eq!(extracted.len(), 4, "extracted={extracted:?}");
    assert!(extracted.iter().all(|p| !p.starts_with(r"\\?\")));
    assert!(extracted[0].to_lowercase().ends_with("novel_one.epub"));
    assert!(extracted[1].to_lowercase().ends_with("novel_two.txt"));
    assert!(extracted[2].to_lowercase().ends_with("quoted book.txt"));
    assert!(extracted[3].to_lowercase().ends_with("uri_book.epub"));

    // 校验无 cwd 快捷入口可提取绝对路径并自动去重
    let direct = extract_book_paths(vec![
        epub1.to_string_lossy().to_string(),
        epub1.to_string_lossy().to_string(),
        ignored_pdf.to_string_lossy().to_string(),
    ]);
    assert_eq!(direct.len(), 1);
    assert!(direct[0].to_lowercase().ends_with("novel_one.epub"));
}

#[test]
fn expand_import_paths_scans_directories_up_to_five_levels_deep() {
    use crate::engine::expand_import_paths;
    use tempfile::TempDir;

    let dir = TempDir::new().expect("temp dir");
    let direct_txt = dir.path().join("direct.txt");
    let unsupported_md = dir.path().join("readme.md");
    fs::write(&direct_txt, "直接拖入").unwrap();
    fs::write(&unsupported_md, "忽略文档").unwrap();

    let lib_root = dir.path().join("library");
    let l1 = lib_root.join("l1");
    let l2 = l1.join("l2");
    let l3 = l2.join("l3");
    let l4 = l3.join("l4");
    let l5 = l4.join("l5");
    let l6 = l5.join("l6");
    fs::create_dir_all(&l6).unwrap();

    let f0 = lib_root.join("d0.txt");
    let f0_ignored = lib_root.join("note.md");
    let f1 = l1.join("d1.epub");
    let f5 = l5.join("d5.TXT");
    let f6 = l6.join("d6_too_deep.txt");
    fs::write(&f0, "depth 0").unwrap();
    fs::write(&f0_ignored, "ignored").unwrap();
    fs::write(&f1, "depth 1").unwrap();
    fs::write(&f5, "depth 5").unwrap();
    fs::write(&f6, "depth 6 should be ignored").unwrap();

    let raw_inputs = vec![
        direct_txt.to_string_lossy().to_string(),
        unsupported_md.to_string_lossy().to_string(),
        lib_root.to_string_lossy().to_string(),
        f0.to_string_lossy().to_string(), // 重复传入，应去重
        dir.path().join("not_exists.txt").to_string_lossy().to_string(),
    ];

    let expanded = expand_import_paths(&raw_inputs);
    let names: Vec<String> = expanded
        .iter()
        .map(|p| {
            std::path::Path::new(p)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_lowercase()
        })
        .collect();

    assert_eq!(names.len(), 4, "expanded={expanded:?}");
    assert!(names.contains(&"direct.txt".to_string()));
    assert!(names.contains(&"d0.txt".to_string()));
    assert!(names.contains(&"d1.epub".to_string()));
    assert!(names.contains(&"d5.txt".to_string()));
    assert!(!names.contains(&"note.md".to_string()));
    assert!(!names.contains(&"d6_too_deep.txt".to_string()));
}

#[test]
fn redundant_cache_scan_and_clean_preserves_active_assets_and_protected_files() {
    use crate::commands::system::{clean_redundant_cache_in, scan_redundant_cache_in};
    use crate::db::books_repo;
    use crate::engine::cover::set_book_custom_cover;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::time::{Duration, SystemTime};
    use tempfile::TempDir;

    fn set_file_mtime_past(path: &std::path::Path, secs_ago: u64) {
        let target = SystemTime::now() - Duration::from_secs(secs_ago);
        let file = fs::OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open file for set_modified");
        file.set_modified(target).expect("set file modified time");
    }

    let (data_dir, db) = setup_temp_env();
    let ext_dir = TempDir::new().expect("external dir");

    // 导入活跃书籍 A 并配置受管自定义封面
    let ext_book_a = ext_dir.path().join("活跃书A.txt");
    fs::write(&ext_book_a, "第一章 晨雾\n山谷微凉。\n").unwrap();
    let book_a_id = engine::import_single_book(&db, data_dir.path(), ext_book_a.to_str().unwrap(), |_| {})
        .book
        .expect("import book A")
        .id;

    let cover_src = ext_dir.path().join("cover_src.png");
    let mut rgb = RgbImage::new(300, 400);
    for (_, _, px) in rgb.enumerate_pixels_mut() {
        *px = Rgb([100, 120, 140]);
    }
    rgb.save_with_format(&cover_src, ImageFormat::Png).unwrap();
    set_book_custom_cover(&db, data_dir.path(), &book_a_id, cover_src.to_str().unwrap())
        .expect("set custom cover for A");

    let rec_a = books_repo::get_book_record(&db, &book_a_id).unwrap();
    let active_cache_a = data_dir.path().join(&rec_a.cache_path);
    let active_cover_a = data_dir.path().join(rec_a.cover_path.as_deref().unwrap());
    // 将活跃封面、活跃缓存与外部源文件的 mtime 调至 120 秒前，验证其依赖 DB 引用保护而非 60 秒冷却
    set_file_mtime_past(&active_cache_a, 120);
    set_file_mtime_past(&active_cover_a, 120);
    set_file_mtime_past(&ext_book_a, 120);

    // 导入书籍 B 后仅移出书架、保留本地缓存，制造真实孤立缓存
    let ext_book_b = ext_dir.path().join("已删书B.txt");
    fs::write(&ext_book_b, "第一章 归去\n微风拂面。\n").unwrap();
    let book_b_id = engine::import_single_book(&db, data_dir.path(), ext_book_b.to_str().unwrap(), |_| {})
        .book
        .expect("import book B")
        .id;
    let rec_b = books_repo::get_book_record(&db, &book_b_id).unwrap();
    let orphan_cache_b = data_dir.path().join(&rec_b.cache_path);
    engine::batch_delete_books(&db, data_dir.path(), &[book_b_id], false).unwrap();
    assert!(orphan_cache_b.is_file());
    set_file_mtime_past(&orphan_cache_b, 120);

    // 构造过期孤立封面、过期孤立缓存（cache/ 与 books/）与 pre-sync-backup.db.tmp
    let orphan_cover = data_dir.path().join("covers").join("orphan_old.jpg");
    fs::write(&orphan_cover, vec![1u8; 512]).unwrap();
    set_file_mtime_past(&orphan_cover, 120);

    let epub_cache_dir = data_dir.path().join("cache").join("epub");
    fs::create_dir_all(&epub_cache_dir).unwrap();
    let orphan_epub = epub_cache_dir.join("orphan_old.epub");
    fs::write(&orphan_epub, vec![2u8; 1024]).unwrap();
    set_file_mtime_past(&orphan_epub, 120);

    let books_dir = data_dir.path().join("books");
    fs::create_dir_all(&books_dir).unwrap();
    let orphan_books_file = books_dir.join("legacy_orphan.epub");
    fs::write(&orphan_books_file, vec![3u8; 768]).unwrap();
    set_file_mtime_past(&orphan_books_file, 120);

    let pre_sync_tmp = data_dir.path().join("pre-sync-backup.db.tmp");
    fs::write(&pre_sync_tmp, vec![4u8; 256]).unwrap();
    set_file_mtime_past(&pre_sync_tmp, 120);

    // 构造 60 秒内刚写入的孤立文件（必须被安全跳过）
    let recent_cover = data_dir.path().join("covers").join("recent_cover.jpg");
    fs::write(&recent_cover, vec![5u8; 128]).unwrap();
    let recent_cache = data_dir.path().join("cache").join("txt").join("recent.tmp");
    fs::write(&recent_cache, vec![6u8; 128]).unwrap();

    // 构造必须严禁触碰的数据库、同步备份、同步缓存与字体目录文件（mtime 均在 120 秒前）
    let pre_sync_keep = data_dir.path().join("pre-sync-backup.db");
    fs::write(&pre_sync_keep, b"sqlite-backup").unwrap();
    set_file_mtime_past(&pre_sync_keep, 120);

    let webdav_cache = data_dir.path().join("webdav-sync-cache.json");
    fs::write(&webdav_cache, b"{}").unwrap();
    set_file_mtime_past(&webdav_cache, 120);

    let fonts_dir = data_dir.path().join("fonts");
    fs::create_dir_all(&fonts_dir).unwrap();
    let font_file = fonts_dir.join("reader.ttf");
    fs::write(&font_file, b"font-bytes").unwrap();
    set_file_mtime_past(&font_file, 120);

    let expected_orphan_cache_bytes = fs::metadata(&orphan_cache_b).unwrap().len() + 1024 + 768 + 256;

    // 1. 扫描校验
    let scan = scan_redundant_cache_in(&db, data_dir.path()).expect("scan redundant cache");
    assert_eq!(scan.orphan_cover_count, 1);
    assert_eq!(scan.orphan_cover_bytes, 512);
    assert_eq!(scan.redundant_cache_count, 4);
    assert_eq!(scan.redundant_cache_bytes, expected_orphan_cache_bytes);
    assert_eq!(scan.total_reclaimable_bytes, 512 + expected_orphan_cache_bytes);
    assert_eq!(scan.skipped_recent_count, 2);

    // 2. 清理校验
    let cleaned = clean_redundant_cache_in(&db, data_dir.path()).expect("clean redundant cache");
    assert_eq!(cleaned.removed_cover_count, 1);
    assert_eq!(cleaned.removed_cache_count, 4);
    assert_eq!(cleaned.failed_count, 0);
    assert_eq!(cleaned.freed_bytes, scan.total_reclaimable_bytes);

    // 所有过期孤立目标已删除
    assert!(!orphan_cover.exists());
    assert!(!orphan_cache_b.exists());
    assert!(!orphan_epub.exists());
    assert!(!orphan_books_file.exists());
    assert!(!pre_sync_tmp.exists());

    // 所有受保护文件与根目录结构均完好保留
    assert!(active_cover_a.is_file());
    assert!(active_cache_a.is_file());
    assert!(recent_cover.is_file());
    assert!(recent_cache.is_file());
    assert!(data_dir.path().join("quietread.db").is_file());
    assert!(pre_sync_keep.is_file());
    assert!(webdav_cache.is_file());
    assert!(font_file.is_file());
    assert!(ext_book_a.is_file());
    assert!(ext_book_b.is_file());
    assert!(data_dir.path().join("covers").is_dir());
    assert!(data_dir.path().join("cache").is_dir());
    assert!(data_dir.path().join("cache").join("txt").is_dir());
    assert!(epub_cache_dir.is_dir());
    assert!(books_dir.is_dir());

    // 3. 清理后再次扫描应归零（仅保留 2 个 60 秒内新文件被跳过计数）
    let rescan = scan_redundant_cache_in(&db, data_dir.path()).expect("rescan redundant cache");
    assert_eq!(rescan.orphan_cover_count, 0);
    assert_eq!(rescan.redundant_cache_count, 0);
    assert_eq!(rescan.total_reclaimable_bytes, 0);
    assert_eq!(rescan.skipped_recent_count, 2);
}

#[test]
fn mini_window_fade_and_stealth_settings_clamp_roundtrip_and_preserved_on_reset() {
    use crate::db::settings_repo;
    use crate::models::AppSettingsPatch;

    let (_dir, db) = setup_temp_env();
    let defaults = settings_repo::get_app_settings(&db).expect("read default settings");
    assert!(!defaults.mini_auto_fade);
    assert!((defaults.mini_idle_opacity - 0.25).abs() < 1e-6);
    assert!(!defaults.mini_stealth_code_mode);

    // 非法浮点值应被拒绝
    assert!(settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            mini_idle_opacity: Some(f64::NAN),
            ..Default::default()
        },
    )
    .is_err());

    // 越界值应被安全 clamp 到 [0.15, 0.60]
    let low = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            mini_auto_fade: Some(true),
            mini_idle_opacity: Some(0.05),
            mini_stealth_code_mode: Some(true),
            ..Default::default()
        },
    )
    .expect("save low idle opacity");
    assert!(low.mini_auto_fade);
    assert!((low.mini_idle_opacity - 0.15).abs() < 1e-6);
    assert!(low.mini_stealth_code_mode);

    let high = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            mini_idle_opacity: Some(0.95),
            ..Default::default()
        },
    )
    .expect("save high idle opacity");
    assert!((high.mini_idle_opacity - 0.60).abs() < 1e-6);

    let mid = settings_repo::update_app_settings(
        &db,
        &AppSettingsPatch {
            mini_idle_opacity: Some(0.35),
            font_size: Some(26.0),
            ..Default::default()
        },
    )
    .expect("save normal idle opacity");
    assert!((mid.mini_idle_opacity - 0.35).abs() < 1e-6);

    // 恢复默认阅读排版设置时，小窗淡化与伪装配置应保持不变
    let after_reset = settings_repo::reset_reader_settings(&db).expect("reset reader settings");
    assert_eq!(after_reset.font_size, 19.0);
    assert!(after_reset.mini_auto_fade);
    assert!((after_reset.mini_idle_opacity - 0.35).abs() < 1e-6);
    assert!(after_reset.mini_stealth_code_mode);
}

#[test]
fn db_v6_backup_upgrade_to_v7_book_ai_recaps_crud_and_cascade_delete() {
    use crate::db::ai_repo;
    use crate::db::migrations::CURRENT_SCHEMA_VERSION;
    use crate::models::SaveBookAiRecapPayload;

    let (dir, db) = setup_temp_env();
    let sample_a = dir.path().join("recap_book_a.txt");
    let sample_b = dir.path().join("recap_book_b.txt");
    fs::write(&sample_a, "第一章 初见\n微雨初霁。\n\n第二章 同行\n山路蜿蜒。\n").unwrap();
    fs::write(&sample_b, "第一章 远航\n潮水渐涨。\n").unwrap();

    let book_a = engine::import_single_book(&db, dir.path(), sample_a.to_str().unwrap(), |_| {})
        .book
        .expect("import book a")
        .id;
    let book_b = engine::import_single_book(&db, dir.path(), sample_b.to_str().unwrap(), |_| {})
        .book
        .expect("import book b")
        .id;

    // 1. 导出当前库并手动降级为 v6 备份（移除 book_ai_recaps 表并将 user_version 设为 6），验证导入自动平滑升至 v7
    let v6_backup_path = dir.path().join("legacy_v6_backup.db");
    db.export_backup(&v6_backup_path).expect("export backup");
    {
        let conn = rusqlite::Connection::open(&v6_backup_path).expect("open v6 backup");
        conn.execute_batch(
            "DROP TABLE IF EXISTS book_ai_recaps;
             PRAGMA user_version = 6;",
        )
        .expect("downgrade backup to v6");
    }
    db.import_backup(&v6_backup_path)
        .expect("import v6 backup and auto migrate to v7");
    let upgraded_ver: i32 = db
        .with_read(|conn| Ok(conn.query_row("PRAGMA user_version;", [], |r| r.get(0))?))
        .expect("read user_version after import");
    assert_eq!(upgraded_ver, CURRENT_SCHEMA_VERSION);
    assert_eq!(upgraded_ver, 7);

    // 2. book_ai_recaps 读写、覆盖更新与对话表解耦验证
    assert!(ai_repo::get_book_ai_recap(&db, &book_a).unwrap().is_none());

    let saved1 = ai_repo::save_book_ai_recap(
        &db,
        &SaveBookAiRecapPayload {
            book_id: book_a.clone(),
            up_to_chapter_index: 0,
            summary_text: "主角在雨中初遇同伴。".to_string(),
            characters_json: r#"[{"name":"林深","role":"主角","relations":"与沈青同行","status":"出发中"}]"#.to_string(),
        },
    )
    .expect("save recap v1");
    assert_eq!(saved1.up_to_chapter_index, 0);

    std::thread::sleep(std::time::Duration::from_millis(2));
    let saved2 = ai_repo::save_book_ai_recap(
        &db,
        &SaveBookAiRecapPayload {
            book_id: book_a.clone(),
            up_to_chapter_index: 1,
            summary_text: "二人结伴穿越山谷，达成盟约。".to_string(),
            characters_json: r#"[{"name":"林深","role":"主角","relations":"沈青盟友","status":"已抵山顶"}]"#.to_string(),
        },
    )
    .expect("overwrite recap v2");
    assert_eq!(saved2.up_to_chapter_index, 1);
    assert!(saved2.updated_at >= saved1.updated_at);

    let fetched = ai_repo::get_book_ai_recap(&db, &book_a)
        .expect("get recap")
        .expect("recap must exist");
    assert_eq!(fetched.summary_text, "二人结伴穿越山谷，达成盟约。");
    assert!(fetched.characters_json.contains("林深"));
    assert!(
        ai_repo::list_book_ai_messages(&db, &book_a)
            .unwrap()
            .is_empty(),
        "book_ai_recaps must stay decoupled from book_ai_messages"
    );

    ai_repo::save_book_ai_recap(
        &db,
        &SaveBookAiRecapPayload {
            book_id: book_b.clone(),
            up_to_chapter_index: 0,
            summary_text: "船队启航。".to_string(),
            characters_json: "[]".to_string(),
        },
    )
    .expect("save recap for b");

    // 3. 单本删除书籍应级联清理 book_ai_recaps
    engine::delete_book_and_assets(&db, dir.path(), &book_a).expect("delete book a");
    assert!(ai_repo::get_book_ai_recap(&db, &book_a).unwrap().is_none());
    assert!(ai_repo::get_book_ai_recap(&db, &book_b).unwrap().is_some());

    // 4. 批量移除书籍同样级联清理 book_ai_recaps
    let removed = engine::batch_delete_books(&db, dir.path(), std::slice::from_ref(&book_b), true)
        .expect("batch delete book b");
    assert_eq!(removed, 1);
    assert!(ai_repo::get_book_ai_recap(&db, &book_b).unwrap().is_none());
}

#[test]
fn ai_recap_json_parsing_fence_stripping_fallback_and_slice_budget() {
    use crate::models::BookAiCharacter;
    use crate::system::ai::{assemble_recap_chapter_slices, parse_recap_response};

    // 1. 剥离 ```json 代码围栏并解析结构化人物卡
    let fenced = "以下是整理结果：\n```json\n{\n  \"summary\": \"林深寻得玉简并揭开身世线索。\",\n  \"characters\": [\n    {\"name\": \"林深\", \"role\": \"散修\", \"relations\": \"受师兄托付\", \"status\": \"前往北境\"},\n    {\"name\": \"\", \"role\": \"无效空名应跳过\"}\n  ]\n}\n```\n";
    let (summary, chars_json) = parse_recap_response(fenced);
    assert_eq!(summary, "林深寻得玉简并揭开身世线索。");
    let chars: Vec<BookAiCharacter> = serde_json::from_str(&chars_json).expect("valid chars json");
    assert_eq!(chars.len(), 1);
    assert_eq!(chars[0].name, "林深");
    assert_eq!(chars[0].role, "散修");
    assert_eq!(chars[0].relations, "受师兄托付");
    assert_eq!(chars[0].status, "前往北境");

    // 2. 非合法 JSON 输出应优雅降级为纯文本摘要与空角色数组
    let plain = "截至当前章，主角与同伴顺利脱险，下一步计划前往王城查明真相。";
    let (fallback_summary, fallback_chars) = parse_recap_response(plain);
    assert_eq!(fallback_summary, plain);
    assert_eq!(fallback_chars, "[]");

    // 3. 多章切片拼接严格受字数预算约束，且保留临近当前章内容并按正序排列
    let chapters = vec![
        (0, "序章".to_string(), "早".repeat(500)),
        (1, "中途".to_string(), "中".repeat(500)),
        (2, "当前章".to_string(), "近".repeat(500)),
    ];
    let assembled = assemble_recap_chapter_slices(&chapters, 700);
    assert!(assembled.chars().count() <= 720, "assembled={}", assembled.chars().count());
    assert!(assembled.contains("【第 3 章 · 当前章】"));
    let pos_mid = assembled.find("【第 2 章 · 中途】");
    let pos_cur = assembled.find("【第 3 章 · 当前章】").unwrap();
    if let Some(m) = pos_mid {
        assert!(m < pos_cur, "chapters must remain in ascending order");
    }
}

#[test]
fn ai_recap_generate_mock_http_e2e_decoupled_and_spoiler_free() {
    use crate::db::ai_repo;
    use crate::models::AppSettings;
    use crate::system::ai::{generate_book_ai_recap, AiStreamManager, RecapGenerateParams};
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    let captured_bodies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock recap ai");
    let addr = listener.local_addr().unwrap();
    let captured_srv = Arc::clone(&captured_bodies);

    let server_handle = thread::spawn(move || {
        for req_idx in 0..2 {
            let (mut stream, _) = listener.accept().expect("accept recap req");
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut header_end = None;
            let mut content_len = 0usize;
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        for line in String::from_utf8_lossy(&raw[..pos]).lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(end) = header_end {
                    if raw.len() >= end + content_len {
                        break;
                    }
                }
            }
            let body_str = header_end
                .map(|end| String::from_utf8_lossy(&raw[end..]).into_owned())
                .unwrap_or_default();
            captured_srv.lock().unwrap().push(body_str);

            let content = if req_idx == 0 {
                "```json\n{\"summary\":\"第2章高潮剧情秘密\",\"characters\":[{\"name\":\"沈青\",\"role\":\"剑客\",\"relations\":\"主角挚友\",\"status\":\"驻守关隘\"}]}\n```"
            } else {
                "仅覆盖第一章的纯文本摘要内容。"
            };
            let resp_body = serde_json::json!({
                "id": format!("recap-{req_idx}"),
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": content
                    }
                }]
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let (dir, db_raw) = setup_temp_env();
    let db = Arc::new(db_raw);
    let txt_path = dir.path().join("recap_e2e.txt");
    fs::write(
        &txt_path,
        "第一章 启程\n主角离开故乡。\n\n第二章 关隘\n沈青在关隘迎接主角。\n",
    )
    .unwrap();
    let book_id = engine::import_single_book(&db, dir.path(), txt_path.to_str().unwrap(), |_| {})
        .book
        .expect("import book")
        .id;

    let settings = AppSettings {
        ai_base_url: format!("http://{addr}/v1"),
        ai_api_key: String::new(),
        ai_model: "mock-recap-model".to_string(),
        ..AppSettings::default()
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let manager = Arc::new(AiStreamManager::new());

        // 1. 生成至第 2 章（index = 1），验证代码围栏 JSON 解析与持久化且不写入普通对话表
        let t1 = manager.register("recap-1");
        let r1 = generate_book_ai_recap(
            Arc::clone(&db),
            dir.path(),
            Arc::clone(&manager),
            settings.clone(),
            RecapGenerateParams {
                request_id: "recap-1".to_string(),
                book_id: book_id.clone(),
                current_chapter_index: 1,
            },
            t1,
        )
        .await
        .expect("generate recap ch 1");
        assert_eq!(r1.up_to_chapter_index, 1);
        assert_eq!(r1.summary_text, "第2章高潮剧情秘密");
        assert!(r1.characters_json.contains("沈青"));
        assert!(ai_repo::list_book_ai_messages(&db, &book_id).unwrap().is_empty());

        // 2. 倒回第 1 章（index = 0）重生成：旧第 2 章提要不得传给模型（防剧透），纯文本降级正常保存
        let t2 = manager.register("recap-2");
        let r2 = generate_book_ai_recap(
            Arc::clone(&db),
            dir.path(),
            Arc::clone(&manager),
            settings.clone(),
            RecapGenerateParams {
                request_id: "recap-2".to_string(),
                book_id: book_id.clone(),
                current_chapter_index: 0,
            },
            t2,
        )
        .await
        .expect("generate recap ch 0 fallback");
        assert_eq!(r2.up_to_chapter_index, 0);
        assert_eq!(r2.summary_text, "仅覆盖第一章的纯文本摘要内容。");
        assert_eq!(r2.characters_json, "[]");
    });

    let _ = server_handle.join();
    let bodies = captured_bodies.lock().unwrap();
    assert_eq!(bodies.len(), 2);
    assert!(
        !bodies[1].contains("第2章高潮剧情秘密"),
        "older chapter regeneration must not leak future recap"
    );
}

#[test]
fn sandbox_secret_keyfile_encrypt_decrypt_roundtrip_and_tamper_rejection() {
    use crate::system::secret::{
        decrypt_secret, decrypt_with_sandbox_key, encrypt_with_sandbox_key, is_encrypted_secret,
        load_or_create_sandbox_key_in, SANDBOX_KEY_FILE_NAME,
    };

    let dir = tempfile::tempdir().expect("create temp sandbox dir");
    let key1 = load_or_create_sandbox_key_in(dir.path()).expect("create sandbox key");
    let key2 = load_or_create_sandbox_key_in(dir.path()).expect("reload sandbox key");
    assert_eq!(key1, key2, "sandbox key must be stably persisted and reused");
    assert!(dir.path().join(SANDBOX_KEY_FILE_NAME).is_file());

    // 空串保持原样
    assert_eq!(encrypt_with_sandbox_key(&key1, "").unwrap(), "");

    // 同一明文多次加密应生成不同随机 nonce 的密文且绝不包含明文
    let plain = "WebDAV#Secret_iOS_2026!静阅";
    let enc_a = encrypt_with_sandbox_key(&key1, plain).expect("encrypt a");
    let enc_b = encrypt_with_sandbox_key(&key1, plain).expect("encrypt b");
    assert!(is_encrypted_secret(&enc_a));
    assert!(enc_a.starts_with("sandbox_hex:"));
    assert_ne!(enc_a, enc_b);
    assert!(!enc_a.contains(plain));
    assert_eq!(decrypt_with_sandbox_key(&key1, &enc_a).as_deref(), Some(plain));
    assert_eq!(decrypt_with_sandbox_key(&key1, &enc_b).as_deref(), Some(plain));

    // 篡改密文任意字节应被 HMAC-SHA256 拦截
    let mut tampered = enc_a.clone().into_bytes();
    let last_idx = tampered.len() - 1;
    tampered[last_idx] = if tampered[last_idx] == b'0' { b'1' } else { b'0' };
    let tampered_str = String::from_utf8(tampered).unwrap();
    assert_eq!(decrypt_with_sandbox_key(&key1, &tampered_str), None);

    // 另一台设备的不同密钥无法解密
    let other_dir = tempfile::tempdir().expect("create other sandbox dir");
    let other_key = load_or_create_sandbox_key_in(other_dir.path()).expect("create other key");
    assert_ne!(key1, other_key);
    assert_eq!(decrypt_with_sandbox_key(&other_key, &enc_a), None);

    // Windows 宿主遇到非本平台 sandbox_hex: 前缀时必须安全降级为空串，不得透传原始密文
    #[cfg(target_os = "windows")]
    assert_eq!(decrypt_secret(&enc_a), "");
}

#[test]
fn redundant_cache_cleaner_protects_sandbox_key_file() {
    use crate::commands::system::{clean_redundant_cache_with_options, scan_redundant_cache_with_options};
    use crate::system::secret::SANDBOX_KEY_FILE_NAME;
    use std::time::{Duration, SystemTime};

    let (dir, db) = setup_temp_env();
    let root_key = dir.path().join(SANDBOX_KEY_FILE_NAME);
    let covers_dir = dir.path().join("covers");
    let cache_dir = dir.path().join("cache");
    fs::create_dir_all(&covers_dir).unwrap();
    fs::create_dir_all(&cache_dir).unwrap();
    let misplaced_key = cache_dir.join(SANDBOX_KEY_FILE_NAME);
    fs::write(&root_key, b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        .unwrap();
    fs::write(&misplaced_key, b"protected-key-copy").unwrap();

    let scan = scan_redundant_cache_with_options(&db, dir.path(), SystemTime::now(), Duration::ZERO)
        .expect("scan with sandbox key");
    assert_eq!(scan.orphan_cover_count, 0);
    assert_eq!(scan.redundant_cache_count, 0);

    let clean =
        clean_redundant_cache_with_options(&db, dir.path(), SystemTime::now(), Duration::ZERO)
            .expect("clean with sandbox key");
    assert_eq!(clean.removed_cache_count, 0);
    assert!(root_key.is_file());
    assert!(misplaced_key.is_file());
}

#[test]
fn extract_book_paths_from_urls_filters_and_deduplicates() {
    use crate::system::single_instance::extract_book_paths_from_urls;
    use url::Url;

    let dir = tempfile::tempdir().expect("create temp url dir");
    let epub = dir.path().join("sample.epub");
    let txt = dir.path().join("notes.txt");
    let pdf = dir.path().join("ignored.pdf");
    let missing = dir.path().join("missing.epub");
    fs::write(&epub, b"epub").unwrap();
    fs::write(&txt, b"txt").unwrap();
    fs::write(&pdf, b"pdf").unwrap();

    let urls = vec![
        Url::from_file_path(&epub).unwrap(),
        Url::from_file_path(&epub).unwrap(),
        Url::from_file_path(&txt).unwrap(),
        Url::from_file_path(&pdf).unwrap(),
        Url::from_file_path(&missing).unwrap(),
        Url::parse("https://example.com/book.epub").unwrap(),
    ];

    let extracted = extract_book_paths_from_urls(&urls);
    assert_eq!(extracted.len(), 2);
    assert!(extracted.iter().any(|p| p.ends_with("sample.epub")));
    assert!(extracted.iter().any(|p| p.ends_with("notes.txt")));
}
