//! A small PNG reader and writer for texture packs, so no extra crate is needed.
//! Pixels are `0xAARRGGBB`.

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
const MAX_PIXELS: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, &b| {
        (0..8).fold(crc ^ u32::from(b), |c, _| if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 })
    })
}

/// Encodes RGBA without compression.
pub fn encode(image: &Image) -> Vec<u8> {
    let mut raw = Vec::with_capacity(image.h * (1 + image.w * 4));
    for row in image.px.chunks_exact(image.w) {
        raw.push(0);
        for p in row {
            raw.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks = raw.chunks(65535).count();
    for (i, block) in raw.chunks(65535).enumerate() {
        z.push(u8::from(i + 1 == blocks));
        z.extend_from_slice(&(block.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &v| {
        let a = (a + u32::from(v)) % 65521;
        (a, (a + b) % 65521)
    });
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut out = SIGNATURE.to_vec();
    let mut chunk = |tag: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    };
    let mut header = Vec::new();
    header.extend_from_slice(&(image.w as u32).to_be_bytes());
    header.extend_from_slice(&(image.h as u32).to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    hold: u32,
    count: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32, String> {
        while self.count < n {
            let byte = *self.data.get(self.at).ok_or("compressed data ends early")?;
            self.at += 1;
            self.hold |= u32::from(byte) << self.count;
            self.count += 8;
        }
        let value = self.hold & ((1 << n) - 1);
        self.hold >>= n;
        self.count -= n;
        Ok(value)
    }
}

/// Canonical Huffman code: how many codes have each length, and symbols in code order.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Self {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[usize::from(l)] += 1;
        }
        counts[0] = 0;
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[usize::from(s)] != 0).collect();
        symbols.sort_by_key(|&s| lengths[usize::from(s)]);
        Self { counts, symbols }
    }

    fn read(&self, bits: &mut Bits) -> Result<usize, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for length in 1..16 {
            code |= bits.take(1)? as i32;
            let count = i32::from(self.counts[length]);
            if code - first < count {
                return self.symbols.get((index + code - first) as usize).map(|&s| usize::from(s))
                    .ok_or("bad Huffman code".into());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("bad Huffman code".into())
    }
}

pub(crate) fn inflate(data: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    const LENGTH_BASE: [u16; 29] =
        [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
    const LENGTH_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
        8193, 12289, 16385, 24577,
    ];
    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

    let mut bits = Bits { data, at: 0, hold: 0, count: 0 };
    let mut out: Vec<u8> = Vec::with_capacity(expected);
    loop {
        let last = bits.take(1)? == 1;
        let (literals, distances) = match bits.take(2)? {
            0 => {
                let spare = bits.count % 8;
                bits.take(spare)?;
                let (len, check) = (bits.take(16)?, bits.take(16)?);
                if len != !check & 0xFFFF {
                    return Err("bad stored block".into());
                }
                for _ in 0..len {
                    out.push(bits.take(8)? as u8);
                }
                if out.len() > expected {
                    return Err("too much image data".into());
                }
                if last {
                    return Ok(out);
                }
                continue;
            }
            1 => {
                let mut l = [8u8; 288];
                l[144..256].fill(9);
                l[256..280].fill(7);
                (Huffman::new(&l), Huffman::new(&[5; 30]))
            }
            2 => {
                let (nl, nd, nc) =
                    (bits.take(5)? as usize + 257, bits.take(5)? as usize + 1, bits.take(4)? as usize + 4);
                let mut code_lengths = [0u8; 19];
                for &slot in &ORDER[..nc] {
                    code_lengths[slot] = bits.take(3)? as u8;
                }
                let codes = Huffman::new(&code_lengths);
                let mut lengths = Vec::with_capacity(nl + nd);
                while lengths.len() < nl + nd {
                    let (value, repeat) = match codes.read(&mut bits)? {
                        16 => (*lengths.last().ok_or("bad code lengths")?, 3 + bits.take(2)?),
                        17 => (0, 3 + bits.take(3)?),
                        18 => (0, 11 + bits.take(7)?),
                        n => (n as u8, 1),
                    };
                    lengths.extend((0..repeat).map(|_| value));
                }
                if lengths.len() != nl + nd {
                    return Err("bad code lengths".into());
                }
                (Huffman::new(&lengths[..nl]), Huffman::new(&lengths[nl..]))
            }
            _ => return Err("bad block type".into()),
        };
        loop {
            match literals.read(&mut bits)? {
                256 => break,
                byte @ 0..=255 => out.push(byte as u8),
                symbol => {
                    let i = symbol - 257;
                    let base = usize::from(*LENGTH_BASE.get(i).ok_or("bad length code")?);
                    let length = base + bits.take(u32::from(LENGTH_EXTRA[i]))? as usize;
                    let d = distances.read(&mut bits)?;
                    let base = usize::from(*DIST_BASE.get(d).ok_or("bad distance code")?);
                    let distance = base + bits.take((d as u32 / 2).saturating_sub(1))? as usize;
                    let from = out.len().checked_sub(distance).ok_or("bad distance")?;
                    for k in 0..length {
                        out.push(out[from + k]);
                    }
                }
            }
            if out.len() > expected {
                return Err("too much image data".into());
            }
        }
        if last {
            return Ok(out);
        }
    }
}

/// Reads any non-interlaced PNG.
pub fn decode(file: &[u8]) -> Result<Image, String> {
    if !file.starts_with(&SIGNATURE) {
        return Err("not a PNG file".into());
    }
    let mut at = 8;
    let (mut header, mut palette, mut trns, mut idat) = (None, &[][..], &[][..], Vec::new());
    loop {
        let head = file.get(at..at + 8).ok_or("PNG ends early")?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let data = file.get(at + 8..).and_then(|rest| rest.get(..len)).ok_or("PNG ends early")?;
        match &head[4..] {
            b"IHDR" if len == 13 => header = Some(data),
            b"PLTE" => palette = data,
            b"tRNS" => trns = data,
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        at += len + 12;
    }
    let header = header.ok_or("PNG has no header")?;
    let number = |i: usize| u32::from_be_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]) as usize;
    let (w, h, depth, kind) = (number(0), number(4), usize::from(header[8]), header[9]);
    if w == 0 || h == 0 || w.checked_mul(h).is_none_or(|n| n > MAX_PIXELS) {
        return Err(format!("unsupported size {w}x{h}"));
    }
    if header[12] != 0 {
        return Err("interlaced PNGs are not supported".into());
    }
    let channels = match (kind, depth) {
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
        (2, 8 | 16) => 3,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return Err("unsupported PNG color type".into()),
    };
    let stride = (w * channels * depth).div_ceil(8);
    let bpp = (channels * depth).div_ceil(8);
    let mut raw = inflate(idat.get(2..).ok_or("PNG has no image data")?, h * (stride + 1))?;
    if raw.len() != h * (stride + 1) {
        return Err("PNG image data is incomplete".into());
    }

    let mut px = Vec::with_capacity(w * h);
    let mut previous = vec![0u8; stride];
    for line in raw.chunks_exact_mut(stride + 1) {
        let (filter, row) = line.split_first_mut().unwrap();
        for i in 0..stride {
            let left = if i >= bpp { row[i - bpp] } else { 0 };
            let up = previous[i];
            let corner = if i >= bpp { previous[i - bpp] } else { 0 };
            let predicted = match *filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => {
                    let (a, b, c) = (i32::from(left), i32::from(up), i32::from(corner));
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc { left } else if pb <= pc { up } else { corner }
                }
                _ => return Err("bad PNG filter".into()),
            };
            row[i] = row[i].wrapping_add(predicted);
        }
        // Full-depth sample, as stored, and its 8-bit version.
        let sample = |i: usize| -> u16 {
            match depth {
                16 => u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]),
                8 => u16::from(row[i]),
                _ => {
                    let shift = 8 - depth - (i * depth) % 8;
                    u16::from(row[i * depth / 8] >> shift) & ((1 << depth) - 1)
                }
            }
        };
        let byte = |i: usize| -> u32 {
            match depth {
                16 => u32::from(sample(i) >> 8),
                8 => u32::from(sample(i)),
                _ => u32::from(sample(i)) * 255 / ((1 << depth) - 1),
            }
        };
        let key = |k: usize| trns.get(k * 2..k * 2 + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
        for x in 0..w {
            let i = x * channels;
            let (r, g, b, a) = match kind {
                0 => (byte(i), byte(i), byte(i), if key(0) == Some(sample(i)) { 0 } else { 255 }),
                2 => {
                    let clear = (0..3).all(|k| key(k) == Some(sample(i + k)));
                    (byte(i), byte(i + 1), byte(i + 2), if clear { 0 } else { 255 })
                }
                3 => {
                    let index = usize::from(sample(i));
                    let c = palette.get(index * 3..index * 3 + 3).ok_or("bad palette index")?;
                    (u32::from(c[0]), u32::from(c[1]), u32::from(c[2]), u32::from(*trns.get(index).unwrap_or(&255)))
                }
                4 => (byte(i), byte(i), byte(i), byte(i + 1)),
                _ => (byte(i), byte(i + 1), byte(i + 2), byte(i + 3)),
            };
            px.push(a << 24 | r << 16 | g << 8 | b);
        }
        previous.copy_from_slice(row);
    }
    Ok(Image { w, h, px })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const RGBA_ALL_FILTERS: &[u8] = b"\
        \x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x18\x00\x00\x00\x14\
        \x08\x06\x00\x00\x00\x97\xb5\xfd\x83\x00\x00\x02\x55\x49\x44\x41\x54\x78\xda\xbd\xd1\xcf\x6b\x13\
        \x41\x18\xc6\xf1\x67\xb3\x49\xb6\xbb\x69\x37\x3f\x9a\x58\x07\x63\x50\xa2\x50\x83\x15\xf3\x0a\x36\
        \xd0\x40\x14\x34\xa8\x43\xa4\x95\xa8\x98\x1c\x2a\xb1\x07\x17\xb4\x44\x45\x53\x14\x22\xa8\xa1\x1e\
        \x22\x58\x82\x05\x73\x50\xa3\x88\xa2\x1e\x14\xea\x41\xc1\x1e\x2c\xa8\xa0\xa0\x14\x3d\x08\x22\x78\
        \xf1\xec\x7f\xa0\xaf\xed\x80\x28\x14\x84\x36\x1d\xf8\x1c\xe6\xb4\xfb\x9d\x07\xe0\x63\x00\xa6\x0d\
        \x84\x22\xc0\xaa\x28\xb0\x2e\x0e\xf4\x25\x80\xad\x49\x20\x93\x02\x76\x65\x80\xa1\x2c\x50\xc8\x01\
        \x47\xf2\xc0\xb1\x22\x70\xba\x04\x54\x1d\x60\xbc\x0c\x5c\xad\x00\xd7\xab\xc0\xed\x1a\xf0\xb0\x0e\
        \x4c\x35\x80\x17\x4d\xe0\x55\x0b\x78\xaf\xc1\x03\xcd\x80\x66\xb6\x8b\xeb\xf7\x07\xe0\xd1\x98\x8b\
        \xe9\xcc\xcd\x3c\xcc\xcb\x0c\xd6\xc1\x4c\x66\x31\x1f\xeb\x64\x5d\xcc\x66\x7e\x16\x60\x41\x16\x62\
        \xdd\x2c\xcc\x22\x6c\x05\xeb\xd1\x74\x58\x70\xb9\x75\x97\xc7\xad\xeb\x8a\x5b\xf1\x28\x5e\xc5\x50\
        \x3a\x14\x53\xb1\x14\x9f\xd2\xa9\x74\xcd\x9b\x2b\x00\x17\x80\x0b\xc0\x05\x70\x2f\x31\xc1\x0f\x21\
        \x3c\xb6\x2d\xac\x9e\x88\xf0\xaf\x89\x8a\xf0\x86\xb8\x10\x94\x10\xb1\x81\xa4\x88\xef\x48\x89\xde\
        \x5c\x46\xf4\x1d\xc8\x0a\x1a\xce\x89\xfe\xa3\x79\x91\x3e\x51\x14\xdb\xcf\x96\x44\xf6\xa2\x23\x64\
        \xbd\x2c\x06\xaf\x55\xc4\xfe\x1b\x55\x51\xb8\x57\x13\xc3\x8f\xeb\x62\xe4\x59\x43\x38\x2f\x9b\x62\
        \xf4\x6d\x4b\x9c\xfa\xa8\x21\x06\xaf\x01\xaf\xd9\x2e\xcb\x30\x72\x0f\x96\x6e\x50\xdd\x56\xfc\x4a\
        \x60\xa1\x91\xb9\x00\x5c\x00\x2e\x00\x17\xc0\x5c\x04\x82\x65\x90\xd5\x6d\x53\x38\x1a\xa1\xd8\xfa\
        \x28\xf5\x6e\x8a\x13\xf5\x27\x28\xbd\x2d\x49\xd9\xdd\x29\x1a\xdc\x97\xa1\x42\x31\x4b\x23\x23\x39\
        \x1a\x3d\x9e\xa7\xb1\x33\x45\xba\x70\xbe\x44\xf5\xcb\x0e\x4d\x4e\x94\xe9\x56\xb3\x42\x0f\xee\x54\
        \x69\xea\x51\x8d\xa6\x9f\xd6\xe9\xcd\x74\x83\x66\x5f\x37\xe9\xcb\x87\x16\x7d\xff\xac\xa1\x1f\x3e\
        \x03\x3e\xb3\x5d\x96\x61\xe4\x38\x8c\x25\x1b\x74\x4e\x90\x4d\xb0\xd0\xbc\xff\x1f\x99\x0b\xc0\x05\
        \xe0\x02\x70\x01\xec\x05\x84\xff\xb9\x4b\xf8\x0d\xe9\x5f\x69\xcb\xd8\xda\x88\xec\x4b\x44\x65\x7a\
        \x4b\x5c\xca\x74\x42\x16\x76\x26\xa5\xb3\x37\x25\xc7\x0e\x66\xe4\xf8\xe1\xac\x9c\x74\x72\xf2\xee\
        \xc9\xbc\x9c\x3a\x57\x94\x33\x97\x4a\x72\xf6\x8a\x23\xbf\x4d\x96\xe5\x8f\x9b\x15\xf9\xf3\x7e\x55\
        \xda\x4f\x6a\x72\xf5\xf3\xba\xdc\x38\xd3\x90\x03\xef\x9a\x72\xcf\xa7\x96\x3c\xf4\x55\xc3\x20\x02\
        \x06\x02\x66\xbb\x2c\xc3\xc8\x9b\x61\x2d\x6e\xd0\xe0\x9f\x41\xf5\x6e\x25\xac\x44\x16\x3b\x32\xff\
        \x31\xb8\x00\x5c\x80\x90\xba\xff\xed\x17\xc7\xb6\x8d\x79\xe1\x48\x24\xd3\x00\x00\x00\x00\x49\x45\
        \x4e\x44\xae\x42\x60\x82";
    const RGB_FIXED_CODES: &[u8] = b"\
        \x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x05\x00\x00\x00\x05\
        \x08\x02\x00\x00\x00\x02\x0d\xb1\xb2\x00\x00\x00\x45\x49\x44\x41\x54\x78\x01\x63\x60\x60\x60\x60\
        \x67\x60\xe0\x63\x60\x10\x65\x60\x90\x61\x60\x60\x64\x60\x05\xf2\x19\xe1\x88\x09\xc8\x67\x60\x05\
        \x8a\x02\x19\xcc\x0c\xac\x2c\xcc\x0c\x5c\x0c\x2c\xcc\x4c\x2c\xcc\xcc\x60\xc4\xc2\x02\x92\x07\xea\
        \x62\x60\x62\x60\x60\x66\x60\x60\x01\x00\x27\x3b\x00\xda\x68\xa8\x7a\xeb\x00\x00\x00\x00\x49\x45\
        \x4e\x44\xae\x42\x60\x82";
    const PALETTE_2BIT: &[u8] = b"\
        \x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x05\x00\x00\x00\x01\
        \x02\x03\x00\x00\x00\x6b\x90\x8c\x60\x00\x00\x00\x0c\x50\x4c\x54\x45\x00\x00\x00\xff\x00\x00\x00\
        \xff\x00\x00\x00\xff\x9b\xc0\x13\xdc\x00\x00\x00\x03\x74\x52\x4e\x53\xff\xff\x80\x3a\x72\x8e\x61\
        \x00\x00\x00\x0b\x49\x44\x41\x54\x78\xda\x63\x90\x76\x00\x00\x00\x79\x00\x5c\x9c\xd0\x30\xf5\x00\
        \x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

    /// The picture the Python-made fixtures contain.
    fn pattern(w: usize, h: usize, alpha: bool) -> Image {
        let px = (0..w * h).map(|i| {
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            let a = if alpha { (x * 9 + y) & 255 } else { 255 };
            a << 24 | ((x * 7) & 255) << 16 | ((y * 5) & 255) << 8 | ((x * y) & 255)
        }).collect();
        Image { w, h, px }
    }

    #[test]
    fn reads_compressed_files_with_every_filter() {
        assert_eq!(decode(RGBA_ALL_FILTERS).unwrap(), pattern(24, 20, true));
        assert_eq!(decode(RGB_FIXED_CODES).unwrap(), pattern(5, 5, false));
        let palette = decode(PALETTE_2BIT).unwrap();
        assert_eq!(palette.px, [0xFF00_0000, 0xFFFF_0000, 0x8000_FF00, 0xFF00_00FF, 0xFFFF_0000]);
    }

    #[test]
    fn written_files_read_back_exactly() {
        let image = pattern(150, 130, true);
        assert_eq!(decode(&encode(&image)).unwrap(), image);
    }

    #[test]
    fn damaged_files_are_errors() {
        // The final four bytes are only a checksum.
        for cut in 0..RGBA_ALL_FILTERS.len() - 4 {
            assert!(decode(&RGBA_ALL_FILTERS[..cut]).is_err());
        }
        let mut changed = RGBA_ALL_FILTERS.to_vec();
        for i in 8..changed.len() {
            changed[i] ^= 0x55;
            let _ = decode(&changed); // must not panic
            changed[i] ^= 0x55;
        }
    }
}
