use serde::Serialize;
use thiserror::Error;

/// 返回给前端的统一结构化错误
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    UnsupportedFormat(String),

    #[error("{0}")]
    InvalidRegex(String),

    #[error("{0}")]
    InvalidArgument(String),

    #[error("{0}")]
    CacheCorrupted(String),

    #[error("{0}")]
    EpubInvalid(String),

    #[error("{0}")]
    ShortcutConflict(String),

    #[error("{0}")]
    BackupInvalid(String),

    #[error("{0}")]
    ProviderUnavailable(String),

    #[error("{0}")]
    ProviderAuthFailed(String),

    #[error("{0}")]
    ProviderRateLimited(String),

    #[error("{0}")]
    ProviderError(String),

    #[error("文件读写失败：{0}")]
    Io(#[from] std::io::Error),

    #[error("数据库操作失败：{0}")]
    Db(#[from] rusqlite::Error),

    #[error("数据序列化失败：{0}")]
    Serde(#[from] serde_json::Error),

    #[error("压缩归档解析失败：{0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("系统内部错误：{0}")]
    Internal(String),
}

impl AppError {
    pub fn code(&self) -> &'static str {
        match self {
            AppError::NotFound(_) => "NOT_FOUND",
            AppError::UnsupportedFormat(_) => "UNSUPPORTED_FORMAT",
            AppError::InvalidRegex(_) => "INVALID_REGEX",
            AppError::InvalidArgument(_) => "INVALID_ARGUMENT",
            AppError::CacheCorrupted(_) => "CACHE_CORRUPTED",
            AppError::EpubInvalid(_) => "EPUB_INVALID",
            AppError::ShortcutConflict(_) => "SHORTCUT_CONFLICT",
            AppError::BackupInvalid(_) => "BACKUP_INVALID",
            AppError::ProviderUnavailable(_) => "PROVIDER_UNAVAILABLE",
            AppError::ProviderAuthFailed(_) => "PROVIDER_AUTH_FAILED",
            AppError::ProviderRateLimited(_) => "PROVIDER_RATE_LIMITED",
            AppError::ProviderError(_) => "PROVIDER_ERROR",
            AppError::Io(_) => "IO_ERROR",
            AppError::Db(_) => "DB_ERROR",
            AppError::Serde(_) => "SERDE_ERROR",
            AppError::Zip(_) => "EPUB_INVALID",
            AppError::Internal(_) => "INTERNAL_ERROR",
        }
    }

    pub fn to_command_error(&self) -> CommandError {
        CommandError {
            code: self.code().to_string(),
            message: self.to_string(),
        }
    }
}

impl From<AppError> for CommandError {
    fn from(value: AppError) -> Self {
        value.to_command_error()
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_command_error().serialize(serializer)
    }
}

pub type AppResult<T> = Result<T, AppError>;
