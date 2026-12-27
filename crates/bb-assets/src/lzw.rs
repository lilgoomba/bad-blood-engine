//! Origin Systems variable-width LSB-first LZW decompressor (9..12 bits).
//!
//! Used by Bad Blood's .C?? data archives and .SHP sprite/screen files.
//! Stream layout:
//! - Bytes 0..4: 32-bit little-endian uncompressed output size.
//! - Bytes 4..: LSB-first packed LZW codes starting at 9 bits:
//!   - 0x000..=0x0FF: literal byte
//!   - 0x100: clear dictionary and reset code width to 9 bits
//!   - 0x101: end-of-stream marker
//!   - 0x102..=0xFFF: dictionary entries (code width grows to 10, 11, 12 bits)

use crate::{AssetError, Result};

const CLEAR_CODE: u16 = 0x100;
const EOF_CODE: u16 = 0x101;
const FIRST_DICT_CODE: u16 = 0x102;
const MAX_DICT_ENTRIES: usize = 4096;

/// Decompresses an Origin Systems LZW stream (4-byte LE uncompressed length + bitstream).
pub fn decompress(input: &[u8]) -> Result<Vec<u8>> {
    if input.len() < 4 {
        return Err(AssetError::Lzw("input shorter than 4-byte length header".into()));
    }
    let expected_len = u32::from_le_bytes([input[0], input[1], input[2], input[3]]) as usize;
    if expected_len == 0 {
        return Ok(Vec::new());
    }
    if expected_len > 16 * 1024 * 1024 {
        return Err(AssetError::Lzw(format!("uncompressed size {expected_len} exceeds 16 MiB sanity limit")));
    }

    let mut out = Vec::with_capacity(expected_len);
    let mut bit_pos: usize = 32;
    let mut code_size: u8 = 9;
    let mut next_code: u16 = FIRST_DICT_CODE;
    let mut max_code: u16 = (1 << code_size) - 1;

    let mut prefix = vec![0u16; MAX_DICT_ENTRIES];
    let mut suffix = vec![0u8; MAX_DICT_ENTRIES];
    let mut stack = Vec::with_capacity(MAX_DICT_ENTRIES);

    let mut prev_code: Option<u16> = None;
    let mut prev_first_byte: u8 = 0;

    while out.len() < expected_len {
        let code = read_bits(input, &mut bit_pos, code_size);
        if code == EOF_CODE {
            break;
        }
        if code == CLEAR_CODE {
            code_size = 9;
            next_code = FIRST_DICT_CODE;
            max_code = (1 << code_size) - 1;
            prev_code = None;
            continue;
        }

        stack.clear();
        let first_byte = if code < 0x100 {
            stack.push(code as u8);
            code as u8
        } else if code < next_code {
            let mut c = code;
            while c >= FIRST_DICT_CODE {
                stack.push(suffix[c as usize]);
                c = prefix[c as usize];
            }
            stack.push(c as u8);
            c as u8
        } else if code == next_code {
            let Some(p) = prev_code else {
                return Err(AssetError::Lzw(format!("KwKwK code {code:#x} with no previous code")));
            };
            stack.push(prev_first_byte);
            let mut c = p;
            while c >= FIRST_DICT_CODE {
                stack.push(suffix[c as usize]);
                c = prefix[c as usize];
            }
            stack.push(c as u8);
            c as u8
        } else {
            return Err(AssetError::Lzw(format!("invalid LZW code {code:#x} (next_code={next_code:#x})")));
        };

        for &b in stack.iter().rev() {
            if out.len() < expected_len {
                out.push(b);
            }
        }

        if let Some(p) = prev_code {
            if (next_code as usize) < MAX_DICT_ENTRIES {
                prefix[next_code as usize] = p;
                suffix[next_code as usize] = first_byte;
                next_code += 1;
                if next_code > max_code && code_size < 12 {
                    code_size += 1;
                    max_code = (1 << code_size) - 1;
                }
            }
        }
        prev_code = Some(code);
        prev_first_byte = first_byte;
    }

    if out.len() != expected_len {
        return Err(AssetError::Lzw(format!("decoded {} bytes, header promised {}", out.len(), expected_len)));
    }
    Ok(out)
}

#[inline]
fn read_bits(data: &[u8], bit_pos: &mut usize, count: u8) -> u16 {
    let byte_idx = *bit_pos >> 3;
    let bit_off = *bit_pos & 7;
    if byte_idx >= data.len() {
        return EOF_CODE;
    }
    let mut word: u32 = data[byte_idx] as u32;
    if byte_idx + 1 < data.len() {
        word |= (data[byte_idx + 1] as u32) << 8;
    }
    if byte_idx + 2 < data.len() {
        word |= (data[byte_idx + 2] as u32) << 16;
    }
    *bit_pos += count as usize;
    ((word >> bit_off) & ((1u32 << count) - 1)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack_9bit_codes(uncomp_len: u32, codes: &[u16]) -> Vec<u8> {
        let mut out = uncomp_len.to_le_bytes().to_vec();
        let mut acc: u32 = 0;
        let mut bits: u8 = 0;
        for &c in codes {
            acc |= (c as u32) << bits;
            bits += 9;
            while bits >= 8 {
                out.push((acc & 0xFF) as u8);
                acc >>= 8;
                bits -= 8;
            }
        }
        if bits > 0 {
            out.push((acc & 0xFF) as u8);
        }
        out
    }

    #[test]
    fn decodes_literals_and_kwkwk() {
        let stream = pack_9bit_codes(7, &[CLEAR_CODE, b'A' as u16, b'B' as u16, 0x102, 0x104, EOF_CODE]);
        let decoded = decompress(&stream).expect("valid LZW stream");
        assert_eq!(decoded, b"ABABABA");
    }

    #[test]
    fn rejects_short_header() {
        assert!(decompress(&[1, 2]).is_err());
    }
}
