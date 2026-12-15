pub const NORMAL_MIN_WIDTH: f64 = 680.0;
pub const NORMAL_MIN_HEIGHT: f64 = 480.0;
pub const MINI_MIN_WIDTH: i64 = 280;
pub const MINI_MAX_WIDTH: i64 = 900;
pub const MINI_MIN_HEIGHT: i64 = 160;
pub const MINI_MAX_HEIGHT: i64 = 720;

#[cfg(target_os = "windows")]
mod imp {
    use super::{
        MINI_MAX_HEIGHT, MINI_MAX_WIDTH, MINI_MIN_HEIGHT, MINI_MIN_WIDTH, NORMAL_MIN_HEIGHT,
        NORMAL_MIN_WIDTH,
    };
    use crate::db::{settings_repo, DbManager};
    use crate::error::{AppError, AppResult};
    use crate::models::{AppSettings, AppSettingsPatch};
    use crate::system::opacity;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use tauri::{Emitter, LogicalSize, PhysicalPosition, PhysicalSize, Position, Size, WebviewWindow};

    const TRANSITION_GUARD: Duration = Duration::from_millis(280);
    const RESIZE_SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

    #[derive(Clone, serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct MiniWindowResizedEvent {
        width: i64,
        height: i64,
    }

    #[derive(Debug, Clone)]
    struct MiniWindowSnapshot {
        outer_position: Option<PhysicalPosition<i32>>,
        outer_size: PhysicalSize<u32>,
        was_maximized: bool,
        was_fullscreen: bool,
        was_always_on_top: bool,
        window_opacity: f64,
    }

    #[derive(Default)]
    struct MiniWindowInner {
        snapshot: Option<MiniWindowSnapshot>,
        ignore_resize_until: Option<Instant>,
        pending_size: Option<(i64, i64)>,
        resize_seq: u64,
        is_faded: bool,
    }

    /// 摸鱼小窗内存状态机：保存普通窗口快照并安全隔离小窗尺寸/透明度/置顶，绝不污染普通窗口默认配置
    #[derive(Clone, Default)]
    pub struct MiniWindowManager {
        inner: Arc<Mutex<MiniWindowInner>>,
    }

    impl MiniWindowManager {
        pub fn new() -> Self {
            Self::default()
        }

        pub fn is_active(&self) -> bool {
            self.inner
                .lock()
                .map(|guard| guard.snapshot.is_some())
                .unwrap_or(false)
        }

        pub fn set_mode(
            &self,
            window: &WebviewWindow,
            db: &DbManager,
            enabled: bool,
        ) -> AppResult<bool> {
            if enabled {
                self.enter(window, db)
            } else {
                self.exit(window, db)
            }
        }

        fn enter(&self, window: &WebviewWindow, db: &DbManager) -> AppResult<bool> {
            if self.is_active() {
                return Ok(true);
            }

            let settings = settings_repo::get_app_settings(db)?;
            let was_fullscreen = window.is_fullscreen().unwrap_or(false);
            let was_maximized = window.is_maximized().unwrap_or(false);
            let was_always_on_top = window
                .is_always_on_top()
                .unwrap_or(settings.always_on_top);
            let outer_position = window.outer_position().ok();
            let outer_size = window
                .outer_size()
                .unwrap_or(PhysicalSize::new(1120, 760));

            {
                let mut guard = self
                    .inner
                    .lock()
                    .map_err(|_| AppError::Internal("小窗状态锁异常".to_string()))?;
                if guard.snapshot.is_some() {
                    return Ok(true);
                }
                guard.snapshot = Some(MiniWindowSnapshot {
                    outer_position,
                    outer_size,
                    was_maximized,
                    was_fullscreen,
                    was_always_on_top,
                    window_opacity: settings.window_opacity,
                });
                guard.ignore_resize_until = Some(Instant::now() + TRANSITION_GUARD);
                guard.pending_size = None;
                guard.resize_seq = guard.resize_seq.wrapping_add(1);
                guard.is_faded = false;
            }

            if was_fullscreen {
                let _ = window.set_fullscreen(false);
            }
            if was_maximized {
                let _ = window.unmaximize();
            }

            // 先临时放宽最小宽高（tauri.conf.json 默认锁定 680x480），避免小窗尺寸被 Win32 拦截
            window
                .set_min_size(Some(Size::Logical(LogicalSize::new(
                    MINI_MIN_WIDTH as f64,
                    MINI_MIN_HEIGHT as f64,
                ))))
                .map_err(|e| AppError::Internal(format!("调整小窗最小尺寸失败：{e}")))?;

            let target_w = settings
                .mini_window_width
                .clamp(MINI_MIN_WIDTH, MINI_MAX_WIDTH) as f64;
            let target_h = settings
                .mini_window_height
                .clamp(MINI_MIN_HEIGHT, MINI_MAX_HEIGHT) as f64;
            if let Err(err) = window.set_size(Size::Logical(LogicalSize::new(target_w, target_h))) {
                let _ = self.exit(window, db);
                return Err(AppError::Internal(format!("切换至小窗尺寸失败：{err}")));
            }

            let _ = window.set_always_on_top(settings.mini_window_always_on_top);
            let mini_alpha = (settings.mini_window_opacity.clamp(30, 100) as f64) / 100.0;
            let _ = opacity::apply_window_opacity_with_min(
                window,
                mini_alpha,
                opacity::MIN_MINI_OPACITY,
            );

            self.extend_transition_guard();
            Ok(true)
        }

        fn exit(&self, window: &WebviewWindow, db: &DbManager) -> AppResult<bool> {
            let (snapshot, pending_size) = {
                let mut guard = self
                    .inner
                    .lock()
                    .map_err(|_| AppError::Internal("小窗状态锁异常".to_string()))?;
                let Some(snap) = guard.snapshot.take() else {
                    return Ok(false);
                };
                guard.ignore_resize_until = Some(Instant::now() + TRANSITION_GUARD);
                guard.resize_seq = guard.resize_seq.wrapping_add(1);
                guard.is_faded = false;
                (snap, guard.pending_size.take())
            };

            if let Some((width, height)) = pending_size {
                let _ = persist_mini_size(db, width, height);
                let _ = window.emit(
                    "app://mini-window-resized",
                    MiniWindowResizedEvent { width, height },
                );
            }

            let _ = window.set_min_size(Some(Size::Logical(LogicalSize::new(
                NORMAL_MIN_WIDTH,
                NORMAL_MIN_HEIGHT,
            ))));
            let _ = window.set_size(Size::Physical(snapshot.outer_size));
            if let Some(pos) = snapshot.outer_position {
                let _ = window.set_position(Position::Physical(pos));
            }
            if snapshot.was_maximized {
                let _ = window.maximize();
            }
            if snapshot.was_fullscreen {
                let _ = window.set_fullscreen(true);
            }
            let _ = window.set_always_on_top(snapshot.was_always_on_top);
            let target_opacity = settings_repo::get_app_settings(db)
                .map(|s| s.window_opacity)
                .unwrap_or(snapshot.window_opacity);
            let _ = opacity::apply_window_opacity(window, target_opacity);

            self.extend_transition_guard();
            Ok(false)
        }

        /// 老板键或系统托盘恢复显示主窗口时重新确认小窗最小尺寸约束，防止被系统重置为 680x480
        pub fn reassert_constraints_if_active(&self, window: &WebviewWindow) {
            if !self.is_active() {
                return;
            }
            self.extend_transition_guard();
            let _ = window.set_min_size(Some(Size::Logical(LogicalSize::new(
                MINI_MIN_WIDTH as f64,
                MINI_MIN_HEIGHT as f64,
            ))));
        }

        /// 摸鱼小窗失焦/悬停临时淡化切换（绝不修改持久化透明度配置；退出小窗自动复位）
        pub fn set_fade_state(
            &self,
            window: &WebviewWindow,
            db: &DbManager,
            faded: bool,
        ) -> AppResult<f64> {
            if !self.is_active() {
                let main_opacity = settings_repo::get_app_settings(db)
                    .map(|s| s.window_opacity)
                    .unwrap_or(1.0);
                return Ok(main_opacity);
            }
            let settings = settings_repo::get_app_settings(db)?;
            let effective_faded = faded && settings.mini_auto_fade;
            if let Ok(mut guard) = self.inner.lock() {
                if guard.snapshot.is_none() {
                    return Ok(settings.window_opacity);
                }
                guard.is_faded = effective_faded;
            }
            if effective_faded {
                let target = settings.mini_idle_opacity.clamp(0.15, 0.60);
                opacity::apply_window_opacity_with_min(
                    window,
                    target,
                    opacity::MIN_MINI_IDLE_OPACITY,
                )
            } else {
                let mini_alpha = (settings.mini_window_opacity.clamp(30, 100) as f64) / 100.0;
                opacity::apply_window_opacity_with_min(window, mini_alpha, opacity::MIN_MINI_OPACITY)
            }
        }

        /// 若当前处于小窗态，即时刷新小窗置顶、透明度或失焦淡化偏好（不影响普通窗口快照）
        pub fn apply_live_preferences_if_active(
            &self,
            window: &WebviewWindow,
            opacity_pct: Option<i64>,
            always_on_top: Option<bool>,
            auto_fade: Option<bool>,
            idle_opacity: Option<f64>,
            current_settings: &AppSettings,
        ) {
            if !self.is_active() {
                return;
            }
            if let Some(pin) = always_on_top {
                let _ = window.set_always_on_top(pin);
            }
            let currently_faded = self
                .inner
                .lock()
                .map(|mut guard| {
                    if auto_fade == Some(false) {
                        guard.is_faded = false;
                    }
                    guard.is_faded
                })
                .unwrap_or(false);

            if auto_fade == Some(false) {
                let alpha = (current_settings.mini_window_opacity.clamp(30, 100) as f64) / 100.0;
                let _ = opacity::apply_window_opacity_with_min(
                    window,
                    alpha,
                    opacity::MIN_MINI_OPACITY,
                );
                return;
            }
            if currently_faded && current_settings.mini_auto_fade {
                if let Some(idle) = idle_opacity {
                    let target = idle.clamp(0.15, 0.60);
                    let _ = opacity::apply_window_opacity_with_min(
                        window,
                        target,
                        opacity::MIN_MINI_IDLE_OPACITY,
                    );
                }
                return;
            }
            if let Some(pct) = opacity_pct {
                let alpha = (pct.clamp(30, 100) as f64) / 100.0;
                let _ = opacity::apply_window_opacity_with_min(
                    window,
                    alpha,
                    opacity::MIN_MINI_OPACITY,
                );
            }
        }

        /// 小窗激活期监听用户拖改窗口尺寸，400ms 防抖仅持久化 miniWindowWidth / miniWindowHeight
        pub fn on_window_resized(
            &self,
            window: WebviewWindow,
            db: Arc<DbManager>,
            physical: PhysicalSize<u32>,
        ) {
            if physical.width == 0 || physical.height == 0 {
                return;
            }
            if window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true) {
                return;
            }
            let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
            let width = ((physical.width as f64 / scale).round() as i64)
                .clamp(MINI_MIN_WIDTH, MINI_MAX_WIDTH);
            let height = ((physical.height as f64 / scale).round() as i64)
                .clamp(MINI_MIN_HEIGHT, MINI_MAX_HEIGHT);

            let seq = {
                let Ok(mut guard) = self.inner.lock() else {
                    return;
                };
                if guard.snapshot.is_none() {
                    return;
                }
                if guard
                    .ignore_resize_until
                    .map(|deadline| Instant::now() < deadline)
                    .unwrap_or(false)
                {
                    return;
                }
                if guard.pending_size == Some((width, height)) {
                    return;
                }
                guard.pending_size = Some((width, height));
                guard.resize_seq = guard.resize_seq.wrapping_add(1);
                guard.resize_seq
            };

            let inner = Arc::clone(&self.inner);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(RESIZE_SAVE_DEBOUNCE).await;
                let to_save = {
                    let Ok(mut guard) = inner.lock() else {
                        return;
                    };
                    if guard.snapshot.is_none() || guard.resize_seq != seq {
                        return;
                    }
                    guard.pending_size.take()
                };
                if let Some((w, h)) = to_save {
                    let db_clone = Arc::clone(&db);
                    let saved =
                        tokio::task::spawn_blocking(move || persist_mini_size(&db_clone, w, h))
                            .await;
                    if matches!(saved, Ok(Ok(()))) {
                        let _ = window.emit(
                            "app://mini-window-resized",
                            MiniWindowResizedEvent {
                                width: w,
                                height: h,
                            },
                        );
                    }
                }
            });
        }

        /// 退出保护：取消待落盘任务，绝不向普通窗口配置回写任何小窗尺寸或外观
        pub fn cancel_pending(&self) {
            if let Ok(mut guard) = self.inner.lock() {
                guard.resize_seq = guard.resize_seq.wrapping_add(1);
                guard.pending_size = None;
            }
        }

        fn extend_transition_guard(&self) {
            if let Ok(mut guard) = self.inner.lock() {
                guard.ignore_resize_until = Some(Instant::now() + TRANSITION_GUARD);
            }
        }
    }

    fn persist_mini_size(db: &DbManager, width: i64, height: i64) -> AppResult<()> {
        let _ = settings_repo::update_app_settings(
            db,
            &AppSettingsPatch {
                mini_window_width: Some(width.clamp(MINI_MIN_WIDTH, MINI_MAX_WIDTH)),
                mini_window_height: Some(height.clamp(MINI_MIN_HEIGHT, MINI_MAX_HEIGHT)),
                ..Default::default()
            },
        )?;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
pub use imp::MiniWindowManager;

/// 非 Windows 平台摸鱼小窗安全空操作实现
#[cfg(not(target_os = "windows"))]
#[derive(Clone, Default)]
pub struct MiniWindowManager;

#[cfg(not(target_os = "windows"))]
impl MiniWindowManager {
    pub fn new() -> Self {
        Self
    }

    pub fn is_active(&self) -> bool {
        false
    }

    pub fn set_mode(
        &self,
        _window: &tauri::WebviewWindow,
        _db: &crate::db::DbManager,
        _enabled: bool,
    ) -> crate::error::AppResult<bool> {
        Ok(false)
    }

    pub fn reassert_constraints_if_active(&self, _window: &tauri::WebviewWindow) {}

    pub fn set_fade_state(
        &self,
        _window: &tauri::WebviewWindow,
        db: &crate::db::DbManager,
        _faded: bool,
    ) -> crate::error::AppResult<f64> {
        let main_opacity = crate::db::settings_repo::get_app_settings(db)
            .map(|s| s.window_opacity)
            .unwrap_or(1.0);
        Ok(main_opacity)
    }

    pub fn apply_live_preferences_if_active(
        &self,
        _window: &tauri::WebviewWindow,
        _opacity_pct: Option<i64>,
        _always_on_top: Option<bool>,
        _auto_fade: Option<bool>,
        _idle_opacity: Option<f64>,
        _current_settings: &crate::models::AppSettings,
    ) {
    }

    pub fn cancel_pending(&self) {}
}
