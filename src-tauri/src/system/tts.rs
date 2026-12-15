use crate::error::{AppError, AppResult};
use crate::models::AppSettings;
use crate::system::startup_log;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use reqwest::Client;
use rustls::pki_types::ServerName;
use serde::Serialize;
use serde_json::json;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::Url;

pub const DEFAULT_EDGE_VOICE: &str = "zh-CN-XiaoxiaoNeural";

#[derive(Clone, Copy)]
struct EdgeEndpoint {
    host: &'static str,
    path_prefix: &'static str,
}

const EDGE_PORT: u16 = 443;
const EDGE_TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const EDGE_CHROMIUM_MAJOR_VERSION: &str = "143";
const EDGE_SEC_MS_GEC_VERSION: &str = "2-143.0.3650.75";
const EDGE_ORIGIN: &str = "chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold";
const WIN_EPOCH_OFFSET_SECS: u64 = 11_644_473_600;

/// 主端点使用 api.msedgeservices.com，失败时回退至上游 rany2/edge-tts v7.4.2 的 speech.platform.bing.com
const EDGE_ENDPOINTS: &[EdgeEndpoint] = &[
    EdgeEndpoint {
        host: "api.msedgeservices.com",
        path_prefix: "/tts/cognitiveservices/websocket/v1?Ocp-Apim-Subscription-Key=6A5AA1D4EAFF4E9FB37E23D68491D6F4",
    },
    EdgeEndpoint {
        host: "speech.platform.bing.com",
        path_prefix: "/consumer/speech/synthesize/readaloud/edge/v1?TrustedClientToken=6A5AA1D4EAFF4E9FB37E23D68491D6F4",
    },
];

static EDGE_CLOCK_SKEW_SECS: AtomicI64 = AtomicI64::new(0);

// 对齐上游 rany2/edge-tts v7.4.2 drm.py 的 Sec-MS-GEC v2 常量
const SHA256_INITIAL: [u32; 8] = [
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
    0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
];
const SHA256_STATE: [u32; 8] = [
    0xFD9FBEA2, 0x91243CE7, 0xBE499094, 0xCD2E1E0A,
    0x6C006F49, 0x04BD35AB, 0xFEB0A7E4, 0x03EFFBD2,
];
const SHA256_SCHEDULE: [u32; 14] = [
    0xEB24BF9E, 0x1558691F, 0xA0C09EE2, 0x0CFA32BA,
    0xA622EE8C, 0xD1DD9491, 0xC0DD25A0, 0xF9E70AB6,
    0xF0C31573, 0x7058CE4E, 0x7188E606, 0x00E5AB33,
    0xD258B060, 0x72766564,
];
const SHA256_ROUND_CONSTANTS: [u32; 64] = [
    0x428A2F98, 0x71374491, 0xB5C0FBCF, 0xE9B5DBA5,
    0x3956C25B, 0x59F111F1, 0x923F82A4, 0xAB1C5ED5,
    0xD807AA98, 0x12835B01, 0x243185BE, 0x550C7DC3,
    0x72BE5D74, 0x80DEB1FE, 0x9BDC06A7, 0xC19BF174,
    0xE49B69C1, 0xEFBE4786, 0x0FC19DC6, 0x240CA1CC,
    0x2DE92C6F, 0x4A7484AA, 0x5CB0A9DC, 0x76F988DA,
    0x983E5152, 0xA831C66D, 0xB00327C8, 0xBF597FC7,
    0xC6E00BF3, 0xD5A79147, 0x06CA6351, 0x14292967,
    0x27B70A85, 0x2E1B2138, 0x4D2C6DFC, 0x53380D13,
    0x650A7354, 0x766A0ABB, 0x81C2C92E, 0x92722C85,
    0xA2BFE8A1, 0xA81A664B, 0xC24B8B70, 0xC76C51A3,
    0xD192E819, 0xD6990624, 0xF40E3585, 0x106AA070,
    0x19A4C116, 0x1E376C08, 0x2748774C, 0x34B0BCB5,
    0x391C0CB3, 0x4ED8AA4A, 0x5B9CCA4F, 0x682E6FF3,
    0x748F82EE, 0x78A5636F, 0x84C87814, 0x8CC70208,
    0x90BEFFFA, 0xA4506CEB, 0xBEF9A3F7, 0xC67178F2,
];
const SHA256_ADJUSTMENT: u32 = 0xC9DC06A7;
const SHA256_SIGMA0_ADJUSTMENT: u32 = 0x059C0B80;
const SHA256_SIGMA1_ADJUSTMENT: u32 = 0x000B92C0;

const CS64_COEFFICIENTS: [(u32, u32); 14] = [
    (0xE82E91B1, 0xB32700D0),
    (0x44DE24C6, 0x88DFF51D),
    (0x3BEB65BC, 0x29514038),
    (0xC89C5933, 0xB328CBDF),
    (0x8D1EC211, 0xD405B4D5),
    (0x314EF5D5, 0x26E55F3C),
    (0xE92491B1, 0x607801C6),
    (0xF0A5B9D5, 0x82B2C1FB),
    (0x06064CF3, 0xFA51A3DA),
    (0xDA79FA60, 0x207CC464),
    (0xBED20560, 0x3C3C74F3),
    (0x89F9C9F8, 0xD2D14B61),
    (0x35FA38C6, 0xBB04A2C1),
    (0xCB49E3C6, 0xC5626167),
];
const CS64_FACTOR: u32 = 0x82893933;
const CS64_ADJUSTMENT0: u32 = 0xF2F90B1A;
const CS64_ADJUSTMENT1: u32 = 0x0B1A0000;

const EDGE_TIMEOUT: Duration = Duration::from_secs(12);
const CUSTOM_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_TEXT_CHARS: usize = 4_000;
const MAX_WS_HEADER_BYTES: usize = 16 * 1024;
const MAX_WS_FRAME_BYTES: usize = 8 * 1024 * 1024;
const MAX_AUDIO_BYTES: usize = 12 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeVoiceInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub lang: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsSynthesizeResult {
    pub mime_type: String,
    pub audio_base64: String,
}

pub const EDGE_VOICES: &[EdgeVoiceInfo] = &[
    EdgeVoiceInfo {
        id: "zh-CN-XiaoxiaoNeural",
        label: "晓晓（女 · 温暖自然）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-CN-YunxiNeural",
        label: "云希（男 · 阳光叙事）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-CN-YunjianNeural",
        label: "云健（男 · 沉稳有声）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-CN-XiaoyiNeural",
        label: "晓伊（女 · 柔和生动）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-CN-YunyangNeural",
        label: "云扬（男 · 新闻播报）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-CN-XiaochenNeural",
        label: "晓辰（女 · 自然闲谈）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-CN-XiaohanNeural",
        label: "晓涵（女 · 知性温润）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-CN-XiaomengNeural",
        label: "晓梦（女 · 轻快清甜）",
        lang: "zh-CN",
    },
    EdgeVoiceInfo {
        id: "zh-HK-HiuGaaiNeural",
        label: "晓佳（女 · 粤语）",
        lang: "zh-HK",
    },
    EdgeVoiceInfo {
        id: "zh-HK-WanLungNeural",
        label: "云龙（男 · 粤语）",
        lang: "zh-HK",
    },
    EdgeVoiceInfo {
        id: "zh-TW-HsiaoChenNeural",
        label: "晓臻（女 · 台湾国语）",
        lang: "zh-TW",
    },
    EdgeVoiceInfo {
        id: "zh-TW-YunJheNeural",
        label: "云哲（男 · 台湾国语）",
        lang: "zh-TW",
    },
    EdgeVoiceInfo {
        id: "en-US-AvaMultilingualNeural",
        label: "Ava Multilingual（女 · 多语）",
        lang: "en-US",
    },
    EdgeVoiceInfo {
        id: "en-US-AndrewMultilingualNeural",
        label: "Andrew Multilingual（男 · 多语）",
        lang: "en-US",
    },
];

pub fn list_edge_voices() -> Vec<EdgeVoiceInfo> {
    EDGE_VOICES.to_vec()
}

pub fn escape_ssml_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        // 过滤 XML 1.0 非法控制字符，仅保留制表符、换行与回车
        let code = ch as u32;
        if (code < 0x20 && !matches!(ch, '\t' | '\n' | '\r')) || code == 0x7F {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn format_edge_rate(rate: f64) -> String {
    let safe = if rate.is_finite() {
        rate.clamp(0.5, 2.0)
    } else {
        1.0
    };
    let delta_pct = ((safe - 1.0) * 100.0).round() as i64;
    format!("{delta_pct:+}%")
}

pub fn sanitize_edge_voice(raw: &str) -> &str {
    let trimmed = raw.trim();
    if !trimmed.is_empty()
        && trimmed.len() <= 80
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        trimmed
    } else {
        DEFAULT_EDGE_VOICE
    }
}

pub fn build_edge_ssml(text: &str, raw_voice: &str, rate: f64) -> String {
    let voice = sanitize_edge_voice(raw_voice);
    let mut lang_parts = voice.split('-');
    let lang = match (lang_parts.next(), lang_parts.next()) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => format!("{a}-{b}"),
        _ => "zh-CN".to_string(),
    };
    let rate_str = format_edge_rate(rate);
    let escaped = escape_ssml_text(text);
    format!(
        "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='{lang}'>\
         <voice name='{voice}'>\
         <prosody pitch='+0Hz' rate='{rate_str}' volume='+0%'>{escaped}</prosody>\
         </voice></speak>"
    )
}

fn format_edge_timestamp(unix_secs: u64) -> String {
    const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let weekday = WEEKDAYS[(days.rem_euclid(7)) as usize];
    // Howard Hinnant civil-from-days 算法，将自 1970-01-01 起的天数转换为公历 UTC 日期
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let month_name = MONTHS[(month - 1) as usize];
    format!(
        "{weekday} {month_name} {day:02} {year:04} {hour:02}:{minute:02}:{second:02} GMT+0000 (Coordinated Universal Time)"
    )
}

fn sigma0(v: u32) -> u32 {
    v.rotate_right(7) ^ v.rotate_right(18) ^ (v >> 3)
}

fn sigma1(v: u32) -> u32 {
    v.rotate_right(17) ^ v.rotate_right(19) ^ (v >> 10)
}

fn expand_sha256_schedule(words: &mut [u32; 64], first_word: usize) {
    for i in first_word..64 {
        words[i] = sigma1(words[i - 2])
            .wrapping_add(words[i - 7])
            .wrapping_add(sigma0(words[i - 15]))
            .wrapping_add(words[i - 16]);
    }
}

fn sha256_rounds(state: [u32; 8], words: &[u32; 64], first_round: usize) -> [u32; 8] {
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
    for (index, &word) in words.iter().enumerate().skip(first_round) {
        let k = if first_round == 14 && index == 14 {
            SHA256_ADJUSTMENT
        } else {
            SHA256_ROUND_CONSTANTS[index]
        };
        let big_s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = g ^ (e & (f ^ g));
        let t1 = h
            .wrapping_add(big_s1)
            .wrapping_add(ch)
            .wrapping_add(k)
            .wrapping_add(word);
        let big_s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) | (c & (a | b));
        let t2 = big_s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    [a, b, c, d, e, f, g, h]
}

fn edge_sha256_init(prefix: &[u8]) -> [u32; 8] {
    let mut words = [0u32; 64];
    words[14] = u32::from_be_bytes([0, prefix[0], prefix[1], prefix[2]]);
    words[15] = u32::from_be_bytes([prefix[3], prefix[4], prefix[5], prefix[6]]);
    for index in 16..30 {
        let mut value = SHA256_SCHEDULE[index - 16];
        if index - 2 >= 14 {
            let s1 = sigma1(words[index - 2]);
            value = value.wrapping_add(if index == 16 {
                s1 ^ SHA256_SIGMA1_ADJUSTMENT
            } else {
                s1
            });
        }
        if index - 7 >= 14 {
            value = value.wrapping_add(words[index - 7]);
        }
        if index - 15 >= 14 {
            let s0 = sigma0(words[index - 15]);
            value = value.wrapping_add(if index == 29 {
                s0 ^ SHA256_SIGMA0_ADJUSTMENT
            } else {
                s0
            });
        }
        words[index] = value;
    }
    words[30] = sigma1(words[28])
        .wrapping_add(words[23])
        .wrapping_add(sigma0(words[15]))
        .wrapping_add(words[14])
        .wrapping_add(SHA256_ADJUSTMENT)
        .wrapping_sub(SHA256_ROUND_CONSTANTS[14]);
    expand_sha256_schedule(&mut words, 31);
    let working = sha256_rounds(SHA256_STATE, &words, 14);
    let mut out = [0u32; 8];
    for i in 0..8 {
        out[i] = SHA256_INITIAL[i].wrapping_add(working[i]);
    }
    out
}

fn edge_sha256_digest(data: &[u8]) -> [u8; 32] {
    let total_len = 57 + data.len();
    let pad_zeros = (55isize - (total_len as isize)).rem_euclid(64) as usize;
    let mut padded = Vec::with_capacity(data.len().saturating_sub(7) + 1 + pad_zeros + 8);
    padded.extend_from_slice(&data[7..]);
    padded.push(0x80);
    padded.resize(padded.len() + pad_zeros, 0);
    padded.extend_from_slice(&((total_len as u64) * 8).to_be_bytes());

    let mut state = edge_sha256_init(&data[..7]);
    for chunk in padded.as_chunks::<64>().0 {
        let mut words = [0u32; 64];
        for (i, slot) in words.iter_mut().take(16).enumerate() {
            let off = i * 4;
            *slot = u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        expand_sha256_schedule(&mut words, 16);
        let working = sha256_rounds(state, &words, 0);
        for i in 0..8 {
            state[i] = state[i].wrapping_add(working[i]);
        }
    }
    let mut digest = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        digest[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

fn words_le4_even(data: &[u8]) -> Vec<u32> {
    let mut padded = Vec::with_capacity(data.len() + 7);
    padded.extend_from_slice(data);
    let rem = padded.len() % 4;
    if rem != 0 {
        padded.resize(padded.len() + (4 - rem), 0);
    }
    let mut words: Vec<u32> = padded
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| u32::from_le_bytes(c))
        .collect();
    if !words.len().is_multiple_of(2) {
        words.push(0);
    }
    words
}

fn edge_cs64_digest(data: &[u8], digest: &[u8; 32]) -> (u32, u32) {
    let key_a = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) | 1;
    let key_b = u32::from_le_bytes([digest[4], digest[5], digest[6], digest[7]]) | 1;
    let factors = [
        key_a.wrapping_mul(CS64_FACTOR),
        key_b.wrapping_mul(CS64_FACTOR),
    ];
    let mut terms = Vec::with_capacity(CS64_COEFFICIENTS.len() + data.len() / 4 + 4);
    let mut offsets = Vec::with_capacity(CS64_COEFFICIENTS.len() + data.len() / 4 + 4);
    for (index, &(coeff, offset)) in CS64_COEFFICIENTS.iter().enumerate() {
        terms.push(coeff.wrapping_mul(factors[index % 2]));
        offsets.push(offset);
    }
    let mut prefixed = Vec::with_capacity(data.len() + 1);
    prefixed.push(0);
    prefixed.extend_from_slice(data);
    for (index, word) in words_le4_even(&prefixed).into_iter().enumerate() {
        let mut term = word.wrapping_mul(if index % 2 == 0 { key_a } else { key_b });
        let mut offset = word
            .rotate_left(16)
            .wrapping_mul(if index % 2 == 0 { 0xEF0569FB } else { 0xC31713DB });
        if index == 0 {
            term = term.wrapping_add(CS64_ADJUSTMENT0.wrapping_mul(factors[0]));
            offset = offset.wrapping_add(CS64_ADJUSTMENT1);
        }
        terms.push(term);
        offsets.push(offset);
    }

    let mut swap_acc = 0u32;
    let mut swap_last = 0u32;
    let mut state = 0u32;
    let mut acc = 0u32;
    for index in (0..terms.len()).step_by(2) {
        let x = terms[index];
        let y = terms[index + 1];
        let t0 = offsets[index].wrapping_add(x).rotate_left(16);
        let q0 = t0.wrapping_mul(0x76F50F34);
        swap_acc = swap_acc.wrapping_add(q0.rotate_left(16).wrapping_mul(0xC3EFEA97).wrapping_add(q0));
        let t1 = offsets[index + 1].wrapping_add(y).rotate_left(16);
        let q1 = t1.wrapping_mul(0x1881CE3C);
        swap_last = q1.rotate_left(16).wrapping_mul(0x35BD1EC9).wrapping_add(q1);
        swap_acc = swap_acc.wrapping_add(swap_last);

        state = state.wrapping_mul(key_a).wrapping_add(x);
        state = state.rotate_left(16).wrapping_mul(0xCF98B111);
        state = state.rotate_left(16).wrapping_mul(0x87085B9F);
        state = state.rotate_left(16).wrapping_mul(0x12CEB96D);
        state = state.rotate_left(16).wrapping_mul(0x257E1D83);
        acc = acc.wrapping_add(state);

        let t2 = state.wrapping_mul(key_b).wrapping_add(y);
        let t2 = t2.rotate_left(16).wrapping_mul(0xA27416F5);
        let t2 = t2.rotate_left(16).wrapping_mul(0xD38396FF);
        state = t2
            .rotate_left(16)
            .wrapping_mul(0x7C932B89)
            .rotate_left(16)
            .wrapping_mul(0xBFA49F69);
        acc = acc.wrapping_add(state);
    }
    (swap_last ^ state, swap_acc ^ acc)
}

/// 生成 Edge Read Aloud v2 复合 Sec-MS-GEC 令牌（`<16位大写hex>-<64位大写hex>`）
pub fn compute_sec_ms_gec(unix_secs: u64) -> String {
    let mut ticks = unix_secs.saturating_add(WIN_EPOCH_OFFSET_SECS);
    ticks -= ticks % 300;
    let ticks_100ns = u128::from(ticks) * 10_000_000u128;
    let raw = format!("{ticks_100ns}{EDGE_TRUSTED_CLIENT_TOKEN}");
    let digest = edge_sha256_digest(raw.as_bytes());
    let (w0, w1) = edge_cs64_digest(raw.as_bytes(), &digest);
    let mut cs64_bytes = [0u8; 8];
    cs64_bytes[..4].copy_from_slice(&w0.to_le_bytes());
    cs64_bytes[4..].copy_from_slice(&w1.to_le_bytes());
    format!("{}-{}", encode_hex_upper(&cs64_bytes), encode_hex_upper(&digest))
}

/// 解析 HTTP 响应头中的 RFC 2616 / IMF-fixdate 日期为 UTC Unix 秒数（用于 403 时钟偏差校准）
pub fn parse_http_date_unix(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    let without_day = trimmed.split_once(',').map(|(_, rest)| rest.trim()).unwrap_or(trimmed);
    let parts: Vec<&str> = without_day.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let day: u32 = parts[0].parse().ok()?;
    let month: u32 = match parts[1].to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return None,
    };
    let year: i64 = parts[2].parse().ok()?;
    let time_parts: Vec<&str> = parts[3].split(':').collect();
    if time_parts.len() != 3 {
        return None;
    }
    let hour: u32 = time_parts[0].parse().ok()?;
    let minute: u32 = time_parts[1].parse().ok()?;
    let second: u32 = time_parts[2].parse().ok()?;
    if !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second))
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// 根据 403 响应中的服务端 `Date` 计算时钟偏移与刷新后的令牌；若令牌未变化返回 `None` 避免盲目重试
pub fn compute_retry_token_from_date(
    prev_token: &str,
    client_unix_secs: i64,
    date_header: &str,
) -> Option<(i64, String)> {
    let server_unix = parse_http_date_unix(date_header)?;
    if server_unix < 0 {
        return None;
    }
    let next_token = compute_sec_ms_gec(server_unix as u64);
    if next_token == prev_token {
        return None;
    }
    Some((server_unix - client_unix_secs, next_token))
}

/// 仅当自定义地址未包含路径或仅停留在 `/v1` 时自动补全 `/v1/audio/speech`；其余显式路径原样保留
pub fn normalize_custom_tts_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidArgument(
            "尚未配置自定义 TTS 接口地址".to_string(),
        ));
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(AppError::InvalidArgument(
            "自定义 TTS 接口地址需以 http:// 或 https:// 开头".to_string(),
        ));
    }
    let mut parsed = Url::parse(trimmed)
        .map_err(|_| AppError::InvalidArgument("自定义 TTS 接口地址格式无效".to_string()))?;
    let trimmed_path = parsed.path().trim_end_matches('/');
    if trimmed_path.is_empty() || trimmed_path.eq_ignore_ascii_case("/v1") {
        parsed.set_path("/v1/audio/speech");
        return Ok(parsed.to_string());
    }
    Ok(trimmed.to_string())
}

pub async fn synthesize(
    settings: &AppSettings,
    text: &str,
    rate: f64,
    engine_override: Option<&str>,
    voice_override: Option<&str>,
) -> AppResult<TtsSynthesizeResult> {
    let cleaned = text.trim();
    if cleaned.is_empty() {
        return Err(AppError::InvalidArgument("朗读文本不能为空".to_string()));
    }
    if cleaned.chars().count() > MAX_TEXT_CHARS {
        return Err(AppError::InvalidArgument("单段朗读文本过长".to_string()));
    }
    let engine = engine_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(settings.tts_engine.as_str());
    match engine {
        "edge" => {
            let voice = voice_override
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(settings.tts_edge_voice.as_str());
            synthesize_edge(cleaned, voice, rate).await
        }
        "custom" => synthesize_custom(settings, cleaned, rate).await,
        "local" => Err(AppError::InvalidArgument(
            "本地离线语音由前端系统语音引擎直接播报".to_string(),
        )),
        other => Err(AppError::InvalidArgument(format!("不支持的听书引擎：{other}"))),
    }
}

async fn synthesize_custom(
    settings: &AppSettings,
    text: &str,
    rate: f64,
) -> AppResult<TtsSynthesizeResult> {
    let endpoint = normalize_custom_tts_url(&settings.tts_custom_url)?;
    let parsed = Url::parse(&endpoint)
        .map_err(|_| AppError::InvalidArgument("自定义 TTS 接口地址格式无效".to_string()))?;
    let client = custom_http_client(is_loopback_url(&parsed))?;

    let model = {
        let m = settings.tts_custom_model.trim();
        if m.is_empty() { "tts-1" } else { m }
    };
    let voice = {
        let v = settings.tts_custom_voice.trim();
        if v.is_empty() { "alloy" } else { v }
    };
    let speed = if rate.is_finite() {
        (rate.clamp(0.25, 4.0) * 100.0).round() / 100.0
    } else {
        1.0
    };

    let mut req = client
        .post(endpoint)
        .header(CONTENT_TYPE, "application/json")
        .header(USER_AGENT, "QuietRead/1.1")
        .json(&json!({
            "model": model,
            "input": text,
            "voice": voice,
            "speed": speed,
        }));
    let api_key = settings.tts_custom_key.trim();
    if !api_key.is_empty() {
        req = req.header(AUTHORIZATION, format!("Bearer {api_key}"));
    }

    let resp = req
        .send()
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("请求自定义 TTS 失败：{err}")))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(AppError::ProviderUnavailable(format!(
            "自定义 TTS 返回错误状态码：{}",
            status.as_u16()
        )));
    }
    let header_mime = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.split(';').next())
        .map(|s| s.trim().to_ascii_lowercase());

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_AUDIO_BYTES {
            return Err(AppError::InvalidArgument("合成音频体积超出上限".to_string()));
        }
    }
    let mut audio = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res
            .map_err(|err| AppError::ProviderUnavailable(format!("读取自定义 TTS 音频失败：{err}")))?;
        if audio.len().saturating_add(chunk.len()) > MAX_AUDIO_BYTES {
            return Err(AppError::InvalidArgument("合成音频体积超出上限".to_string()));
        }
        audio.extend_from_slice(&chunk);
    }
    if audio.is_empty() {
        return Err(AppError::ProviderUnavailable("自定义 TTS 返回了空音频".to_string()));
    }
    let mime_type = sniff_audio_mime(&audio, header_mime.as_deref()).to_string();
    Ok(TtsSynthesizeResult {
        mime_type,
        audio_base64: BASE64_STANDARD.encode(&audio),
    })
}

async fn synthesize_edge(text: &str, voice: &str, rate: f64) -> AppResult<TtsSynthesizeResult> {
    let mut last_err: Option<AppError> = None;
    for &endpoint in EDGE_ENDPOINTS {
        match synthesize_edge_endpoint(endpoint, text, voice, rate).await {
            Ok(res) => return Ok(res),
            Err(err) => {
                startup_log::log_warn(
                    "tts.edge",
                    &format!("节点 {} 合成失败：{}", endpoint.host, err),
                );
                last_err = Some(err);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| AppError::ProviderUnavailable("微软在线语音暂不可用".to_string())))
}

async fn synthesize_edge_endpoint(
    endpoint: EdgeEndpoint,
    text: &str,
    voice: &str,
    rate: f64,
) -> AppResult<TtsSynthesizeResult> {
    let raw_now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let skew = EDGE_CLOCK_SKEW_SECS.load(Ordering::Relaxed);
    let adjusted_now = raw_now.saturating_add(skew).max(0) as u64;
    let first_token = compute_sec_ms_gec(adjusted_now);

    match tokio::time::timeout(
        EDGE_TIMEOUT,
        synthesize_edge_once(endpoint, text, voice, rate, adjusted_now, &first_token),
    )
    .await
    {
        Ok(Ok(res)) => Ok(res),
        Err(_) => Err(AppError::ProviderUnavailable("连接超时".to_string())),
        Ok(Err(EdgeAttemptError::HandshakeRejected {
            status_code: 403,
            date_header,
            ..
        })) => {
            let Some(date_str) = date_header.as_deref() else {
                return Err(AppError::ProviderUnavailable("403 鉴权被拒".to_string()));
            };
            let Some((new_skew, retry_token)) =
                compute_retry_token_from_date(&first_token, raw_now, date_str)
            else {
                return Err(AppError::ProviderUnavailable(
                    "403 鉴权被拒（非时钟偏差）".to_string(),
                ));
            };
            EDGE_CLOCK_SKEW_SECS.store(new_skew, Ordering::Relaxed);
            let retry_now = raw_now.saturating_add(new_skew).max(0) as u64;
            match tokio::time::timeout(
                EDGE_TIMEOUT,
                synthesize_edge_once(endpoint, text, voice, rate, retry_now, &retry_token),
            )
            .await
            {
                Ok(Ok(res)) => Ok(res),
                Err(_) => Err(AppError::ProviderUnavailable("校时重试超时".to_string())),
                Ok(Err(EdgeAttemptError::HandshakeRejected { status_code, .. })) => {
                    Err(AppError::ProviderUnavailable(format!(
                        "{status_code} 鉴权被拒（校时重试仍失败）"
                    )))
                }
                Ok(Err(EdgeAttemptError::Other(err))) => Err(err),
            }
        }
        Ok(Err(EdgeAttemptError::HandshakeRejected {
            status_code,
            status_line,
            ..
        })) => {
            let desc = match status_code {
                429 => "429 请求限流".to_string(),
                404 => "404 接口路径不可用".to_string(),
                code if code > 0 => format!("HTTP {code} 握手失败"),
                _ => format!("握手被拒绝：{status_line}"),
            };
            Err(AppError::ProviderUnavailable(desc))
        }
        Ok(Err(EdgeAttemptError::Other(err))) => Err(err),
    }
}

enum EdgeAttemptError {
    HandshakeRejected {
        status_code: u16,
        status_line: String,
        date_header: Option<String>,
    },
    Other(AppError),
}

impl From<AppError> for EdgeAttemptError {
    fn from(value: AppError) -> Self {
        Self::Other(value)
    }
}

async fn synthesize_edge_once(
    endpoint: EdgeEndpoint,
    text: &str,
    voice: &str,
    rate: f64,
    unix_secs: u64,
    sec_ms_gec: &str,
) -> Result<TtsSynthesizeResult, EdgeAttemptError> {
    let tcp = connect_edge_tcp(endpoint.host).await?;
    let connector = edge_tls_connector()?;
    let server_name = ServerName::try_from(endpoint.host.to_string())
        .map_err(|_| AppError::Internal("无效的语音服务域名".to_string()))?;
    let mut stream = connector
        .connect(server_name, tcp)
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("TLS 握手失败：{err}")))?;

    let mut conn_bytes = [0u8; 16];
    fill_random_bytes(&mut conn_bytes)?;
    let connection_id = encode_hex_lower(&conn_bytes);
    let mut req_bytes = [0u8; 16];
    fill_random_bytes(&mut req_bytes)?;
    let request_id = encode_hex_lower(&req_bytes);
    let mut muid_bytes = [0u8; 16];
    fill_random_bytes(&mut muid_bytes)?;
    let muid = encode_hex_upper(&muid_bytes);
    let mut ws_key_raw = [0u8; 16];
    fill_random_bytes(&mut ws_key_raw)?;
    let ws_key = BASE64_STANDARD.encode(ws_key_raw);

    let path = format!(
        "{}&ConnectionId={connection_id}&Sec-MS-GEC={sec_ms_gec}&Sec-MS-GEC-Version={EDGE_SEC_MS_GEC_VERSION}",
        endpoint.path_prefix
    );
    let handshake = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n\
         Pragma: no-cache\r\n\
         Cache-Control: no-cache\r\n\
         Origin: {EDGE_ORIGIN}\r\n\
         Cookie: muid={muid};\r\n\
         User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{EDGE_CHROMIUM_MAJOR_VERSION}.0.0.0 Safari/537.36 Edg/{EDGE_CHROMIUM_MAJOR_VERSION}.0.0.0\r\n\
         Accept-Encoding: identity\r\n\
         Accept-Language: en-US,en;q=0.9\r\n\r\n",
        endpoint.host
    );
    stream
        .write_all(handshake.as_bytes())
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("发送语音握手失败：{err}")))?;
    stream
        .flush()
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("刷新语音握手失败：{err}")))?;

    let head = read_http_headers(&mut stream).await?;
    if head.status_code != 101 {
        return Err(EdgeAttemptError::HandshakeRejected {
            status_code: head.status_code,
            status_line: head.status_line,
            date_header: head.date_header,
        });
    }
    let mut read_buf = head.leftover;

    let timestamp = format_edge_timestamp(unix_secs);
    let config_msg = format!(
        "X-Timestamp:{timestamp}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n\
         {{\"context\":{{\"synthesis\":{{\"audio\":{{\"metadataoptions\":{{\"sentenceBoundaryEnabled\":\"false\",\"wordBoundaryEnabled\":\"false\"}},\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}}}}}"
    );
    write_ws_frame(&mut stream, 0x1, config_msg.as_bytes()).await?;

    let ssml = build_edge_ssml(text, voice, rate);
    let ssml_msg = format!(
        "X-RequestId:{request_id}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{timestamp}\r\nPath:ssml\r\n\r\n{ssml}"
    );
    write_ws_frame(&mut stream, 0x1, ssml_msg.as_bytes()).await?;
    stream
        .flush()
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("发送语音合成请求失败：{err}")))?;

    let mut audio = Vec::new();
    let mut frag_opcode: Option<u8> = None;
    let mut frag_buf = Vec::new();

    loop {
        let frame = read_ws_frame(&mut stream, &mut read_buf).await?;
        match frame.opcode {
            0x9 => {
                // Ping -> 回复 masked Pong
                write_ws_frame(&mut stream, 0xA, &frame.payload).await?;
                let _ = stream.flush().await;
            }
            0xA => {}
            0x8 => break,
            0x0 => {
                if frag_opcode.is_none() {
                    return Err(AppError::ProviderUnavailable("收到异常的 WebSocket 续帧".to_string()).into());
                }
                if frag_buf.len().saturating_add(frame.payload.len()) > MAX_WS_FRAME_BYTES {
                    return Err(AppError::InvalidArgument("语音响应帧过大".to_string()).into());
                }
                frag_buf.extend_from_slice(&frame.payload);
                if frame.fin {
                    let op = frag_opcode.take().unwrap_or(0x2);
                    let completed = std::mem::take(&mut frag_buf);
                    if handle_edge_message(op, &completed, &mut audio)? {
                        break;
                    }
                }
            }
            0x1 | 0x2 => {
                if frame.fin {
                    frag_opcode = None;
                    frag_buf.clear();
                    if handle_edge_message(frame.opcode, &frame.payload, &mut audio)? {
                        break;
                    }
                } else {
                    frag_opcode = Some(frame.opcode);
                    frag_buf = frame.payload;
                }
            }
            _ => {}
        }
    }

    let _ = write_ws_frame(&mut stream, 0x8, &[]).await;
    let _ = stream.flush().await;

    if audio.is_empty() {
        return Err(AppError::ProviderUnavailable("未返回有效音频".to_string()).into());
    }
    Ok(TtsSynthesizeResult {
        mime_type: "audio/mpeg".to_string(),
        audio_base64: BASE64_STANDARD.encode(&audio),
    })
}

fn handle_edge_message(opcode: u8, payload: &[u8], audio: &mut Vec<u8>) -> AppResult<bool> {
    if opcode == 0x1 {
        let text = String::from_utf8_lossy(payload);
        if text.contains("Path:turn.end") {
            return Ok(true);
        }
        return Ok(false);
    }
    if payload.len() < 2 {
        return Ok(false);
    }
    let header_len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    let body_start = 2 + header_len;
    if body_start > payload.len() {
        return Ok(false);
    }
    let header = String::from_utf8_lossy(&payload[2..body_start]);
    if header.contains("Path:audio") {
        let chunk = &payload[body_start..];
        if audio.len().saturating_add(chunk.len()) > MAX_AUDIO_BYTES {
            return Err(AppError::InvalidArgument("合成音频体积超出上限".to_string()));
        }
        audio.extend_from_slice(chunk);
    }
    Ok(false)
}

async fn connect_edge_tcp(host: &str) -> AppResult<TcpStream> {
    if let Some(proxy_addr) = resolve_http_proxy() {
        if let Ok(stream) = connect_via_http_proxy(&proxy_addr, host, EDGE_PORT).await {
            return Ok(stream);
        }
    }
    tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, EDGE_PORT)))
        .await
        .map_err(|_| AppError::ProviderUnavailable("连接超时".to_string()))?
        .map_err(|err| AppError::ProviderUnavailable(format!("连接失败：{err}")))
}

async fn connect_via_http_proxy(
    proxy_url: &str,
    target_host: &str,
    target_port: u16,
) -> AppResult<TcpStream> {
    let normalized = if proxy_url.contains("://") {
        proxy_url.to_string()
    } else {
        format!("http://{proxy_url}")
    };
    let parsed = Url::parse(&normalized)
        .map_err(|_| AppError::ProviderUnavailable("代理地址格式无效".to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::ProviderUnavailable("跳过非 HTTP 隧道代理".to_string()));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| AppError::ProviderUnavailable("代理主机为空".to_string()))?;
    let port = parsed.port_or_known_default().unwrap_or(8080);

    let mut stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| AppError::ProviderUnavailable("连接代理超时".to_string()))?
        .map_err(|err| AppError::ProviderUnavailable(format!("连接代理失败：{err}")))?;

    let mut req = format!(
        "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\nProxy-Connection: Keep-Alive\r\n"
    );
    if !parsed.username().is_empty() || parsed.password().is_some() {
        let auth = format!("{}:{}", parsed.username(), parsed.password().unwrap_or(""));
        req.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            BASE64_STANDARD.encode(auth)
        ));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("发送代理 CONNECT 失败：{err}")))?;
    stream
        .flush()
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("刷新代理请求失败：{err}")))?;

    let head = read_http_headers(&mut stream).await?;
    if head.status_code != 200 {
        return Err(AppError::ProviderUnavailable(format!(
            "代理拒绝 CONNECT 隧道：{}",
            head.status_line
        )));
    }
    Ok(stream)
}

fn resolve_http_proxy() -> Option<String> {
    for key in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    read_windows_system_proxy()
}

#[cfg(windows)]
fn read_windows_system_proxy() -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_SZ,
    };

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\0"
        .encode_utf16()
        .collect();
    let mut hkey: HKEY = std::ptr::null_mut();
    let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if opened != 0 || hkey.is_null() {
        return None;
    }

    let enable_name: Vec<u16> = "ProxyEnable\0".encode_utf16().collect();
    let mut enable_val = 0u32;
    let mut enable_size = std::mem::size_of::<u32>() as u32;
    let mut value_type = 0u32;
    let enable_ok = unsafe {
        RegQueryValueExW(
            hkey,
            enable_name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            (&mut enable_val as *mut u32).cast(),
            &mut enable_size,
        )
    };
    if enable_ok != 0 || value_type != REG_DWORD || enable_val == 0 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }

    let server_name: Vec<u16> = "ProxyServer\0".encode_utf16().collect();
    let mut byte_len = 0u32;
    let size_ok = unsafe {
        RegQueryValueExW(
            hkey,
            server_name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if size_ok != 0 || value_type != REG_SZ || byte_len == 0 || byte_len > 2048 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
    let read_ok = unsafe {
        RegQueryValueExW(
            hkey,
            server_name.as_ptr(),
            std::ptr::null(),
            &mut value_type,
            buf.as_mut_ptr().cast(),
            &mut byte_len,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if read_ok != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let raw = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    parse_wininet_proxy_server(&raw)
}

#[cfg(not(windows))]
fn read_windows_system_proxy() -> Option<String> {
    None
}

#[cfg(any(windows, test))]
fn parse_wininet_proxy_server(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    if !raw.contains('=') {
        return Some(raw.to_string());
    }
    let mut http_fallback = None;
    for part in raw.split(';') {
        let Some((scheme, addr)) = part.split_once('=') else {
            continue;
        };
        let addr = addr.trim();
        if addr.is_empty() {
            continue;
        }
        if scheme.trim().eq_ignore_ascii_case("https") {
            return Some(addr.to_string());
        }
        if scheme.trim().eq_ignore_ascii_case("http") && http_fallback.is_none() {
            http_fallback = Some(addr.to_string());
        }
    }
    http_fallback
}

fn edge_tls_connector() -> AppResult<TlsConnector> {
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    let cfg = CONFIG.get_or_init(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();

        #[cfg(target_os = "windows")]
        {
            let mut roots = rustls::RootCertStore::empty();
            let native = rustls_native_certs::load_native_certs();
            for cert in native.certs {
                let _ = roots.add(cert);
            }
            if roots.is_empty() {
                return Err("未加载到可用的系统受信任根证书".to_string());
            }
            let client_cfg = rustls::ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth();
            Ok(Arc::new(client_cfg))
        }

        #[cfg(not(target_os = "windows"))]
        {
            use rustls_platform_verifier::ConfigVerifierExt;
            let client_cfg = rustls::ClientConfig::with_platform_verifier()
                .map_err(|err| format!("初始化系统受信任根证书校验器失败：{err}"))?;
            Ok(Arc::new(client_cfg))
        }
    });
    match cfg {
        Ok(arc) => Ok(TlsConnector::from(Arc::clone(arc))),
        Err(msg) => Err(AppError::ProviderUnavailable(msg.clone())),
    }
}

fn custom_http_client(loopback: bool) -> AppResult<&'static Client> {
    static LOCAL: OnceLock<Result<Client, String>> = OnceLock::new();
    static REMOTE: OnceLock<Result<Client, String>> = OnceLock::new();
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cell = if loopback {
        LOCAL.get_or_init(|| {
            Client::builder()
                .no_proxy()
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(CUSTOM_TIMEOUT)
                .build()
                .map_err(|e| format!("初始化本地 TTS HTTP 客户端失败：{e}"))
        })
    } else {
        REMOTE.get_or_init(|| {
            Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(CUSTOM_TIMEOUT)
                .build()
                .or_else(|err| {
                    startup_log::log_warn(
                        "tts.remote_client",
                        &format!("按系统代理初始化自定义 TTS 客户端失败，回退直连：{err}"),
                    );
                    Client::builder()
                        .no_proxy()
                        .connect_timeout(CONNECT_TIMEOUT)
                        .timeout(CUSTOM_TIMEOUT)
                        .build()
                })
                .map_err(|e| format!("初始化远端 TTS HTTP 客户端失败：{e}"))
        })
    };
    cell.as_ref()
        .map_err(|msg| AppError::ProviderUnavailable(msg.clone()))
}

struct WsFrame {
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
}

struct HttpHeadersHead {
    status_code: u16,
    status_line: String,
    date_header: Option<String>,
    leftover: Vec<u8>,
}

async fn read_http_headers<S: AsyncRead + Unpin>(stream: &mut S) -> AppResult<HttpHeadersHead> {
    let mut buf = Vec::with_capacity(1024);
    let mut temp = [0u8; 1024];
    loop {
        let n = stream
            .read(&mut temp)
            .await
            .map_err(|err| AppError::ProviderUnavailable(format!("读取握手响应失败：{err}")))?;
        if n == 0 {
            return Err(AppError::ProviderUnavailable("远端提前关闭了连接".to_string()));
        }
        buf.extend_from_slice(&temp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let header_text = String::from_utf8_lossy(&buf[..pos]);
            let mut lines = header_text.lines();
            let status_line = lines.next().unwrap_or("").trim().to_string();
            let status_code = status_line
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse::<u16>().ok())
                .unwrap_or(0);
            let mut date_header = None;
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("date") {
                        date_header = Some(v.trim().to_string());
                        break;
                    }
                }
            }
            let leftover = buf[pos + 4..].to_vec();
            return Ok(HttpHeadersHead {
                status_code,
                status_line,
                date_header,
                leftover,
            });
        }
        if buf.len() > MAX_WS_HEADER_BYTES {
            return Err(AppError::ProviderUnavailable("HTTP 握手响应头过长".to_string()));
        }
    }
}

async fn read_exact_buffered<S: AsyncRead + Unpin>(
    stream: &mut S,
    buf: &mut Vec<u8>,
    count: usize,
) -> AppResult<Vec<u8>> {
    while buf.len() < count {
        let mut temp = [0u8; 4096];
        let n = stream
            .read(&mut temp)
            .await
            .map_err(|err| AppError::ProviderUnavailable(format!("读取语音数据帧失败：{err}")))?;
        if n == 0 {
            return Err(AppError::ProviderUnavailable("语音连接意外断开".to_string()));
        }
        buf.extend_from_slice(&temp[..n]);
    }
    let remainder = buf.split_off(count);
    Ok(std::mem::replace(buf, remainder))
}

async fn read_ws_frame<S: AsyncRead + Unpin>(
    stream: &mut S,
    buf: &mut Vec<u8>,
) -> AppResult<WsFrame> {
    let head = read_exact_buffered(stream, buf, 2).await?;
    let fin = (head[0] & 0x80) != 0;
    let opcode = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    let mut len = u64::from(head[1] & 0x7F);
    if len == 126 {
        let ext = read_exact_buffered(stream, buf, 2).await?;
        len = u64::from(u16::from_be_bytes([ext[0], ext[1]]));
    } else if len == 127 {
        let ext = read_exact_buffered(stream, buf, 8).await?;
        len = u64::from_be_bytes([
            ext[0], ext[1], ext[2], ext[3], ext[4], ext[5], ext[6], ext[7],
        ]);
    }
    if len as usize > MAX_WS_FRAME_BYTES {
        return Err(AppError::InvalidArgument("WebSocket 语音帧超出上限".to_string()));
    }
    let mask = if masked {
        let m = read_exact_buffered(stream, buf, 4).await?;
        Some([m[0], m[1], m[2], m[3]])
    } else {
        None
    };
    let mut payload = read_exact_buffered(stream, buf, len as usize).await?;
    if let Some(m) = mask {
        for (i, byte) in payload.iter_mut().enumerate() {
            *byte ^= m[i % 4];
        }
    }
    Ok(WsFrame {
        fin,
        opcode,
        payload,
    })
}

async fn write_ws_frame<S: AsyncWrite + Unpin>(
    stream: &mut S,
    opcode: u8,
    payload: &[u8],
) -> AppResult<()> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= u16::MAX as usize {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0u8; 4];
    fill_random_bytes(&mut mask)?;
    frame.extend_from_slice(&mask);
    for (i, byte) in payload.iter().enumerate() {
        frame.push(*byte ^ mask[i % 4]);
    }
    stream
        .write_all(&frame)
        .await
        .map_err(|err| AppError::ProviderUnavailable(format!("发送 WebSocket 帧失败：{err}")))
}

fn fill_random_bytes(dest: &mut [u8]) -> AppResult<()> {
    getrandom::fill(dest).map_err(|err| AppError::Internal(format!("生成随机数失败：{err}")))
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn encode_hex_upper(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02X}");
    }
    out
}

fn is_loopback_url(url: &Url) -> bool {
    match url.host_str() {
        Some(host) => {
            host.eq_ignore_ascii_case("localhost")
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]"
        }
        None => false,
    }
}

fn sniff_audio_mime(bytes: &[u8], header_mime: Option<&str>) -> &'static str {
    if let Some(mime) = header_mime {
        match mime {
            "audio/mpeg" | "audio/mp3" => return "audio/mpeg",
            "audio/wav" | "audio/x-wav" | "audio/wave" => return "audio/wav",
            "audio/ogg" | "application/ogg" => return "audio/ogg",
            "audio/flac" | "audio/x-flac" => return "audio/flac",
            "audio/aac" => return "audio/aac",
            "audio/mp4" | "audio/x-m4a" => return "audio/mp4",
            "audio/webm" => return "audio/webm",
            _ => {}
        }
    }
    if bytes.starts_with(b"RIFF") && bytes.len() >= 12 && &bytes[8..12] == b"WAVE" {
        return "audio/wav";
    }
    if bytes.starts_with(b"OggS") {
        return "audio/ogg";
    }
    if bytes.starts_with(b"fLaC") {
        return "audio/flac";
    }
    "audio/mpeg"
}
