use crate::error::{AppError, AppResult};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ZhConvertMode {
    #[default]
    None,
    /// 繁体转简体
    T2s,
    /// 简体转繁体
    S2t,
}

impl ZhConvertMode {
    pub fn parse(raw: Option<&str>) -> AppResult<Self> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("none") => Ok(Self::None),
            Some("t2s") => Ok(Self::T2s),
            Some("s2t") => Ok(Self::S2t),
            Some(other) => Err(AppError::InvalidArgument(format!(
                "无效的繁简转换模式：{other}"
            ))),
        }
    }

    pub fn resolve(
        request_override: Option<&str>,
        book_override: Option<&str>,
        global_default: &str,
    ) -> AppResult<Self> {
        let chosen = request_override
            .or(book_override)
            .unwrap_or(global_default);
        Self::parse(Some(chosen))
    }

    pub fn convert<'a>(self, text: &'a str) -> Cow<'a, str> {
        if text.is_empty() {
            return Cow::Borrowed(text);
        }
        match self {
            Self::None => Cow::Borrowed(text),
            Self::T2s => Cow::Owned(hanconv::t2s(text)),
            Self::S2t => Cow::Owned(hanconv::s2t(text)),
        }
    }
}
