use crate::error::{AppError, AppResult};
use chardetng::EncodingDetector;
use encoding_rs::{DecoderResult, Encoding, GB18030, UTF_16BE, UTF_16LE, UTF_8};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const SAMPLE_BYTES: usize = 128 * 1024;
const STREAM_BUF_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct DetectedEncoding {
    pub encoding: &'static Encoding,
    pub bom_len: usize,
    /// 无 BOM 且前 128KB 合法 UTF-8，若后续流出现非法字节则自动重探测
    pub optimistic_utf8: bool,
}

/// 裁剪采样缓冲区末尾最多 3 个可能被截断的 UTF-8 多字节尾片
fn trim_incomplete_utf8_tail(bytes: &[u8]) -> &[u8] {
    let len = bytes.len();
    if len == 0 {
        return bytes;
    }
    let check_start = len.saturating_sub(3);
    for i in (check_start..len).rev() {
        let b = bytes[i];
        if b < 0x80 {
            return bytes;
        }
        if (b & 0xC0) != 0x80 {
            let expected_len = if (b & 0xE0) == 0xC0 {
                2
            } else if (b & 0xF0) == 0xE0 {
                3
            } else if (b & 0xF8) == 0xF0 {
                4
            } else {
                return bytes;
            };
            if len - i < expected_len {
                return &bytes[..i];
            }
            return bytes;
        }
    }
    bytes
}

fn guess_non_utf8_encoding(sample: &[u8]) -> &'static Encoding {
    let mut detector = EncodingDetector::new();
    detector.feed(sample, sample.len() < SAMPLE_BYTES);
    let guessed = detector.guess(None, true);
    if guessed == encoding_rs::GBK || guessed == UTF_8 {
        GB18030
    } else {
        guessed
    }
}

pub fn detect_bytes_encoding(sample: &[u8], is_eof: bool) -> DetectedEncoding {
    if let Some((enc, bom_len)) = Encoding::for_bom(sample) {
        return DetectedEncoding {
            encoding: enc,
            bom_len,
            optimistic_utf8: false,
        };
    }

    // 针对无 BOM 的极短/常见 UTF-16 简单空字节启发式
    if sample.len() >= 4 {
        let sample_slice = &sample[..sample.len().min(4096)];
        let even_zeros = sample_slice.iter().step_by(2).filter(|&&b| b == 0).count();
        let odd_zeros = sample_slice
            .iter()
            .skip(1)
            .step_by(2)
            .filter(|&&b| b == 0)
            .count();
        let pairs = sample_slice.len() / 2;
        if pairs > 0 {
            if odd_zeros * 4 >= pairs && even_zeros * 10 < pairs {
                return DetectedEncoding {
                    encoding: UTF_16LE,
                    bom_len: 0,
                    optimistic_utf8: false,
                };
            }
            if even_zeros * 4 >= pairs && odd_zeros * 10 < pairs {
                return DetectedEncoding {
                    encoding: UTF_16BE,
                    bom_len: 0,
                    optimistic_utf8: false,
                };
            }
        }
    }

    let utf8_check = if is_eof {
        sample
    } else {
        trim_incomplete_utf8_tail(sample)
    };
    if std::str::from_utf8(utf8_check).is_ok() {
        return DetectedEncoding {
            encoding: UTF_8,
            bom_len: 0,
            optimistic_utf8: !is_eof,
        };
    }

    let mut detector = EncodingDetector::new();
    detector.feed(sample, is_eof);
    let guessed = detector.guess(None, true);
    let encoding = if guessed == encoding_rs::GBK {
        GB18030
    } else {
        guessed
    };
    DetectedEncoding {
        encoding,
        bom_len: 0,
        optimistic_utf8: false,
    }
}

pub fn detect_file_encoding(file: &mut File) -> AppResult<DetectedEncoding> {
    file.seek(SeekFrom::Start(0))?;
    let mut sample = Vec::with_capacity(SAMPLE_BYTES);
    let mut chunk = [0u8; 16 * 1024];
    let mut reached_eof = false;
    while sample.len() < SAMPLE_BYTES {
        let to_read = (SAMPLE_BYTES - sample.len()).min(chunk.len());
        let n = file.read(&mut chunk[..to_read])?;
        if n == 0 {
            reached_eof = true;
            break;
        }
        sample.extend_from_slice(&chunk[..n]);
    }
    Ok(detect_bytes_encoding(&sample, reached_eof))
}

/// 流式按行解码 TXT 文件：`Some(line)` 推送解码行；若乐观 UTF-8 在后半段遇到非法序列，先推送 `None` 通知重置输出再重跑
pub fn stream_decode_lines<FEvent>(
    file: &mut File,
    mut on_event: FEvent,
) -> AppResult<&'static Encoding>
where
    FEvent: FnMut(Option<&str>) -> AppResult<()>,
{
    let detected = detect_file_encoding(file)?;
    if detected.optimistic_utf8 {
        let outcome = run_decode_pass(file, UTF_8, 0, true, &mut |line| on_event(Some(line)))?;
        match outcome {
            PassOutcome::Completed => return Ok(UTF_8),
            PassOutcome::FallbackSample(bad_sample) => {
                on_event(None)?;
                let fallback_enc = guess_non_utf8_encoding(&bad_sample);
                run_decode_pass(file, fallback_enc, 0, false, &mut |line| {
                    on_event(Some(line))
                })?;
                return Ok(fallback_enc);
            }
        }
    }

    run_decode_pass(
        file,
        detected.encoding,
        detected.bom_len as u64,
        false,
        &mut |line| on_event(Some(line)),
    )?;
    Ok(detected.encoding)
}

enum PassOutcome {
    Completed,
    FallbackSample(Vec<u8>),
}

fn run_decode_pass<FLine>(
    file: &mut File,
    encoding: &'static Encoding,
    start_offset: u64,
    strict_utf8: bool,
    on_line: &mut FLine,
) -> AppResult<PassOutcome>
where
    FLine: FnMut(&str) -> AppResult<()>,
{
    file.seek(SeekFrom::Start(start_offset))?;
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut raw_buf = vec![0u8; STREAM_BUF_BYTES];
    let mut decoded_buf = String::with_capacity(STREAM_BUF_BYTES * 2);
    let mut pending_line = String::new();

    loop {
        let bytes_read = file.read(&mut raw_buf)?;
        let is_last = bytes_read == 0;
        let slice = &raw_buf[..bytes_read];
        let mut consumed = 0usize;

        loop {
            decoded_buf.clear();
            let input = &slice[consumed..];
            let (result, read) = if strict_utf8 {
                match decoder.decode_to_string_without_replacement(input, &mut decoded_buf, is_last)
                {
                    (DecoderResult::InputEmpty, r) => (CoderState::InputEmpty, r),
                    (DecoderResult::OutputFull, r) => (CoderState::OutputFull, r),
                    (DecoderResult::Malformed(_, _), _) => {
                        let sample_end = bytes_read.min(consumed + SAMPLE_BYTES);
                        return Ok(PassOutcome::FallbackSample(
                            raw_buf[consumed..sample_end].to_vec(),
                        ));
                    }
                }
            } else {
                let (res, r, _) = decoder.decode_to_string(input, &mut decoded_buf, is_last);
                match res {
                    encoding_rs::CoderResult::InputEmpty => (CoderState::InputEmpty, r),
                    encoding_rs::CoderResult::OutputFull => (CoderState::OutputFull, r),
                }
            };

            consumed += read;
            if !decoded_buf.is_empty() {
                emit_lines(&decoded_buf, &mut pending_line, on_line)?;
            }

            match result {
                CoderState::InputEmpty => break,
                CoderState::OutputFull => {
                    if decoded_buf.capacity() < STREAM_BUF_BYTES * 4 && read == 0 {
                        decoded_buf.reserve(STREAM_BUF_BYTES);
                    }
                }
            }
        }

        if is_last {
            break;
        }
    }

    if !pending_line.is_empty() {
        on_line(&pending_line)?;
    }

    Ok(PassOutcome::Completed)
}

enum CoderState {
    InputEmpty,
    OutputFull,
}

fn emit_lines<FLine>(
    chunk: &str,
    pending_line: &mut String,
    on_line: &mut FLine,
) -> AppResult<()>
where
    FLine: FnMut(&str) -> AppResult<()>,
{
    let mut start = 0usize;
    let bytes = chunk.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' || b == b'\r' {
            if let Some(seg) = chunk.get(start..i) {
                pending_line.push_str(seg);
            }
            on_line(pending_line)?;
            pending_line.clear();
            if b == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    if let Some(tail) = chunk.get(start..) {
        if !tail.is_empty() {
            pending_line.push_str(tail);
        }
    }
    Ok(())
}

/// 流式计算文件完整 SHA-256（小写 hex）与字节长度
pub fn compute_file_sha256(path: &Path) -> AppResult<(String, i64)> {
    let mut file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::NotFound(format!("文件不存在：{}", path.display()))
        } else {
            AppError::Io(e)
        }
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; STREAM_BUF_BYTES];
    let mut total: u64 = 0;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok((hex, total as i64))
}
