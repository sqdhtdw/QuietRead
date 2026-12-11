use crate::error::{AppError, AppResult};
use tauri::WebviewWindow;

pub const MIN_OPACITY: f64 = 0.35;
pub const FULL_OPACITY_THRESHOLD: f64 = 0.999;

/// 设置主窗口不透明度；当 opacity >= 0.999 时移除 WS_EX_LAYERED 样式位以消除 DWM 分层合成开销
#[cfg(windows)]
pub fn apply_window_opacity(window: &WebviewWindow, opacity: f64) -> AppResult<f64> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos,
        GWL_EXSTYLE, LWA_ALPHA, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        WS_EX_LAYERED,
    };

    if !opacity.is_finite() {
        return Err(AppError::InvalidArgument("透明度数值无效".to_string()));
    }
    let clamped = opacity.clamp(MIN_OPACITY, 1.0);
    let raw_hwnd = window
        .hwnd()
        .map_err(|e| AppError::Internal(format!("获取窗口句柄失败：{e}")))?;
    let hwnd = raw_hwnd.0 as HWND;
    let layered = WS_EX_LAYERED as isize;

    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if clamped >= FULL_OPACITY_THRESHOLD {
            if (ex_style & layered) != 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !layered);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
            Ok(1.0)
        } else {
            if (ex_style & layered) == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style | layered);
            }
            let alpha = (clamped * 255.0).round().clamp(89.0, 254.0) as u8;
            if SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA) == 0 {
                return Err(AppError::Internal("应用窗口透明度失败".to_string()));
            }
            Ok(clamped)
        }
    }
}

#[cfg(not(windows))]
pub fn apply_window_opacity(_window: &WebviewWindow, opacity: f64) -> AppResult<f64> {
    if !opacity.is_finite() {
        return Err(AppError::InvalidArgument("透明度数值无效".to_string()));
    }
    let clamped = opacity.clamp(MIN_OPACITY, 1.0);
    Ok(if clamped >= FULL_OPACITY_THRESHOLD {
        1.0
    } else {
        clamped
    })
}
