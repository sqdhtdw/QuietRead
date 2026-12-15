use crate::error::{AppError, AppResult};
use crate::models::{now_millis, AppSettings};
use crate::provider::{
    BookDetailPreview, BookProvider, BoxFuture, CreatedRemoteJob, DownloadedArtifact,
    ProviderStatus, RemoteJobSnapshot, RemoteJobState, SearchBookItem,
};
use crate::system::startup_log;
use futures_util::StreamExt;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use reqwest::header::{COOKIE, SET_COOKIE};
use reqwest::{Client, Method, Response, StatusCode, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
#[cfg(target_os = "windows")]
use std::net::TcpListener;
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant, UNIX_EPOCH};
#[cfg(not(target_os = "windows"))]
use std::time::Duration;

const PROVIDER_ID: &str = "tomato";
const PROVIDER_NAME: &str = "番茄下载器";
const DEFAULT_SERVER_URL: &str = "http://127.0.0.1:18423";
#[cfg(target_os = "windows")]
const MANAGED_START_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;
const LIBRARY_CLOCK_TOLERANCE_MS: u64 = 2_000;

/// RFC 3986 unreserved 之外的字符全部编码，用于安全拼接单个 URL 路径段
const PATH_SEGMENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[cfg(target_os = "windows")]
pub(crate) struct KillOnCloseJob {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(target_os = "windows")]
unsafe impl Send for KillOnCloseJob {}

#[cfg(target_os = "windows")]
unsafe impl Sync for KillOnCloseJob {}

#[cfg(target_os = "windows")]
impl KillOnCloseJob {
    pub(crate) fn create() -> Result<Self, String> {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().to_string());
        }

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error().to_string();
            unsafe {
                CloseHandle(handle);
            }
            return Err(err);
        }

        Ok(Self { handle })
    }

    pub(crate) fn assign_child(&self, child: &Child) -> Result<(), String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;

        let ok = unsafe { AssignProcessToJobObject(self.handle, child.as_raw_handle()) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};

        if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

#[cfg(target_os = "windows")]
fn attach_kill_on_close_job(child: &Child) -> Option<KillOnCloseJob> {
    let job = match KillOnCloseJob::create() {
        Ok(job) => job,
        Err(err) => {
            eprintln!("[QuietRead] 警告：创建托管子进程 Job Object 失败，已回退常规托管模式：{err}");
            return None;
        }
    };
    if let Err(err) = job.assign_child(child) {
        eprintln!("[QuietRead] 警告：绑定托管子进程至 Job Object 失败，已回退常规托管模式：{err}");
        return None;
    }
    Some(job)
}

#[cfg(target_os = "windows")]
fn terminate_managed_process(mut proc_ref: ManagedProcess) {
    let _ = proc_ref.child.kill();
    let _ = proc_ref.child.wait();
    drop(proc_ref._job);
}

#[cfg(target_os = "windows")]
struct ManagedProcess {
    exe_path_key: String,
    base_url: String,
    save_dir: PathBuf,
    child: Child,
    _job: Option<KillOnCloseJob>,
}

struct CachedSession {
    base_url: String,
    password_hash: [u8; 32],
    cookie_header: String,
}

pub struct TomatoProvider {
    data_dir: PathBuf,
    local_client: Result<Client, String>,
    remote_client: Result<Client, String>,
    #[cfg(target_os = "windows")]
    managed: Mutex<Option<ManagedProcess>>,
    session: Mutex<Option<CachedSession>>,
}

#[derive(Debug, Deserialize)]
struct RemoteStatusResp {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    prewarm_in_progress: bool,
    #[serde(default)]
    prewarm_error: Option<String>,
    #[serde(default)]
    save_dir: Option<String>,
    #[serde(default)]
    locked: bool,
}

#[derive(Debug, Deserialize)]
struct RemoteConfigResp {
    #[serde(default)]
    novel_format: String,
    #[serde(default)]
    bulk_files: bool,
    #[serde(default)]
    ask_format_after_download: bool,
}

#[derive(Debug, Deserialize)]
struct RemoteCreateJobResp {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct RemoteJobsResp {
    #[serde(default)]
    items: Vec<RemoteJobItem>,
}

#[derive(Debug, Deserialize)]
struct RemoteJobOption {
    #[serde(default)]
    value: String,
}

#[derive(Debug, Deserialize)]
struct RemoteProgressSnapshot {
    #[serde(default)]
    group_done: usize,
    #[serde(default)]
    group_total: usize,
    #[serde(default)]
    saved_chapters: usize,
    #[serde(default)]
    chapter_total: usize,
}

#[derive(Debug, Deserialize)]
struct RemoteJobItem {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    state: String,
    #[serde(default)]
    progress: Option<RemoteProgressSnapshot>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    book_name_options: Option<Vec<RemoteJobOption>>,
    #[serde(default)]
    format_options: Option<Vec<RemoteJobOption>>,
    #[serde(default)]
    created_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RemoteLibraryRow {
    #[serde(default)]
    pub(crate) kind: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) rel_path: String,
    #[serde(default)]
    pub(crate) ext: String,
    #[serde(default)]
    pub(crate) size: u64,
    #[serde(default)]
    pub(crate) modified_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct RemoteLibraryResp {
    #[serde(default)]
    items: Vec<RemoteLibraryRow>,
    #[serde(default)]
    running: bool,
    #[serde(default)]
    started_ms: u64,
}

impl TomatoProvider {
    pub fn new(data_dir: PathBuf) -> Self {
        // 复用 tauri-plugin-updater 既有 ring 加密后端，避免引入 aws-lc-rs/cmake 重复 TLS 栈导致包体膨胀
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let local_client = Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| {
                let msg = format!("初始化本地桥接 HTTP 客户端失败：{err}");
                startup_log::log_error("provider.local_client", &msg);
                msg
            });
        let remote_client = match Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(30))
            .build()
        {
            Ok(client) => Ok(client),
            Err(err) => {
                startup_log::log_warn(
                    "provider.remote_client",
                    &format!("按系统代理初始化远端 HTTP 客户端失败，尝试直连回退：{err}"),
                );
                Client::builder()
                    .no_proxy()
                    .connect_timeout(Duration::from_secs(8))
                    .timeout(Duration::from_secs(30))
                    .build()
                    .map_err(|fallback_err| {
                        let msg = format!("初始化远端桥接 HTTP 客户端失败：{fallback_err}");
                        startup_log::log_error("provider.remote_client_fallback", &msg);
                        msg
                    })
            }
        };
        Self {
            data_dir,
            local_client,
            remote_client,
            #[cfg(target_os = "windows")]
            managed: Mutex::new(None),
            session: Mutex::new(None),
        }
    }

    #[cfg(target_os = "windows")]
    fn bridge_dir(&self) -> PathBuf {
        self.data_dir.join("tomato-bridge")
    }

    fn is_managed_mode(settings: &AppSettings) -> bool {
        settings.tomato_bridge_mode != "external"
    }

    fn external_base_url(settings: &AppSettings) -> AppResult<String> {
        let trimmed = settings.tomato_server_url.trim().trim_end_matches('/');
        let base = if trimmed.is_empty() {
            DEFAULT_SERVER_URL
        } else {
            trimmed
        };
        if !base.starts_with("http://") && !base.starts_with("https://") {
            return Err(AppError::InvalidArgument(
                "外部服务地址需以 http:// 或 https:// 开头".to_string(),
            ));
        }
        Url::parse(base).map_err(|_| AppError::InvalidArgument("外部服务地址格式无效".to_string()))?;
        Ok(base.to_string())
    }

    #[cfg(target_os = "windows")]
    fn local_client(&self) -> AppResult<&Client> {
        self.local_client
            .as_ref()
            .map_err(|msg| AppError::ProviderUnavailable(msg.clone()))
    }

    fn client_for(&self, base_url: &str) -> AppResult<&Client> {
        let target = if is_loopback_url(base_url) {
            &self.local_client
        } else {
            &self.remote_client
        };
        target
            .as_ref()
            .map_err(|msg| AppError::ProviderUnavailable(msg.clone()))
    }

    async fn resolve_base_url(&self, settings: &AppSettings) -> AppResult<String> {
        if Self::is_managed_mode(settings) {
            self.ensure_managed_running(&settings.tomato_exe_path).await
        } else {
            Self::external_base_url(settings)
        }
    }

    #[cfg(target_os = "windows")]
    async fn ensure_managed_running(&self, raw_exe: &str) -> AppResult<String> {
        let exe_str = raw_exe.trim();
        if exe_str.is_empty() {
            return Err(AppError::ProviderUnavailable(
                "尚未选择本地 Tomato-Novel-Downloader 可执行文件".to_string(),
            ));
        }
        let exe_path = Path::new(exe_str);
        if !exe_path.is_file() {
            return Err(AppError::ProviderUnavailable(
                "配置的本地下载器可执行文件不存在，请重新选择".to_string(),
            ));
        }
        let exe_key = normalize_exe_key(exe_path);

        let (existing_or_spawned, cleared_stale) = {
            let mut guard = self
                .managed
                .lock()
                .map_err(|_| AppError::Internal("托管进程锁状态异常".to_string()))?;
            let mut stale = false;

            if let Some(proc_ref) = guard.as_mut() {
                if proc_ref.exe_path_key == exe_key {
                    match proc_ref.child.try_wait() {
                        Ok(None) => return Ok(proc_ref.base_url.clone()),
                        Ok(Some(status)) => {
                            eprintln!(
                                "[QuietRead] 检测到托管下载器已意外退出（状态：{status}），正在清理并自动重启"
                            );
                            if let Some(old) = guard.take() {
                                terminate_managed_process(old);
                            }
                            stale = true;
                        }
                        Err(err) => {
                            eprintln!(
                                "[QuietRead] 检测到托管下载器存活状态异常（{err}），正在清理并自动重启"
                            );
                            if let Some(old) = guard.take() {
                                terminate_managed_process(old);
                            }
                            stale = true;
                        }
                    }
                } else if let Some(old) = guard.take() {
                    terminate_managed_process(old);
                    stale = true;
                }
            }

            let listener = TcpListener::bind("127.0.0.1:0")
                .map_err(|e| AppError::ProviderUnavailable(format!("无法分配本地端口：{e}")))?;
            let port = listener
                .local_addr()
                .map_err(|e| AppError::ProviderUnavailable(format!("读取本地端口失败：{e}")))?
                .port();
            drop(listener);

            let bridge_dir = self.bridge_dir();
            fs::create_dir_all(&bridge_dir)?;

            let mut cmd = Command::new(exe_path);
            cmd.arg("--server")
                .arg("--data-dir")
                .arg(&bridge_dir)
                .current_dir(&bridge_dir)
                .env("TOMATO_WEB_ADDR", format!("127.0.0.1:{port}"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());

            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }

            let child = cmd
                .spawn()
                .map_err(|e| AppError::ProviderUnavailable(format!("启动本地下载器失败：{e}")))?;
            let job = attach_kill_on_close_job(&child);
            let url = format!("http://127.0.0.1:{port}");
            *guard = Some(ManagedProcess {
                exe_path_key: exe_key,
                base_url: url.clone(),
                save_dir: bridge_dir,
                child,
                _job: job,
            });
            (url, stale)
        };
        if cleared_stale {
            self.clear_session();
        }
        let base_url = existing_or_spawned;

        let local_client = self.local_client()?;
        let deadline = Instant::now() + MANAGED_START_TIMEOUT;
        let status_url = format!("{base_url}/api/status");
        while Instant::now() < deadline {
            if let Ok(resp) = local_client
                .get(&status_url)
                .timeout(Duration::from_secs(2))
                .send()
                .await
            {
                if resp.status().is_success() || resp.status() == StatusCode::UNAUTHORIZED {
                    return Ok(base_url);
                }
            }

            let exited_code = self.managed.lock().ok().and_then(|mut guard| {
                let proc_ref = guard.as_mut()?;
                if proc_ref.base_url != base_url {
                    return None;
                }
                match proc_ref.child.try_wait() {
                    Ok(Some(status)) => {
                        let code = status.code();
                        if let Some(old) = guard.take() {
                            terminate_managed_process(old);
                        }
                        Some(code)
                    }
                    _ => None,
                }
            });
            if let Some(code) = exited_code {
                let code_text = code
                    .map(|c| format!("（退出码 {c}）"))
                    .unwrap_or_default();
                return Err(AppError::ProviderUnavailable(format!(
                    "本地下载器启动后立即退出{code_text}，请确认选择的是正确的 Tomato-Novel-Downloader 程序"
                )));
            }

            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        self.shutdown_managed();
        Err(AppError::ProviderUnavailable(
            "等待本地下载器服务就绪超时，请检查程序版本是否支持 --server 模式".to_string(),
        ))
    }

    #[cfg(not(target_os = "windows"))]
    async fn ensure_managed_running(&self, _raw_exe: &str) -> AppResult<String> {
        Err(AppError::ProviderUnavailable(
            "当前平台不支持托管本地下载器可执行文件，请切换为「连接已有服务」或使用 OPDS 书源"
                .to_string(),
        ))
    }

    fn shutdown_managed(&self) {
        #[cfg(target_os = "windows")]
        if let Ok(mut guard) = self.managed.lock() {
            if let Some(proc_ref) = guard.take() {
                terminate_managed_process(proc_ref);
            }
        }
    }

    /// 检查当前托管子进程是否已退出；若已退出则回收句柄、Job Object 与会话缓存并返回 true
    #[cfg(target_os = "windows")]
    fn reap_dead_managed(&self, expected_base_url: &str) -> bool {
        let reaped = self
            .managed
            .lock()
            .ok()
            .map(|mut guard| {
                let Some(proc_ref) = guard.as_mut() else {
                    return true;
                };
                if proc_ref.base_url != expected_base_url {
                    return false;
                }
                match proc_ref.child.try_wait() {
                    Ok(None) => false,
                    _ => {
                        if let Some(old) = guard.take() {
                            terminate_managed_process(old);
                        }
                        true
                    }
                }
            })
            .unwrap_or(false);
        if reaped {
            self.clear_session();
        }
        reaped
    }

    #[cfg(not(target_os = "windows"))]
    fn reap_dead_managed(&self, _expected_base_url: &str) -> bool {
        false
    }

    /// 封装请求发送：托管模式下若遇到连接异常且子进程恰好在复用瞬间退出，则自动拉起新实例并重试一次
    async fn request_path(
        &self,
        settings: &AppSettings,
        method: Method,
        relative_path: &str,
        json_body: Option<&Value>,
        timeout: Option<Duration>,
    ) -> AppResult<(String, Response)> {
        let is_managed = Self::is_managed_mode(settings);
        let password = if is_managed {
            ""
        } else {
            settings.tomato_password.as_str()
        };
        let mut base_url = self.resolve_base_url(settings).await?;

        for attempt in 0..2 {
            let full_url = format!("{base_url}{relative_path}");
            match self
                .send_authed(&base_url, password, method.clone(), &full_url, json_body, timeout)
                .await
            {
                Ok(resp) => return Ok((base_url, resp)),
                Err(AppError::ProviderUnavailable(_))
                    if is_managed && attempt == 0 && self.reap_dead_managed(&base_url) =>
                {
                    eprintln!("[QuietRead] 请求期间检测到托管下载器退出，正在自动重启并重试当前请求");
                    base_url = self.ensure_managed_running(&settings.tomato_exe_path).await?;
                }
                Err(err) => return Err(err),
            }
        }

        Err(AppError::ProviderUnavailable("无法连接本地下载器服务".to_string()))
    }

    fn clear_session(&self) {
        if let Ok(mut guard) = self.session.lock() {
            *guard = None;
        }
    }

    fn cached_cookie(&self, base_url: &str, password: &str) -> Option<String> {
        let hash = hash_password(password);
        let guard = self.session.lock().ok()?;
        let cached = guard.as_ref()?;
        if cached.base_url == base_url && cached.password_hash == hash {
            Some(cached.cookie_header.clone())
        } else {
            None
        }
    }

    async fn login(&self, base_url: &str, password: &str) -> AppResult<String> {
        let trimmed = password.trim();
        if trimmed.is_empty() {
            return Err(AppError::ProviderAuthFailed(
                "下载器已开启密码锁，请在设置中填写访问密码".to_string(),
            ));
        }

        let login_url = format!("{base_url}/api/login");
        let resp = self
            .client_for(base_url)?
            .post(&login_url)
            .json(&json!({ "password": trimmed }))
            .send()
            .await
            .map_err(|e| AppError::ProviderUnavailable(format!("连接下载器登录接口失败：{e}")))?;

        match resp.status() {
            StatusCode::OK => {
                if let Some(cookie) = extract_session_cookie(&resp) {
                    if let Ok(mut guard) = self.session.lock() {
                        *guard = Some(CachedSession {
                            base_url: base_url.to_string(),
                            password_hash: hash_password(password),
                            cookie_header: cookie.clone(),
                        });
                    }
                    Ok(cookie)
                } else {
                    Ok(String::new())
                }
            }
            StatusCode::UNAUTHORIZED => Err(AppError::ProviderAuthFailed(
                "下载器访问密码错误，请在设置中核对".to_string(),
            )),
            StatusCode::TOO_MANY_REQUESTS => Err(AppError::ProviderRateLimited(
                "登录尝试过于频繁，请稍后再试".to_string(),
            )),
            status => Err(AppError::ProviderError(format!(
                "下载器登录失败（HTTP {}）",
                status.as_u16()
            ))),
        }
    }

    async fn send_authed(
        &self,
        base_url: &str,
        password: &str,
        method: Method,
        url: &str,
        json_body: Option<&Value>,
        timeout: Option<Duration>,
    ) -> AppResult<Response> {
        let client = self.client_for(base_url)?;
        let mut cookie = self.cached_cookie(base_url, password);

        for attempt in 0..2 {
            let mut req = client.request(method.clone(), url);
            if let Some(t) = timeout {
                req = req.timeout(t);
            }
            if let Some(c) = cookie.as_deref().filter(|s| !s.is_empty()) {
                req = req.header(COOKIE, c);
            }
            if let Some(body) = json_body {
                req = req.json(body);
            }
            let resp = req.send().await.map_err(|e| {
                if e.is_timeout() {
                    AppError::ProviderUnavailable("请求下载器服务超时，请稍后重试".to_string())
                } else {
                    AppError::ProviderUnavailable(format!("无法连接下载器服务：{e}"))
                }
            })?;

            if resp.status() == StatusCode::UNAUTHORIZED && attempt == 0 {
                self.clear_session();
                cookie = Some(self.login(base_url, password).await?);
                continue;
            }
            if resp.status() == StatusCode::UNAUTHORIZED {
                return Err(AppError::ProviderAuthFailed(
                    "下载器鉴权失败，请检查访问密码".to_string(),
                ));
            }
            if resp.status() == StatusCode::FORBIDDEN {
                return Err(AppError::ProviderAuthFailed(
                    "下载器拒绝了当前请求（Host 或访问策略受限）".to_string(),
                ));
            }
            return Ok(resp);
        }

        Err(AppError::ProviderAuthFailed("下载器鉴权失败".to_string()))
    }

    async fn ensure_output_format(
        &self,
        settings: &AppSettings,
        base_url: &str,
    ) -> AppResult<Option<String>> {
        let desired = if settings.tomato_output_format.eq_ignore_ascii_case("txt") {
            "txt"
        } else {
            "epub"
        };
        let is_managed = Self::is_managed_mode(settings);
        let password = if is_managed {
            ""
        } else {
            settings.tomato_password.as_str()
        };
        let config_url = format!("{base_url}/api/config");

        let current_resp = self
            .send_authed(base_url, password, Method::GET, &config_url, None, None)
            .await;
        let current = match current_resp {
            Ok(resp) if resp.status().is_success() => resp.json::<RemoteConfigResp>().await.ok(),
            _ => None,
        };

        if let Some(cfg) = current.as_ref() {
            if cfg.novel_format.eq_ignore_ascii_case(desired)
                && !cfg.bulk_files
                && !cfg.ask_format_after_download
            {
                return Ok(None);
            }
        }

        let patch = json!({
            "novel_format": desired,
            "bulk_files": false,
            "ask_format_after_download": false,
        });
        let patch_resp = self
            .send_authed(base_url, password, Method::POST, &config_url, Some(&patch), None)
            .await;

        match patch_resp {
            Ok(resp) if resp.status().is_success() => Ok(None),
            Ok(resp) => {
                if is_managed {
                    Err(AppError::ProviderError(format!(
                        "同步本地下载器输出格式失败（HTTP {}）",
                        resp.status().as_u16()
                    )))
                } else {
                    handle_unwritable_external_config(current.as_ref())
                }
            }
            Err(err) => {
                if is_managed {
                    Err(err)
                } else {
                    handle_unwritable_external_config(current.as_ref())
                }
            }
        }
    }

    async fn fetch_cover_data_url(
        &self,
        base_url: &str,
        password: &str,
        cover_path: &str,
    ) -> Option<String> {
        let trimmed = cover_path.trim();
        if !trimmed.starts_with('/') || trimmed.starts_with("//") || trimmed.contains("..") {
            return None;
        }
        let origin = Url::parse(base_url).ok()?.origin().ascii_serialization();
        let full_url = format!("{origin}{trimmed}");
        let resp = self
            .send_authed(
                base_url,
                password,
                Method::GET,
                &full_url,
                None,
                Some(Duration::from_secs(8)),
            )
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
            return None;
        }
        Some(format!("data:image/jpeg;base64,{}", encode_base64(&bytes)))
    }

    async fn poll_library_items(
        &self,
        base_url: &str,
        password: &str,
        remote_created_ms: u64,
    ) -> AppResult<Vec<RemoteLibraryRow>> {
        let start_url = format!("{base_url}/api/library?start=true");
        let poll_url = format!("{base_url}/api/library?start=false");

        let mut latest_items = Vec::new();
        for round in 0..2 {
            let resp = self
                .send_authed(base_url, password, Method::GET, &start_url, None, None)
                .await?;
            let mut snap = if resp.status().is_success() {
                resp.json::<RemoteLibraryResp>()
                    .await
                    .map_err(|e| AppError::ProviderError(format!("解析下载目录列表失败：{e}")))?
            } else if resp.status() == StatusCode::TOO_MANY_REQUESTS {
                RemoteLibraryResp {
                    items: Vec::new(),
                    running: true,
                    started_ms: remote_created_ms,
                }
            } else {
                return Err(AppError::ProviderError(format!(
                    "读取下载器成品目录失败（HTTP {}）",
                    resp.status().as_u16()
                )));
            };

            for _ in 0..12 {
                if !snap.running {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(450)).await;
                let poll_resp = self
                    .send_authed(base_url, password, Method::GET, &poll_url, None, None)
                    .await?;
                if poll_resp.status().is_success() {
                    if let Ok(parsed) = poll_resp.json::<RemoteLibraryResp>().await {
                        snap = parsed;
                    }
                }
            }

            latest_items = snap.items;
            // 若命中了下载器 1000ms 扫描节流的旧快照，稍候再强制触发一轮扫描
            if round == 0 && remote_created_ms > 0 && snap.started_ms < remote_created_ms {
                tokio::time::sleep(Duration::from_millis(1100)).await;
                continue;
            }
            break;
        }

        Ok(latest_items)
    }
}

impl BookProvider for TomatoProvider {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn display_name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn validate_configured(&self, settings: &AppSettings) -> AppResult<()> {
        if Self::is_managed_mode(settings) {
            #[cfg(not(target_os = "windows"))]
            {
                return Err(AppError::ProviderUnavailable(
                    "当前平台不支持托管本地下载器可执行文件，请切换为「连接已有服务」或使用 OPDS 书源"
                        .to_string(),
                ));
            }
            #[cfg(target_os = "windows")]
            {
                let path = settings.tomato_exe_path.trim();
                if path.is_empty() {
                    return Err(AppError::ProviderUnavailable(
                        "尚未选择本地下载器可执行文件".to_string(),
                    ));
                }
                if !Path::new(path).is_file() {
                    return Err(AppError::ProviderUnavailable(
                        "配置的本地下载器文件不存在，请重新选择".to_string(),
                    ));
                }
                Ok(())
            }
        } else {
            Self::external_base_url(settings).map(|_| ())
        }
    }

    fn check_status<'a>(
        &'a self,
        settings: &'a AppSettings,
    ) -> BoxFuture<'a, AppResult<ProviderStatus>> {
        Box::pin(async move {
            let is_managed = Self::is_managed_mode(settings);
            let mode = if is_managed { "managed" } else { "external" }.to_string();

            if let Err(err) = self.validate_configured(settings) {
                return Ok(ProviderStatus {
                    provider_id: PROVIDER_ID.to_string(),
                    mode,
                    configured: false,
                    connected: false,
                    version: None,
                    locked: false,
                    prewarm_in_progress: false,
                    prewarm_error: None,
                    message: err.to_string(),
                    endpoint: None,
                });
            }

            let (base_url, resp) = match self
                .request_path(settings, Method::GET, "/api/status", None, None)
                .await
            {
                Ok(pair) => pair,
                Err(err) => {
                    return Ok(ProviderStatus {
                        provider_id: PROVIDER_ID.to_string(),
                        mode,
                        configured: true,
                        connected: false,
                        version: None,
                        locked: matches!(err, AppError::ProviderAuthFailed(_)),
                        prewarm_in_progress: false,
                        prewarm_error: None,
                        message: err.to_string(),
                        endpoint: None,
                    });
                }
            };

            if !resp.status().is_success() {
                return Ok(ProviderStatus {
                    provider_id: PROVIDER_ID.to_string(),
                    mode,
                    configured: true,
                    connected: false,
                    version: None,
                    locked: false,
                    prewarm_in_progress: false,
                    prewarm_error: None,
                    message: format!("下载器状态接口异常（HTTP {}）", resp.status().as_u16()),
                    endpoint: Some(base_url),
                });
            }

            let status = resp
                .json::<RemoteStatusResp>()
                .await
                .map_err(|e| AppError::ProviderError(format!("解析下载器状态失败：{e}")))?;

            #[cfg(target_os = "windows")]
            if is_managed {
                if let Some(save_dir) = status.save_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    if let Ok(mut guard) = self.managed.lock() {
                        if let Some(proc_ref) = guard.as_mut() {
                            if proc_ref.base_url == base_url {
                                proc_ref.save_dir = PathBuf::from(save_dir);
                            }
                        }
                    }
                }
            }
            #[cfg(not(target_os = "windows"))]
            let _ = (&is_managed, &status.save_dir);

            let ver_label = status
                .version
                .as_deref()
                .map(|v| format!(" v{v}"))
                .unwrap_or_default();
            let message = if let Some(err_text) = status.prewarm_error.as_deref().filter(|s| !s.trim().is_empty()) {
                format!("已连接下载器{ver_label}，接口预热告警：{err_text}")
            } else if status.prewarm_in_progress {
                format!("已连接下载器{ver_label}，正在初始化接口…")
            } else {
                format!("已连接下载器{ver_label}")
            };

            Ok(ProviderStatus {
                provider_id: PROVIDER_ID.to_string(),
                mode,
                configured: true,
                connected: true,
                version: status.version,
                locked: status.locked,
                prewarm_in_progress: status.prewarm_in_progress,
                prewarm_error: status.prewarm_error,
                message,
                endpoint: Some(base_url),
            })
        })
    }

    fn search_books<'a>(
        &'a self,
        settings: &'a AppSettings,
        keyword: &'a str,
    ) -> BoxFuture<'a, AppResult<Vec<SearchBookItem>>> {
        let keyword = keyword.trim().to_string();
        Box::pin(async move {
            if keyword.is_empty() {
                return Ok(Vec::new());
            }
            let mut query_buf = Url::parse("http://localhost/api/search")
                .map_err(|_| AppError::InvalidArgument("搜索地址构造失败".to_string()))?;
            query_buf.query_pairs_mut().append_pair("q", &keyword);
            let rel_path = match query_buf.query() {
                Some(q) => format!("/api/search?{q}"),
                None => "/api/search".to_string(),
            };

            let (_, resp) = self
                .request_path(settings, Method::GET, &rel_path, None, None)
                .await?;
            let status = resp.status();
            let val = resp
                .json::<Value>()
                .await
                .map_err(|e| AppError::ProviderError(format!("解析搜索响应失败：{e}")))?;

            if !status.is_success() {
                let msg = val
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("搜索失败（HTTP {}）", status.as_u16()));
                return Err(AppError::ProviderError(msg));
            }

            parse_search_response(&val)
        })
    }

    fn get_book_preview<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
    ) -> BoxFuture<'a, AppResult<BookDetailPreview>> {
        let book_id = book_id.trim().to_string();
        Box::pin(async move {
            if book_id.is_empty() {
                return Err(AppError::InvalidArgument("书籍 ID 不能为空".to_string()));
            }
            let password = if Self::is_managed_mode(settings) {
                ""
            } else {
                settings.tomato_password.as_str()
            };
            let encoded_id = utf8_percent_encode(&book_id, PATH_SEGMENT_ENCODE_SET).to_string();
            let rel_path = format!("/api/preview/{encoded_id}");

            let (base_url, resp) = self
                .request_path(
                    settings,
                    Method::GET,
                    &rel_path,
                    None,
                    Some(Duration::from_secs(20)),
                )
                .await?;
            let status = resp.status();
            let val = resp
                .json::<Value>()
                .await
                .map_err(|e| AppError::ProviderError(format!("解析书籍详情失败：{e}")))?;

            if !status.is_success() {
                let msg = val
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("获取书籍详情失败（HTTP {}）", status.as_u16()));
                return Err(AppError::ProviderError(msg));
            }

            let (mut preview, raw_cover_url) = parse_preview_response(&val, &book_id);
            if let Some(cover_path) = raw_cover_url.as_deref() {
                preview.cover_data_url = self
                    .fetch_cover_data_url(&base_url, password, cover_path)
                    .await;
            }

            // 通知下载器清理因预览产生的临时封面目录
            let cleanup_url = format!("{base_url}/api/preview/{encoded_id}/cleanup");
            let _ = self
                .send_authed(
                    &base_url,
                    password,
                    Method::POST,
                    &cleanup_url,
                    None,
                    Some(Duration::from_secs(5)),
                )
                .await;

            Ok(preview)
        })
    }

    fn create_remote_job<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
    ) -> BoxFuture<'a, AppResult<CreatedRemoteJob>> {
        let book_id = book_id.trim().to_string();
        Box::pin(async move {
            let mut base_url = self.resolve_base_url(settings).await?;
            let is_managed = Self::is_managed_mode(settings);
            let password = if is_managed {
                ""
            } else {
                settings.tomato_password.as_str()
            };
            let format_warning = match self.ensure_output_format(settings, &base_url).await {
                Ok(w) => w,
                Err(AppError::ProviderUnavailable(_))
                    if is_managed && self.reap_dead_managed(&base_url) =>
                {
                    base_url = self.ensure_managed_running(&settings.tomato_exe_path).await?;
                    self.ensure_output_format(settings, &base_url).await?
                }
                Err(err) => return Err(err),
            };

            let body = json!({ "book_id": book_id });
            let url = format!("{base_url}/api/jobs");
            let resp = match self
                .send_authed(&base_url, password, Method::POST, &url, Some(&body), None)
                .await
            {
                Ok(r) => r,
                Err(AppError::ProviderUnavailable(_))
                    if is_managed && self.reap_dead_managed(&base_url) =>
                {
                    base_url = self.ensure_managed_running(&settings.tomato_exe_path).await?;
                    let _ = self.ensure_output_format(settings, &base_url).await?;
                    let retry_url = format!("{base_url}/api/jobs");
                    self.send_authed(&base_url, password, Method::POST, &retry_url, Some(&body), None)
                        .await?
                }
                Err(err) => return Err(err),
            };

            match resp.status() {
                StatusCode::OK => {
                    let parsed = resp
                        .json::<RemoteCreateJobResp>()
                        .await
                        .map_err(|e| AppError::ProviderError(format!("解析创建任务响应失败：{e}")))?;
                    Ok(CreatedRemoteJob {
                        remote_job_id: parsed.id.to_string(),
                        format_warning,
                    })
                }
                StatusCode::TOO_MANY_REQUESTS => Err(AppError::ProviderRateLimited(
                    "下载器当前已有进行中的任务".to_string(),
                )),
                StatusCode::BAD_REQUEST => Err(AppError::InvalidArgument(
                    "下载器无法识别该书籍 ID".to_string(),
                )),
                status => Err(AppError::ProviderError(format!(
                    "创建下载任务失败（HTTP {}）",
                    status.as_u16()
                ))),
            }
        })
    }

    fn poll_remote_job<'a>(
        &'a self,
        settings: &'a AppSettings,
        remote_job_id: &'a str,
    ) -> BoxFuture<'a, AppResult<RemoteJobSnapshot>> {
        let remote_id_str = remote_job_id.trim().to_string();
        Box::pin(async move {
            let target_id = remote_id_str
                .parse::<u64>()
                .map_err(|_| AppError::InvalidArgument("无效的远端任务 ID".to_string()))?;
            let base_url = self.resolve_base_url(settings).await?;
            let password = if Self::is_managed_mode(settings) {
                ""
            } else {
                settings.tomato_password.as_str()
            };
            let url = format!("{base_url}/api/jobs?id={target_id}&all=true");
            let resp = self
                .send_authed(&base_url, password, Method::GET, &url, None, None)
                .await?;
            if !resp.status().is_success() {
                return Err(AppError::ProviderError(format!(
                    "查询任务状态失败（HTTP {}）",
                    resp.status().as_u16()
                )));
            }
            let val = resp
                .json::<Value>()
                .await
                .map_err(|e| AppError::ProviderError(format!("解析任务列表失败：{e}")))?;
            Ok(parse_job_snapshot(&val, target_id))
        })
    }

    fn resolve_pending_prompts<'a>(
        &'a self,
        settings: &'a AppSettings,
        remote_job_id: &'a str,
        book_name: Option<&'a str>,
        format: Option<&'a str>,
    ) -> BoxFuture<'a, AppResult<()>> {
        let remote_id = remote_job_id.trim().to_string();
        let name_val = book_name.map(str::to_string);
        let fmt_val = format.map(str::to_string);
        Box::pin(async move {
            let base_url = self.resolve_base_url(settings).await?;
            let password = if Self::is_managed_mode(settings) {
                ""
            } else {
                settings.tomato_password.as_str()
            };
            if let Some(value) = name_val {
                let url = format!("{base_url}/api/jobs/{remote_id}/book_name");
                let body = json!({ "value": value });
                let _ = self
                    .send_authed(&base_url, password, Method::POST, &url, Some(&body), None)
                    .await;
            }
            if let Some(value) = fmt_val {
                let url = format!("{base_url}/api/jobs/{remote_id}/format");
                let body = json!({ "value": value });
                let _ = self
                    .send_authed(&base_url, password, Method::POST, &url, Some(&body), None)
                    .await;
            }
            Ok(())
        })
    }

    fn cancel_remote_job<'a>(
        &'a self,
        settings: &'a AppSettings,
        remote_job_id: &'a str,
    ) -> BoxFuture<'a, AppResult<()>> {
        let remote_id = remote_job_id.trim().to_string();
        Box::pin(async move {
            let base_url = self.resolve_base_url(settings).await?;
            let password = if Self::is_managed_mode(settings) {
                ""
            } else {
                settings.tomato_password.as_str()
            };
            let url = format!("{base_url}/api/jobs/{remote_id}/cancel");
            let _ = self
                .send_authed(&base_url, password, Method::POST, &url, None, None)
                .await;
            Ok(())
        })
    }

    fn fetch_job_artifact<'a>(
        &'a self,
        settings: &'a AppSettings,
        book_id: &'a str,
        title_hints: &'a [String],
        remote_created_ms: u64,
    ) -> BoxFuture<'a, AppResult<DownloadedArtifact>> {
        let book_id = book_id.trim().to_string();
        let hints = title_hints.to_vec();
        let preferred_ext = if settings.tomato_output_format.eq_ignore_ascii_case("txt") {
            "txt".to_string()
        } else {
            "epub".to_string()
        };
        Box::pin(async move {
            let is_managed = Self::is_managed_mode(settings);
            let base_url = self.resolve_base_url(settings).await?;
            let password = if is_managed {
                ""
            } else {
                settings.tomato_password.as_str()
            };

            let items = self
                .poll_library_items(&base_url, password, remote_created_ms)
                .await?;
            let matched = select_best_library_file(
                &items,
                &book_id,
                &hints,
                &preferred_ext,
                remote_created_ms,
            );

            let run_tmp_dir = self.data_dir.join("tmp-imports").join(now_millis().to_string());
            fs::create_dir_all(&run_tmp_dir)?;

            if let Some(row) = matched {
                let encoded_path = encode_rel_path(&row.rel_path);
                let download_url = format!("{base_url}/download/{encoded_path}");
                let resp = self
                    .send_authed(
                        &base_url,
                        password,
                        Method::GET,
                        &download_url,
                        None,
                        Some(Duration::from_secs(300)),
                    )
                    .await?;
                if !resp.status().is_success() {
                    return Err(AppError::ProviderError(format!(
                        "拉取成品文件失败（HTTP {}）",
                        resp.status().as_u16()
                    )));
                }

                let ext = if row.ext.eq_ignore_ascii_case("txt") {
                    "txt"
                } else {
                    "epub"
                };
                let temp_path = run_tmp_dir.join(build_temp_filename(&row.name, &book_id, ext));
                if let Err(err) = stream_response_to_file(resp, &temp_path).await {
                    let _ = fs::remove_file(&temp_path);
                    return Err(err);
                }
                return Ok(DownloadedArtifact {
                    temp_path,
                    persisted_source_path: None,
                });
            }

            // 托管模式本地目录兜底
            #[cfg(target_os = "windows")]
            if is_managed {
                let save_dir = self
                    .managed
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|p| p.save_dir.clone()))
                    .unwrap_or_else(|| self.bridge_dir());
                let local_rows = list_local_library_rows(&save_dir);
                if let Some(row) = select_best_library_file(
                    &local_rows,
                    &book_id,
                    &hints,
                    &preferred_ext,
                    remote_created_ms,
                ) {
                    let src = save_dir.join(&row.rel_path);
                    let ext = if row.ext.eq_ignore_ascii_case("txt") {
                        "txt"
                    } else {
                        "epub"
                    };
                    let temp_path = run_tmp_dir.join(build_temp_filename(&row.name, &book_id, ext));
                    fs::copy(&src, &temp_path)?;
                    return Ok(DownloadedArtifact {
                        temp_path,
                        persisted_source_path: None,
                    });
                }
            }

            let _ = fs::remove_dir(&run_tmp_dir);
            Err(AppError::NotFound(
                "下载已完成，但未在下载器输出目录找到对应的 .epub 或 .txt 成品文件（请确认未开启分章散文件模式）".to_string(),
            ))
        })
    }

    fn on_settings_changed(&self, settings: &AppSettings) {
        self.clear_session();
        #[cfg(target_os = "windows")]
        {
            if !Self::is_managed_mode(settings) {
                self.shutdown_managed();
                return;
            }
            let exe_trimmed = settings.tomato_exe_path.trim();
            if exe_trimmed.is_empty() {
                self.shutdown_managed();
                return;
            }
            let next_key = normalize_exe_key(Path::new(exe_trimmed));
            let should_stop = self
                .managed
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|p| p.exe_path_key != next_key))
                .unwrap_or(false);
            if should_stop {
                self.shutdown_managed();
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = settings;
        }
    }

    fn shutdown(&self) {
        self.clear_session();
        self.shutdown_managed();
    }
}

impl Drop for TomatoProvider {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn handle_unwritable_external_config(current: Option<&RemoteConfigResp>) -> AppResult<Option<String>> {
    if let Some(cfg) = current {
        let fmt = cfg.novel_format.trim().to_ascii_lowercase();
        if !cfg.bulk_files && (fmt == "epub" || fmt == "txt") {
            return Ok(Some(format!(
                "外部下载器配置不可写，将沿用其当前 {} 格式下载",
                fmt.to_uppercase()
            )));
        }
        return Err(AppError::ProviderError(
            "外部下载器配置不可写，且当前输出并非单文件 EPUB/TXT，请先在下载器 Web 页面调整".to_string(),
        ));
    }
    Ok(Some("外部下载器配置不可写，将沿用其默认格式下载".to_string()))
}

async fn stream_response_to_file(resp: Response, dest: &Path) -> AppResult<()> {
    let mut file = File::create(dest)?;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| AppError::ProviderError(format!("读取成品文件流失败：{e}")))?;
        file.write_all(&bytes)?;
    }
    file.flush()?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn list_local_library_rows(root: &Path) -> Vec<RemoteLibraryRow> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "epub" && ext != "txt" {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64);
        rows.push(RemoteLibraryRow {
            kind: "file".to_string(),
            name: name.to_string(),
            rel_path: name.to_string(),
            ext,
            size: meta.len(),
            modified_ms,
        });
    }
    rows
}

fn build_temp_filename(remote_name: &str, book_id: &str, ext: &str) -> String {
    let stem = Path::new(remote_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_filename_stem)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("tomato-{book_id}"));
    // 保留原始书名作主干（位于独立时间戳子目录内），便于 TXT 导入时直接推断出可读书名
    let short_dir_safe: String = stem.chars().take(64).collect();
    format!("{short_dir_safe}.{ext}")
}

fn encode_rel_path(rel_path: &str) -> String {
    rel_path
        .replace('\\', "/")
        .trim_start_matches('/')
        .split('/')
        .filter(|seg| !seg.is_empty())
        .map(|seg| utf8_percent_encode(seg, PATH_SEGMENT_ENCODE_SET).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn extract_session_cookie(resp: &Response) -> Option<String> {
    let mut fallback = None;
    for header_val in resp.headers().get_all(SET_COOKIE) {
        let Ok(raw) = header_val.to_str() else {
            continue;
        };
        let pair = raw.split(';').next()?.trim();
        if let Some(value) = pair.strip_prefix("tomato_session=") {
            if !value.is_empty() {
                return Some(pair.to_string());
            }
        } else if let Some(value) = pair.strip_prefix("auth_token=") {
            if !value.is_empty() && fallback.is_none() {
                fallback = Some(pair.to_string());
            }
        }
    }
    fallback
}

fn hash_password(password: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(password.trim().as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

fn is_loopback_url(base_url: &str) -> bool {
    let Ok(url) = Url::parse(base_url) else {
        return false;
    };
    match url.host_str() {
        Some("localhost") | Some("127.0.0.1") | Some("::1") | Some("[::1]") => true,
        Some(host) => host.starts_with("127."),
        None => false,
    }
}

#[cfg(target_os = "windows")]
fn normalize_exe_key(path: &Path) -> String {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canon.to_string_lossy().replace('/', "\\").to_ascii_lowercase()
}

fn sanitize_filename_stem(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_string()
}

fn normalize_match_key(raw: &str) -> String {
    sanitize_filename_stem(raw).to_ascii_lowercase()
}

fn value_as_nonempty_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn first_raw_str(raw: &Value, keys: &[&str]) -> Option<String> {
    let obj = raw.as_object()?;
    for key in keys {
        if let Some(val) = obj.get(*key).and_then(value_as_nonempty_string) {
            return Some(val);
        }
    }
    None
}

fn format_word_count_value(val: &Value) -> Option<String> {
    let count = match val {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            if trimmed.contains('字') || trimmed.contains('万') {
                return Some(trimmed.to_string());
            }
            trimmed.parse::<u64>().ok()
        }
        _ => None,
    }?;
    if count == 0 {
        return None;
    }
    if count >= 10_000 {
        Some(format!("{:.1} 万字", count as f64 / 10_000.0))
    } else {
        Some(format!("{count} 字"))
    }
}

fn extract_status_text(raw: &Value) -> Option<String> {
    let obj = raw.as_object()?;
    if let Some(finished) = obj.get("finished").and_then(Value::as_bool) {
        return Some(if finished { "已完结" } else { "连载中" }.to_string());
    }
    if let Some(cs) = obj.get("creation_status").and_then(value_as_nonempty_string) {
        return match cs.as_str() {
            "0" => Some("已完结".to_string()),
            "1" => Some("连载中".to_string()),
            other if other.contains("完") || other.contains("连载") => Some(other.to_string()),
            _ => None,
        };
    }
    first_raw_str(raw, &["status_text", "status"])
}

fn extract_category(raw: &Value) -> Option<String> {
    if let Some(cat) = first_raw_str(raw, &["category", "category_name", "sub_info"]) {
        return Some(cat);
    }
    if let Some(tags_val) = raw.get("tags") {
        if let Some(arr) = tags_val.as_array() {
            for item in arr {
                if let Some(s) = value_as_nonempty_string(item) {
                    return Some(s);
                }
            }
        } else if let Some(s) = tags_val.as_str() {
            if let Some(first) = s.split([',', '，', ' ']).map(str::trim).find(|p| !p.is_empty()) {
                return Some(first.to_string());
            }
        }
    }
    None
}

/// 容错解析 Tomato `/api/search` 响应（顶层仅保证 book_id/title/author/raw）
pub(crate) fn parse_search_response(val: &Value) -> AppResult<Vec<SearchBookItem>> {
    let items_arr = val.get("items").and_then(Value::as_array);
    if let Some(err_msg) = val
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if items_arr.map(|a| a.is_empty()).unwrap_or(true) {
            if err_msg.contains("official-api") {
                return Err(AppError::ProviderError(
                    "当前下载器构建未启用搜索功能（缺少 official-api），请使用官方完整版可执行文件".to_string(),
                ));
            }
            return Err(AppError::ProviderError(err_msg.to_string()));
        }
    }

    let Some(arr) = items_arr else {
        return Ok(Vec::new());
    };

    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let Some(book_id) = entry.get("book_id").and_then(value_as_nonempty_string) else {
            continue;
        };
        let raw = entry.get("raw").unwrap_or(&Value::Null);
        let title = entry
            .get("title")
            .and_then(value_as_nonempty_string)
            .or_else(|| first_raw_str(raw, &["book_name", "title", "original_book_name"]))
            .unwrap_or_else(|| book_id.clone());
        let author = entry
            .get("author")
            .and_then(value_as_nonempty_string)
            .or_else(|| first_raw_str(raw, &["author", "author_name"]))
            .unwrap_or_default();
        let word_count_text = raw
            .get("word_number")
            .or_else(|| raw.get("word_count"))
            .and_then(format_word_count_value);
        let summary = first_raw_str(
            raw,
            &["abstract", "book_abstract_v2", "description", "desc", "intro"],
        );

        out.push(SearchBookItem {
            provider_id: PROVIDER_ID.to_string(),
            external_source_key: format!("{PROVIDER_ID}:{book_id}"),
            book_id,
            title,
            author,
            status_text: extract_status_text(raw),
            word_count_text,
            category: extract_category(raw),
            summary,
        });
    }
    Ok(out)
}

/// 容错解析 Tomato `/api/preview/:book_id` 响应，返回预览 DTO 与原始相对封面路径
pub(crate) fn parse_preview_response(val: &Value, fallback_book_id: &str) -> (BookDetailPreview, Option<String>) {
    let book_id = val
        .get("book_id")
        .and_then(value_as_nonempty_string)
        .unwrap_or_else(|| fallback_book_id.to_string());
    let title = val
        .get("book_name")
        .and_then(value_as_nonempty_string)
        .or_else(|| val.get("original_book_name").and_then(value_as_nonempty_string))
        .unwrap_or_else(|| book_id.clone());
    let original_title = val
        .get("original_book_name")
        .and_then(value_as_nonempty_string)
        .filter(|orig| orig != &title);
    let author = val
        .get("author")
        .and_then(value_as_nonempty_string)
        .unwrap_or_default();
    let description = val
        .get("description")
        .and_then(value_as_nonempty_string)
        .unwrap_or_default();
    let tags = val
        .get("tags")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(value_as_nonempty_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let cover_path = val
        .get("cover_url")
        .or_else(|| val.get("detail_cover_url"))
        .and_then(value_as_nonempty_string);

    let preview = BookDetailPreview {
        provider_id: PROVIDER_ID.to_string(),
        external_source_key: format!("{PROVIDER_ID}:{book_id}"),
        book_id,
        title,
        original_title,
        author,
        description,
        tags,
        cover_data_url: None,
        finished: val.get("finished").and_then(Value::as_bool),
        chapter_count: val
            .get("chapter_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        word_count: val
            .get("word_count")
            .and_then(Value::as_u64)
            .map(|n| n as usize),
        score: val
            .get("score")
            .and_then(Value::as_f64)
            .map(|s| s as f32),
        read_count_text: val
            .get("read_count_text")
            .or_else(|| val.get("read_count"))
            .and_then(value_as_nonempty_string),
        category: val.get("category").and_then(value_as_nonempty_string),
        first_chapter_title: val
            .get("first_chapter_title")
            .and_then(value_as_nonempty_string),
        last_chapter_title: val
            .get("last_chapter_title")
            .and_then(value_as_nonempty_string),
    };
    (preview, cover_path)
}

/// 容错解析 Tomato `/api/jobs` 响应中的目标任务快照
pub(crate) fn parse_job_snapshot(val: &Value, target_id: u64) -> RemoteJobSnapshot {
    let parsed = serde_json::from_value::<RemoteJobsResp>(val.clone()).ok();
    let Some(item) = parsed.and_then(|r| r.items.into_iter().find(|j| j.id == target_id)) else {
        return RemoteJobSnapshot {
            state: RemoteJobState::Missing,
            title: None,
            author: None,
            saved_chapters: 0,
            chapter_total: 0,
            percent: 0,
            message: None,
            created_ms: 0,
            book_name_options: Vec::new(),
            format_options: Vec::new(),
        };
    };

    let state = match item.state.trim().to_ascii_lowercase().as_str() {
        "queued" => RemoteJobState::Queued,
        "running" => RemoteJobState::Running,
        "done" => RemoteJobState::Done,
        "failed" => RemoteJobState::Failed,
        "canceled" | "cancelled" => RemoteJobState::Canceled,
        _ => RemoteJobState::Running,
    };

    let (saved_chapters, chapter_total, percent) = match item.progress {
        Some(p) if p.chapter_total > 0 => {
            let pct = ((p.saved_chapters as f64 / p.chapter_total as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            (p.saved_chapters, p.chapter_total, pct)
        }
        Some(p) if p.group_total > 0 => {
            let pct = ((p.group_done as f64 / p.group_total as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            (p.group_done, p.group_total, pct)
        }
        _ => (0, 0, if state == RemoteJobState::Done { 100 } else { 0 }),
    };

    let book_name_options = item
        .book_name_options
        .unwrap_or_default()
        .into_iter()
        .map(|o| o.value)
        .filter(|v| !v.trim().is_empty())
        .collect();
    let format_options = item
        .format_options
        .unwrap_or_default()
        .into_iter()
        .map(|o| o.value)
        .filter(|v| !v.trim().is_empty())
        .collect();

    RemoteJobSnapshot {
        state,
        title: item.title,
        author: item.author,
        saved_chapters,
        chapter_total,
        percent,
        message: item.message,
        created_ms: item.created_ms,
        book_name_options,
        format_options,
    }
}

/// 基于服务端同源时钟（JobInfo.created_ms 减去容差）与书名/后缀评分匹配成品文件
pub(crate) fn select_best_library_file<'a>(
    items: &'a [RemoteLibraryRow],
    book_id: &str,
    title_hints: &[String],
    preferred_ext: &str,
    remote_created_ms: u64,
) -> Option<&'a RemoteLibraryRow> {
    let cutoff_ms = remote_created_ms.saturating_sub(LIBRARY_CLOCK_TOLERANCE_MS);
    let normalized_hints: Vec<String> = title_hints
        .iter()
        .map(|h| normalize_match_key(h))
        .filter(|h| !h.is_empty())
        .collect();
    let book_id_lower = book_id.trim().to_ascii_lowercase();

    let mut best: Option<(bool, i32, u64, &'a RemoteLibraryRow)> = None;

    for row in items {
        if row.kind != "file" || row.size == 0 || row.rel_path.trim().is_empty() {
            continue;
        }
        let ext = row.ext.trim().to_ascii_lowercase();
        if ext != "epub" && ext != "txt" {
            continue;
        }

        let stem_raw = Path::new(&row.name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&row.name);
        let stem_key = normalize_match_key(stem_raw);

        let mut score = 0i32;
        if normalized_hints.iter().any(|h| h == &stem_key) {
            score += 1000;
        } else if (!book_id_lower.is_empty() && stem_key.contains(&book_id_lower))
            || normalized_hints
                .iter()
                .any(|h| h.chars().count() >= 2 && (stem_key.contains(h.as_str()) || h.contains(stem_key.as_str())))
        {
            score += 400;
        }

        if ext == preferred_ext {
            score += 200;
        }

        let modified = row.modified_ms.unwrap_or(0);
        let is_fresh = remote_created_ms == 0 || modified >= cutoff_ms;
        // 若非本次任务期间更新的文件，仅允许书名或 book_id 明确命中的候选（兼容增量追更未重写 mtime）
        if !is_fresh && score < 400 {
            continue;
        }

        let candidate = (is_fresh, score, modified, row);
        let is_better = match best {
            None => true,
            Some((b_fresh, b_score, b_mod, _)) => {
                (candidate.0, candidate.1, candidate.2) > (b_fresh, b_score, b_mod)
            }
        };
        if is_better {
            best = Some(candidate);
        }
    }

    best.map(|(_, _, _, row)| row)
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
