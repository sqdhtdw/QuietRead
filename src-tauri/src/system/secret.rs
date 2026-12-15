use crate::error::AppResult;
use std::path::PathBuf;
use std::sync::OnceLock;

const DPAPI_HEX_PREFIX: &str = "dpapi_hex:";
const SANDBOX_HEX_PREFIX: &str = "sandbox_hex:";
pub const SANDBOX_KEY_FILE_NAME: &str = ".quietread-sandbox.key";

#[cfg(any(not(target_os = "windows"), test))]
const SANDBOX_CIPHER_VERSION: u8 = 0x01;
#[cfg(any(not(target_os = "windows"), test))]
const SANDBOX_NONCE_LEN: usize = 16;
#[cfg(any(not(target_os = "windows"), test))]
const SANDBOX_MAC_LEN: usize = 32;

static SANDBOX_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

#[cfg(any(not(target_os = "windows"), test))]
static SANDBOX_KEY_FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 注册应用数据目录，供非 Windows 平台的沙盒密钥文件持久化使用
pub fn set_data_dir(dir: PathBuf) {
    let _ = SANDBOX_DATA_DIR.set(dir);
}

/// 判断持久化字符串是否已采用受保护密文前缀格式（DPAPI 或沙盒密钥加密）
#[cfg(test)]
pub fn is_encrypted_secret(stored: &str) -> bool {
    stored.starts_with(DPAPI_HEX_PREFIX) || stored.starts_with(SANDBOX_HEX_PREFIX)
}

/// 加密本地敏感字符串（空串原样返回）：
/// - Windows：使用当前用户上下文 DPAPI；
/// - 非 Windows（如 iOS）：使用应用沙盒独立随机密钥文件 + SHA-256 流密码与 HMAC-SHA256 认证加密。
pub fn encrypt_secret(plaintext: &str) -> AppResult<String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }

    #[cfg(target_os = "windows")]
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

    #[cfg(not(target_os = "windows"))]
    {
        let key = resolve_sandbox_master_key()?;
        encrypt_with_sandbox_key(&key, plaintext)
    }
}

/// 解密本地凭据：支持 dpapi_hex / sandbox_hex 前缀密文、空串与历史明文；密文损坏或跨机不可解时安全降级为空串
pub fn decrypt_secret(stored: &str) -> String {
    if stored.is_empty() {
        return String::new();
    }

    if let Some(hex_body) = stored.strip_prefix(DPAPI_HEX_PREFIX) {
        return decrypt_dpapi_hex(hex_body);
    }

    if let Some(hex_body) = stored.strip_prefix(SANDBOX_HEX_PREFIX) {
        return decrypt_sandbox_hex(hex_body);
    }

    // 兼容早期未加密的历史明文，下次保存时自动升级为密文
    stored.to_string()
}

fn decrypt_dpapi_hex(hex_body: &str) -> String {
    let Some(cipher_bytes) = decode_hex(hex_body) else {
        eprintln!("[QuietRead] 警告：本地加密凭据格式损坏，已安全降级为空");
        return String::new();
    };
    if cipher_bytes.is_empty() {
        return String::new();
    }

    #[cfg(target_os = "windows")]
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

    #[cfg(not(target_os = "windows"))]
    {
        let _ = cipher_bytes;
        eprintln!("[QuietRead] 警告：当前平台不支持解密 Windows DPAPI 凭据，已安全降级为空");
        String::new()
    }
}

fn decrypt_sandbox_hex(hex_body: &str) -> String {
    #[cfg(not(target_os = "windows"))]
    {
        let Ok(key) = resolve_sandbox_master_key() else {
            eprintln!("[QuietRead] 警告：读取沙盒凭据密钥失败，已安全降级为空");
            return String::new();
        };
        match decrypt_with_sandbox_key_hex(&key, hex_body) {
            Some(plain) => plain,
            None => {
                eprintln!("[QuietRead] 警告：沙盒加密凭据校验失败或已损坏，已安全降级为空");
                String::new()
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = hex_body;
        eprintln!("[QuietRead] 警告：当前平台不支持解密非 Windows 沙盒凭据，已安全降级为空");
        String::new()
    }
}

#[cfg(not(target_os = "windows"))]
fn resolve_sandbox_master_key() -> AppResult<[u8; 32]> {
    let dir = SANDBOX_DATA_DIR
        .get()
        .cloned()
        .unwrap_or_else(|| std::env::temp_dir().join("quietread-sandbox"));
    load_or_create_sandbox_key_in(&dir)
}

#[cfg(any(not(target_os = "windows"), test))]
pub(crate) fn load_or_create_sandbox_key_in(data_dir: &std::path::Path) -> AppResult<[u8; 32]> {
    use crate::error::AppError;
    use std::fs::{self, OpenOptions};
    use std::io::Write;

    let _guard = SANDBOX_KEY_FILE_LOCK
        .lock()
        .map_err(|_| AppError::Internal("沙盒密钥锁异常".to_string()))?;

    let key_path = data_dir.join(SANDBOX_KEY_FILE_NAME);
    if let Some(existing) = read_sandbox_key_file(&key_path) {
        return Ok(existing);
    }

    fs::create_dir_all(data_dir)?;

    let mut key = [0u8; 32];
    getrandom::fill(&mut key)
        .map_err(|err| AppError::Internal(format!("生成沙盒随机密钥失败：{err}")))?;
    let encoded = encode_hex(&key);

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    match opts.open(&key_path) {
        Ok(mut file) => {
            file.write_all(encoded.as_bytes())?;
            file.sync_all()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
            }
            Ok(key)
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            read_sandbox_key_file(&key_path).ok_or_else(|| {
                AppError::Internal("沙盒密钥文件已存在但内容格式无效".to_string())
            })
        }
        Err(err) => Err(AppError::from(err)),
    }
}

#[cfg(any(not(target_os = "windows"), test))]
fn read_sandbox_key_file(path: &std::path::Path) -> Option<[u8; 32]> {
    let raw = std::fs::read(path).ok()?;
    if raw.len() == 32 {
        let mut key = [0u8; 32];
        key.copy_from_slice(&raw);
        return Some(key);
    }
    let text = std::str::from_utf8(&raw).ok()?;
    let decoded = decode_hex(text)?;
    if decoded.len() == 32 {
        let mut key = [0u8; 32];
        key.copy_from_slice(&decoded);
        Some(key)
    } else {
        None
    }
}

#[cfg(any(not(target_os = "windows"), test))]
pub(crate) fn encrypt_with_sandbox_key(master_key: &[u8; 32], plaintext: &str) -> AppResult<String> {
    use crate::error::AppError;

    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let mut nonce = [0u8; SANDBOX_NONCE_LEN];
    getrandom::fill(&mut nonce)
        .map_err(|err| AppError::Internal(format!("生成凭据随机向量失败：{err}")))?;

    let enc_key = derive_sandbox_subkey(b"quietread-sandbox-enc-v1", master_key);
    let mac_key = derive_sandbox_subkey(b"quietread-sandbox-mac-v1", master_key);

    let plain_bytes = plaintext.as_bytes();
    let mut cipher = vec![0u8; plain_bytes.len()];
    apply_sha256_ctr(&enc_key, &nonce, plain_bytes, &mut cipher);

    let mut payload = Vec::with_capacity(1 + SANDBOX_NONCE_LEN + cipher.len() + SANDBOX_MAC_LEN);
    payload.push(SANDBOX_CIPHER_VERSION);
    payload.extend_from_slice(&nonce);
    payload.extend_from_slice(&cipher);
    let tag = hmac_sha256(&mac_key, &payload);
    payload.extend_from_slice(&tag);

    Ok(format!("{SANDBOX_HEX_PREFIX}{}", encode_hex(&payload)))
}

#[cfg(any(not(target_os = "windows"), test))]
pub(crate) fn decrypt_with_sandbox_key(master_key: &[u8; 32], stored: &str) -> Option<String> {
    let hex_body = stored.strip_prefix(SANDBOX_HEX_PREFIX)?;
    decrypt_with_sandbox_key_hex(master_key, hex_body)
}

#[cfg(any(not(target_os = "windows"), test))]
fn decrypt_with_sandbox_key_hex(master_key: &[u8; 32], hex_body: &str) -> Option<String> {
    let payload = decode_hex(hex_body)?;
    let min_len = 1 + SANDBOX_NONCE_LEN + SANDBOX_MAC_LEN;
    if payload.len() < min_len || payload[0] != SANDBOX_CIPHER_VERSION {
        return None;
    }

    let mac_offset = payload.len() - SANDBOX_MAC_LEN;
    let body = &payload[..mac_offset];
    let given_tag = &payload[mac_offset..];

    let mac_key = derive_sandbox_subkey(b"quietread-sandbox-mac-v1", master_key);
    let expected_tag = hmac_sha256(&mac_key, body);
    if !constant_time_eq(&expected_tag, given_tag) {
        return None;
    }

    let nonce = &body[1..1 + SANDBOX_NONCE_LEN];
    let cipher = &body[1 + SANDBOX_NONCE_LEN..];
    let enc_key = derive_sandbox_subkey(b"quietread-sandbox-enc-v1", master_key);
    let mut plain = vec![0u8; cipher.len()];
    apply_sha256_ctr(&enc_key, nonce, cipher, &mut plain);
    String::from_utf8(plain).ok()
}

#[cfg(any(not(target_os = "windows"), test))]
fn derive_sandbox_subkey(label: &[u8], master_key: &[u8; 32]) -> [u8; 32] {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(label);
    hasher.update(master_key);
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

#[cfg(any(not(target_os = "windows"), test))]
fn apply_sha256_ctr(enc_key: &[u8; 32], nonce: &[u8], input: &[u8], output: &mut [u8]) {
    use sha2::{Digest, Sha256};

    for (block_idx, (in_chunk, out_chunk)) in input
        .chunks(32)
        .zip(output.chunks_mut(32))
        .enumerate()
    {
        let mut hasher = Sha256::new();
        hasher.update(enc_key);
        hasher.update(nonce);
        hasher.update((block_idx as u32).to_be_bytes());
        let keystream = hasher.finalize();
        for (i, (&src, dst)) in in_chunk.iter().zip(out_chunk.iter_mut()).enumerate() {
            *dst = src ^ keystream[i];
        }
    }
}

#[cfg(any(not(target_os = "windows"), test))]
fn hmac_sha256(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..32 {
        ipad[i] ^= key[i];
        opad[i] ^= key[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let outer_hash = outer.finalize();

    let mut tag = [0u8; 32];
    tag.copy_from_slice(&outer_hash);
    tag
}

#[cfg(any(not(target_os = "windows"), test))]
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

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
