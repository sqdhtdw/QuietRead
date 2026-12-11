use crate::error::AppResult;

const DPAPI_HEX_PREFIX: &str = "dpapi_hex:";

/// 判断持久化字符串是否已采用 DPAPI 十六进制前缀格式
#[cfg(test)]
pub fn is_encrypted_secret(stored: &str) -> bool {
    stored.starts_with(DPAPI_HEX_PREFIX)
}

/// 使用当前 Windows 用户上下文 DPAPI 加密敏感字符串（空串原样返回）
pub fn encrypt_secret(plaintext: &str) -> AppResult<String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }

    #[cfg(windows)]
    {
        use crate::error::AppError;
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{
            CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        };

        let bytes = plaintext.as_bytes();
        let len = u32::try_from(bytes.len())
            .map_err(|_| AppError::InvalidArgument("敏感配置内容过长".to_string()))?;
        let input = CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };

        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            let err = std::io::Error::last_os_error();
            return Err(AppError::Internal(format!("本地凭据加密失败：{err}")));
        }

        let encrypted = unsafe {
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
            let copied = slice.to_vec();
            LocalFree(output.pbData.cast());
            copied
        };
        Ok(format!("{DPAPI_HEX_PREFIX}{}", encode_hex(&encrypted)))
    }

    #[cfg(not(windows))]
    {
        Ok(plaintext.to_string())
    }
}

/// 解密本地凭据：支持 dpapi_hex 前缀密文、空串与历史明文；密文损坏或跨机不可解时降级为空串
pub fn decrypt_secret(stored: &str) -> String {
    if stored.is_empty() {
        return String::new();
    }
    let Some(hex_body) = stored.strip_prefix(DPAPI_HEX_PREFIX) else {
        // 兼容早期未加密的历史明文，下次保存时自动升级为 DPAPI 密文
        return stored.to_string();
    };
    let Some(cipher_bytes) = decode_hex(hex_body) else {
        eprintln!("[QuietRead] 警告：本地加密凭据格式损坏，已安全降级为空");
        return String::new();
    };
    if cipher_bytes.is_empty() {
        return String::new();
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{
            CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        };

        let Ok(len) = u32::try_from(cipher_bytes.len()) else {
            eprintln!("[QuietRead] 警告：本地加密凭据长度异常，已安全降级为空");
            return String::new();
        };
        let input = CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: cipher_bytes.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };

        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            eprintln!("[QuietRead] 警告：本地加密凭据解密失败（可能来自其他设备或账户），已安全降级为空");
            return String::new();
        }

        let plain_bytes = unsafe {
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
            let copied = slice.to_vec();
            LocalFree(output.pbData.cast());
            copied
        };
        match String::from_utf8(plain_bytes) {
            Ok(text) => text,
            Err(_) => {
                eprintln!("[QuietRead] 警告：本地加密凭据内容编码无效，已安全降级为空");
                String::new()
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = cipher_bytes;
        String::new()
    }
}

#[cfg(windows)]
fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[(b >> 4) as usize] as char);
        out.push(DIGITS[(b & 0x0F) as usize] as char);
    }
    out
}

fn decode_hex(raw: &str) -> Option<Vec<u8>> {
    let trimmed = raw.trim();
    let (pairs, remainder) = trimmed.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(pairs.len());
    for &[hi_raw, lo_raw] in pairs {
        let hi = from_hex_nibble(hi_raw)?;
        let lo = from_hex_nibble(lo_raw)?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn from_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
