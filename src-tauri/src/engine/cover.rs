use crate::db::{books_repo, replace_file, DbManager};
use crate::error::{AppError, AppResult};
use crate::models::{is_valid_book_id, now_millis, BookDetail};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use std::fs::{self, File};
use std::io::{BufWriter, Cursor, Read};
use std::path::{Component, Path, PathBuf};

pub const MAX_CUSTOM_COVER_BYTES: u64 = 20 * 1024 * 1024;
pub const TARGET_COVER_WIDTH: u32 = 360;
const MAX_SOURCE_DIMENSION: u32 = 16_384;
const MAX_DECODE_ALLOC_BYTES: u64 = 128 * 1024 * 1024;
const JPEG_QUALITY: u8 = 88;

/// 将本地图片（PNG/JPG/WebP）校验、等比缩放至宽不超过 360px 并编码写入应用 covers/ 目录，同时安全清理旧封面
pub fn set_book_custom_cover(
    db: &DbManager,
    data_dir: &Path,
    book_id: &str,
    image_path: &str,
) -> AppResult<BookDetail> {
    if !is_valid_book_id(book_id) {
        return Err(AppError::InvalidArgument("无效的书籍标识".to_string()));
    }
    let clean_path = image_path.trim();
    if clean_path.is_empty() {
        return Err(AppError::InvalidArgument("图片路径不能为空".to_string()));
    }
    let src_path = Path::new(clean_path);
    if !src_path.is_file() {
        return Err(AppError::NotFound("选择的图片文件不存在".to_string()));
    }

    // 读取前先按元数据校验文件大小（<= 20 MiB），防止读取超大文件
    let file_len = fs::metadata(src_path)?.len();
    if file_len == 0 {
        return Err(AppError::InvalidArgument("图片文件内容为空".to_string()));
    }
    if file_len > MAX_CUSTOM_COVER_BYTES {
        return Err(AppError::InvalidArgument(
            "封面图片体积超过 20 MiB 上限，请选择更小的图片".to_string(),
        ));
    }

    // 确认书籍存在后再执行解码与落盘
    let _existing = books_repo::get_book_record(db, book_id)?;

    // 二次使用 take 硬限制字节读取，防止 TOCTOU 文件膨胀
    let mut raw_bytes = Vec::with_capacity(file_len as usize);
    File::open(src_path)?
        .take(MAX_CUSTOM_COVER_BYTES + 1)
        .read_to_end(&mut raw_bytes)?;
    if raw_bytes.len() as u64 > MAX_CUSTOM_COVER_BYTES {
        return Err(AppError::InvalidArgument(
            "封面图片体积超过 20 MiB 上限".to_string(),
        ));
    }

    let mut reader = ImageReader::new(Cursor::new(&raw_bytes))
        .with_guessed_format()
        .map_err(|e| AppError::UnsupportedFormat(format!("无法识别图片格式：{e}")))?;

    let format = reader.format().ok_or_else(|| {
        AppError::UnsupportedFormat("仅支持 PNG、JPG 与 WebP 格式图片".to_string())
    })?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err(AppError::UnsupportedFormat(
            "仅支持 PNG、JPG 与 WebP 格式图片".to_string(),
        ));
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_DIMENSION);
    limits.max_image_height = Some(MAX_SOURCE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits);

    let decoded = reader
        .decode()
        .map_err(|e| AppError::InvalidArgument(format!("解码封面图片失败：{e}")))?;

    let resized = resize_cover_image(decoded, TARGET_COVER_WIDTH);
    let preserve_alpha = has_non_opaque_alpha(&resized);
    let ext = if preserve_alpha { "png" } else { "jpg" };

    let covers_dir = data_dir.join("covers");
    fs::create_dir_all(&covers_dir)?;
    let stamp = now_millis();
    let file_name = format!("{book_id}-{stamp}.{ext}");
    let new_rel = format!("covers/{file_name}");
    let target_abs = covers_dir.join(&file_name);
    let tmp_abs = covers_dir.join(format!("{file_name}.tmp"));

    if let Err(err) = encode_cover_to_file(&resized, preserve_alpha, &tmp_abs) {
        let _ = fs::remove_file(&tmp_abs);
        return Err(err);
    }
    if let Err(err) = replace_file(&tmp_abs, &target_abs) {
        let _ = fs::remove_file(&tmp_abs);
        return Err(err.into());
    }

    let (old_cover_rel, detail) =
        match books_repo::update_book_cover_path(db, book_id, Some(&new_rel)) {
            Ok(pair) => pair,
            Err(err) => {
                let _ = fs::remove_file(&target_abs);
                return Err(err);
            }
        };

    if let Some(old_rel) = old_cover_rel.as_deref() {
        if old_rel != new_rel {
            remove_managed_cover_file(data_dir, old_rel);
        }
    }

    Ok(detail)
}

/// 清除书籍自定义封面（恢复默认素雅纸质封面）并安全删除受管旧封面文件
pub fn clear_book_cover(db: &DbManager, data_dir: &Path, book_id: &str) -> AppResult<BookDetail> {
    if !is_valid_book_id(book_id) {
        return Err(AppError::InvalidArgument("无效的书籍标识".to_string()));
    }
    let (old_cover_rel, detail) = books_repo::update_book_cover_path(db, book_id, None)?;
    if let Some(old_rel) = old_cover_rel.as_deref() {
        remove_managed_cover_file(data_dir, old_rel);
    }
    Ok(detail)
}

/// 严格校验目标路径位于应用数据目录的 covers/ 子目录内再删除，防止任何路径穿越误删外部文件
pub fn remove_managed_cover_file(data_dir: &Path, rel_path: &str) {
    let Some(target) = resolve_managed_cover_path(data_dir, rel_path) else {
        return;
    };
    if target.is_file() {
        let _ = fs::remove_file(target);
    }
}

pub fn resolve_managed_cover_path(data_dir: &Path, rel_path: &str) -> Option<PathBuf> {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.contains('\0') {
        return None;
    }
    let rel = Path::new(trimmed);
    let mut comps = rel.components();
    match (comps.next(), comps.next(), comps.next()) {
        (Some(Component::Normal(dir)), Some(Component::Normal(file_name)), None)
            if dir == "covers" && !file_name.is_empty() =>
        {
            let covers_dir = data_dir.join("covers");
            let candidate = covers_dir.join(file_name);
            // 若父目录与目标均已存在，进一步通过规范路径核验未逃逸 covers 目录
            if let (Ok(canon_dir), Ok(canon_target)) =
                (fs::canonicalize(&covers_dir), fs::canonicalize(&candidate))
            {
                if !canon_target.starts_with(&canon_dir) {
                    return None;
                }
            }
            Some(candidate)
        }
        _ => None,
    }
}

fn resize_cover_image(img: DynamicImage, max_width: u32) -> DynamicImage {
    let width = img.width();
    let height = img.height();
    if width == 0 || height == 0 || width <= max_width {
        return img;
    }
    let target_height = ((height as u64 * max_width as u64 + (width as u64 / 2)) / width as u64)
        .max(1) as u32;
    img.resize_exact(max_width, target_height, FilterType::Lanczos3)
}

fn has_non_opaque_alpha(img: &DynamicImage) -> bool {
    if !img.color().has_alpha() {
        return false;
    }
    let rgba = img.to_rgba8();
    rgba.pixels().any(|p| p.0[3] < 255)
}

fn encode_cover_to_file(img: &DynamicImage, as_png: bool, dest: &Path) -> AppResult<()> {
    let file = File::create(dest)?;
    let mut writer = BufWriter::new(file);
    if as_png {
        img.write_to(&mut writer, ImageFormat::Png)
            .map_err(|e| AppError::Internal(format!("编码 PNG 封面失败：{e}")))?;
    } else {
        let rgb = img.to_rgb8();
        let encoder = JpegEncoder::new_with_quality(&mut writer, JPEG_QUALITY);
        rgb.write_with_encoder(encoder)
            .map_err(|e| AppError::Internal(format!("编码 JPEG 封面失败：{e}")))?;
    }
    Ok(())
}
