//! Compact PNG for screenshots over USB.
//!
//! The VM's own encoder stores zlib blocks uncompressed (4.5 MB
//! for a 720x1560 frame). Here: RGB, filter Up/Sub chosen per row,
//! and a small LZ77 (hash chains) with fixed Huffman codes. UI
//! frames (flat colours, repeated rows) shrink 20-60x, and the
//! encoder runs on the bridge thread, never on the UI loop.

pub fn encode_rgb(width: usize, height: usize, argb: &[u32]) -> Vec<u8> {
    assert_eq!(argb.len(), width * height);
    let stride = width * 3;
    let mut raw = Vec::with_capacity((stride + 1) * height);
    let mut prev = vec![0u8; stride];
    let mut row = vec![0u8; stride];
    let mut sub = vec![0u8; stride];
    let mut up = vec![0u8; stride];
    for y in 0..height {
        for x in 0..width {
            let p = argb[y * width + x];
            row[x * 3] = (p >> 16) as u8;
            row[x * 3 + 1] = (p >> 8) as u8;
            row[x * 3 + 2] = p as u8;
        }
        for i in 0..stride {
            let left = if i >= 3 { row[i - 3] } else { 0 };
            sub[i] = row[i].wrapping_sub(left);
            up[i] = row[i].wrapping_sub(prev[i]);
        }
        // Heuristic: smallest sum of absolute (signed) residues.
        let cost = |v: &[u8]| v.iter().map(|&b| (b as i8).unsigned_abs() as u64).sum::<u64>();
        let (filter, data) = if y > 0 && cost(&up) <= cost(&sub) { (2u8, &up) } else { (1u8, &sub) };
        raw.push(filter);
        raw.extend_from_slice(data);
        std::mem::swap(&mut prev, &mut row);
    }
    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib(&raw));
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (n, slot) in t.iter_mut().enumerate() {
            let mut c = n as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        t
    });
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    c ^ 0xffff_ffff
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for block in data.chunks(5552) {
        for &x in block {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    /// Append `len` bits of `value`, LSB first (deflate order).
    fn put(&mut self, value: u32, len: u32) {
        self.acc |= (value as u64) << self.n;
        self.n += len;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }

    /// Huffman codes go MSB first: reverse before `put`.
    fn put_code(&mut self, code: u32, len: u32) {
        self.put(code.reverse_bits() >> (32 - len), len);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

fn put_literal(bits: &mut Bits, sym: u32) {
    // Fixed Huffman literal/length codes (RFC 1951 3.2.6).
    match sym {
        0..=143 => bits.put_code(0x30 + sym, 8),
        144..=255 => bits.put_code(0x190 + sym - 144, 9),
        256..=279 => bits.put_code(sym - 256, 7),
        _ => bits.put_code(0xc0 + sym - 280, 8),
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn put_match(bits: &mut Bits, len: usize, dist: usize) {
    let li = LEN_BASE.iter().rposition(|&b| b as usize <= len).unwrap();
    put_literal(bits, 257 + li as u32);
    if LEN_EXTRA[li] > 0 {
        bits.put((len - LEN_BASE[li] as usize) as u32, LEN_EXTRA[li] as u32);
    }
    let di = DIST_BASE.iter().rposition(|&b| b as usize <= dist).unwrap();
    bits.put_code(di as u32, 5);
    if DIST_EXTRA[di] > 0 {
        bits.put((dist - DIST_BASE[di] as usize) as u32, DIST_EXTRA[di] as u32);
    }
}

/// zlib stream: one fixed-Huffman deflate block, LZ77 window 32 KB.
pub fn zlib(data: &[u8]) -> Vec<u8> {
    const WINDOW: usize = 32 * 1024;
    const HASH_BITS: u32 = 15;
    const MAX_CHAIN: usize = 24;
    let mut bits = Bits { out: vec![0x78, 0x01], acc: 0, n: 0 };
    bits.put(1, 1); // BFINAL
    bits.put(1, 2); // BTYPE = fixed Huffman
    let mut head = vec![usize::MAX; 1 << HASH_BITS];
    let mut chain = vec![usize::MAX; WINDOW];
    let hash = |i: usize| -> usize {
        let v = (data[i] as u32) | (data[i + 1] as u32) << 8 | (data[i + 2] as u32) << 16;
        (v.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize
    };
    let insert = |i: usize, head: &mut Vec<usize>, chain: &mut Vec<usize>| {
        if i + 2 < data.len() {
            let h = hash(i);
            chain[i % WINDOW] = head[h];
            head[h] = i;
        }
    };
    let mut i = 0;
    while i < data.len() {
        let mut best_len = 0;
        let mut best_dist = 0;
        if i + 2 < data.len() {
            let max_len = (data.len() - i).min(258);
            let mut cand = head[hash(i)];
            let mut steps = 0;
            while cand != usize::MAX && i - cand <= WINDOW && steps < MAX_CHAIN {
                let mut l = 0;
                while l < max_len && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - cand;
                    if l == max_len {
                        break;
                    }
                }
                let next = chain[cand % WINDOW];
                if next == usize::MAX || next >= cand {
                    break;
                }
                cand = next;
                steps += 1;
            }
        }
        if best_len >= 3 {
            put_match(&mut bits, best_len, best_dist);
            // Long runs: index only the first bytes, enough for
            // the flat areas a UI frame is made of.
            for k in i..i + best_len.min(16) {
                insert(k, &mut head, &mut chain);
            }
            i += best_len;
        } else {
            put_literal(&mut bits, data[i] as u32);
            insert(i, &mut head, &mut chain);
            i += 1;
        }
    }
    put_literal(&mut bits, 256);
    let mut out = bits.finish();
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal inflate for fixed-Huffman blocks, to check the
    /// encoder without a decoder dependency.
    fn inflate_fixed(z: &[u8]) -> Vec<u8> {
        let d = &z[2..z.len() - 4];
        let mut pos = 0usize;
        let bit = |pos: &mut usize| -> u32 {
            let b = (d[*pos / 8] >> (*pos % 8)) & 1;
            *pos += 1;
            b as u32
        };
        let bits = |pos: &mut usize, n: u32| -> u32 {
            let mut v = 0;
            for k in 0..n {
                v |= bit(pos) << k;
            }
            v
        };
        let code = |pos: &mut usize, n: u32| -> u32 {
            let mut v = 0;
            for _ in 0..n {
                v = (v << 1) | bit(pos);
            }
            v
        };
        assert_eq!(bits(&mut pos, 3), 0b011);
        let mut out: Vec<u8> = Vec::new();
        loop {
            let mut c = code(&mut pos, 7);
            let sym = if c <= 0x17 {
                c + 256
            } else {
                c = (c << 1) | bit(&mut pos);
                if (0x30..=0xbf).contains(&c) {
                    c - 0x30
                } else if (0xc0..=0xc7).contains(&c) {
                    c - 0xc0 + 280
                } else {
                    c = (c << 1) | bit(&mut pos);
                    c - 0x190 + 144
                }
            };
            if sym < 256 {
                out.push(sym as u8);
            } else if sym == 256 {
                break;
            } else {
                let li = (sym - 257) as usize;
                let len = LEN_BASE[li] as usize + bits(&mut pos, LEN_EXTRA[li] as u32) as usize;
                let di = code(&mut pos, 5) as usize;
                let dist = DIST_BASE[di] as usize + bits(&mut pos, DIST_EXTRA[di] as u32) as usize;
                for _ in 0..len {
                    out.push(out[out.len() - dist]);
                }
            }
        }
        assert_eq!(u32::from_be_bytes(z[z.len() - 4..].try_into().unwrap()), adler32(&out));
        out
    }

    #[test]
    fn zlib_roundtrip() {
        let mut data = Vec::new();
        for i in 0..70_000u32 {
            data.push(if i % 1000 < 600 { 7 } else { (i * 31 % 251) as u8 });
        }
        let z = zlib(&data);
        assert!(z.len() < data.len() / 2);
        assert_eq!(inflate_fixed(&z), data);
        assert_eq!(inflate_fixed(&zlib(b"ab")), b"ab");
        assert_eq!(inflate_fixed(&zlib(b"")), b"");
    }

    #[test]
    fn png_is_small_for_flat_ui() {
        let (w, h) = (720, 1560);
        let px: Vec<u32> = (0..w * h).map(|i| if (i / w) % 200 < 100 { 0xff20_3040 } else { 0xffff_ffff }).collect();
        let png = encode_rgb(w, h, &px);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.len() < 100_000, "{}", png.len());
    }
}
