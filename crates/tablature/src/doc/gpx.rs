//! Guitar Pro 6's `.gpx`: a little file system ("BCFS"), usually
//! compressed ("BCFZ"), holding the score as GPIF (`score.gpif`).

use crate::song::{err, Result};

struct Bits<'a> {
    d: &'a [u8],
    /// Bit position from the start.
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.d.get(self.pos / 8)?;
        let b = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        Some(b as u32)
    }
    /// `n` bits, the first the highest.
    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }
    /// `n` bits, the first the lowest.
    fn bits_rev(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for i in 0..n {
            v |= self.bit()? << i;
        }
        Some(v)
    }
}

/// Undoes BCFZ's compression (the bytes after "BCFZ").
fn decompress(d: &[u8]) -> Result<Vec<u8>> {
    if d.len() < 4 {
        return err("the Guitar Pro 6 file ends early");
    }
    let expected = i32::from_le_bytes(d[..4].try_into().unwrap()).clamp(0, 256 << 20) as usize;
    let mut out: Vec<u8> = Vec::with_capacity(expected);
    let mut b = Bits { d: &d[4..], pos: 0 };
    while out.len() < expected {
        let Some(flag) = b.bit() else { break };
        if flag == 1 {
            let Some(word) = b.bits(4) else { break };
            let (Some(offset), Some(size)) = (b.bits_rev(word), b.bits_rev(word)) else {
                break;
            };
            let offset = offset as usize;
            if offset == 0 || offset > out.len() {
                return err("the Guitar Pro 6 file is damaged");
            }
            let from = out.len() - offset;
            let n = offset.min(size as usize);
            for i in 0..n {
                let c = out[from + i];
                out.push(c);
            }
        } else {
            let Some(size) = b.bits_rev(2) else { break };
            for _ in 0..size {
                match b.bits(8) {
                    Some(c) => out.push(c as u8),
                    None => break,
                }
            }
        }
    }
    Ok(out)
}

fn int(d: &[u8], at: usize) -> usize {
    d.get(at..at + 4).map_or(0, |b| {
        i32::from_le_bytes(b.try_into().unwrap()).max(0) as usize
    })
}

/// The files in a BCFS file system (the bytes after "BCFS").
fn files(d: &[u8]) -> Vec<(String, Vec<u8>)> {
    const SECTOR: usize = 0x1000;
    let mut out = Vec::new();
    let mut at = SECTOR;
    while at + SECTOR <= d.len() {
        if int(d, at) == 2 {
            let name: String = d[at + 4..(at + 4 + 127).min(d.len())]
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| c as char)
                .collect();
            let size = int(d, at + 0x8C);
            let mut data = Vec::new();
            let mut k = 0;
            loop {
                let sector = int(d, at + 0x94 + 4 * k);
                k += 1;
                if sector == 0 || k > 4000 {
                    break;
                }
                let o = sector * SECTOR;
                if o >= d.len() {
                    break;
                }
                data.extend_from_slice(&d[o..(o + SECTOR).min(d.len())]);
            }
            data.truncate(size);
            out.push((name, data));
        }
        at += SECTOR;
    }
    out
}

/// The GPIF score in a Guitar Pro 6 file.
pub fn score(data: &[u8]) -> Result<Vec<u8>> {
    let fs = match data.get(..4) {
        Some(b"BCFZ") => {
            let d = decompress(&data[4..])?;
            match d.get(..4) {
                Some(b"BCFS") => d[4..].to_vec(),
                _ => d,
            }
        }
        Some(b"BCFS") => data[4..].to_vec(),
        _ => return err("not a Guitar Pro 6 file"),
    };
    files(&fs)
        .into_iter()
        .find(|(n, _)| n == "score.gpif")
        .map(|(_, d)| d)
        .map_or_else(|| err("no score in the Guitar Pro 6 file"), Ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_file_system() {
        let mut fs = vec![0u8; 0x1000 * 3];
        let at = 0x1000;
        fs[at..at + 4].copy_from_slice(&2i32.to_le_bytes());
        fs[at + 4..at + 14].copy_from_slice(b"score.gpif");
        fs[at + 0x8C..at + 0x90].copy_from_slice(&5i32.to_le_bytes());
        fs[at + 0x94..at + 0x98].copy_from_slice(&2i32.to_le_bytes());
        fs[0x2000..0x2005].copy_from_slice(b"<GPIF");
        let mut file = b"BCFS".to_vec();
        file.extend(fs);
        assert_eq!(score(&file).unwrap(), b"<GPIF");
    }

    #[test]
    fn decompresses() {
        // "abab": two literal bytes (flag 0, size 2), then a copy of
        // offset 2, size 2 with 2-bit words.
        let mut bits = String::new();
        bits.push('0');
        bits.push_str("01"); // size 2, low bit first
        bits.push_str(&format!("{:08b}", b'a'));
        bits.push_str(&format!("{:08b}", b'b'));
        bits.push('1');
        bits.push_str("0010"); // word size 2
        bits.push_str("01"); // offset 2
        bits.push_str("01"); // size 2
        while !bits.len().is_multiple_of(8) {
            bits.push('0');
        }
        let mut data = 4i32.to_le_bytes().to_vec();
        for chunk in bits.as_bytes().chunks(8) {
            data.push(u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 2).unwrap());
        }
        assert_eq!(decompress(&data).unwrap(), b"abab");
    }
}
