use crate::db::books_repo;
use crate::engine::epub::{allowed_image_mime, read_epub_image_resource, ResourceError};
use crate::models::is_valid_book_id;
use crate::state::AppState;
use std::fs;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Manager};

/// Windows WebView2 使用 http://<scheme>.localhost 承载自定义协议，Apple WKWebView 等非 Windows 平台使用 <scheme>://localhost
#[cfg(target_os = "windows")]
pub const QUIETREAD_PROTOCOL_ORIGIN: &str = "http://quietread.localhost";

#[cfg(not(target_os = "windows"))]
pub const QUIETREAD_PROTOCOL_ORIGIN: &str = "quietread://localhost";

pub fn handle_quietread_protocol(app: &AppHandle, request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    if request.method() != tauri::http::Method::GET {
        return empty_status(StatusCode::METHOD_NOT_ALLOWED);
    }

    let state = app.state::<AppState>();
    let raw_path = request.uri().path().trim_start_matches('/');

    if let Some(rest) = raw_path.strip_prefix("epub/") {
        let Some((book_id, inner_path)) = rest.split_once('/') else {
            return empty_status(StatusCode::BAD_REQUEST);
        };
        if !is_valid_book_id(book_id) || inner_path.is_empty() {
            return empty_status(StatusCode::FORBIDDEN);
        }
        let epub_path = state
            .data_dir
            .join("cache")
            .join("epub")
            .join(format!("{book_id}.epub"));
        return match read_epub_image_resource(&epub_path, inner_path) {
            Ok((bytes, mime)) => image_response(bytes, mime),
            Err(ResourceError::Forbidden) => empty_status(StatusCode::FORBIDDEN),
            Err(ResourceError::NotFound) => empty_status(StatusCode::NOT_FOUND),
        };
    }

    if let Some(book_id) = raw_path.strip_prefix("cover/") {
        if !is_valid_book_id(book_id) {
            return empty_status(StatusCode::FORBIDDEN);
        }
        let Ok(record) = books_repo::get_book_record(&state.db, book_id) else {
            return empty_status(StatusCode::NOT_FOUND);
        };
        let Some(cover_rel) = record.cover_path.as_deref() else {
            return empty_status(StatusCode::NOT_FOUND);
        };
        if !cover_rel.starts_with("covers/") || cover_rel.contains("..") || cover_rel.contains('\\')
        {
            return empty_status(StatusCode::FORBIDDEN);
        }
        let Some(mime) = allowed_image_mime(cover_rel) else {
            return empty_status(StatusCode::FORBIDDEN);
        };
        let cover_abs = state.data_dir.join(cover_rel);
        return match fs::read(cover_abs) {
            Ok(bytes) => image_response(bytes, mime),
            Err(_) => empty_status(StatusCode::NOT_FOUND),
        };
    }

    empty_status(StatusCode::NOT_FOUND)
}

fn image_response(bytes: Vec<u8>, mime: &'static str) -> Response<Vec<u8>> {
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header("X-Content-Type-Options", "nosniff")
        .header(header::CACHE_CONTROL, "private, max-age=3600");

    if mime == "image/svg+xml" {
        builder = builder.header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'",
        );
    }

    builder.body(bytes).unwrap_or_else(|_| empty_status(StatusCode::INTERNAL_SERVER_ERROR))
}

fn empty_status(status: StatusCode) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("X-Content-Type-Options", "nosniff")
        .body(Vec::new())
        .unwrap_or_default()
}
