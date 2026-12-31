//! Writing JPEG files, in the plain way that everything can read. Colors keep their
//! full resolution, as blurry ones would be easy to see in pixel art.

use crate::Color;

/// How coarse each of the 64 parts of a block gets at half quality: for the
/// brightness, and for the colors. In the order of the file, as all tables here.
const COARSE: [[u8; 64]; 2] = [
    [
        16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40,
        26, 24, 22, 22, 24, 49, 35, 37, 29, 40, 58, 51, 61, 60, 57, 51,
        56, 55, 64, 72, 92, 78, 64, 68, 87, 69, 55, 56, 80, 109, 81, 87,
        95, 98, 103, 104, 103, 62, 77, 113, 121, 112, 100, 120, 92, 101, 103, 99,
    ],
    [
        17, 18, 18, 24, 21, 24, 47, 26, 26, 47, 99, 66, 56, 66, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
        99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    ],
];

/// Where the parts of a block are, from low to high frequencies.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5,
    12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// How many codes there are of each length from 1 to 16 bits, and what they
/// stand for. These are the ones that the standard suggests.
struct Codes {
    counts: [u8; 16],
    values: &'static [u8],
}

const STEPS: [Codes; 2] = [
    Codes { counts: [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], values: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] },
    Codes { counts: [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0], values: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] },
];

const DETAILS: [Codes; 2] = [
    Codes {
        counts: [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125],
        values: &[
            0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
            0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08, 0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0,
            0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0A, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28,
            0x29, 0x2A, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
            0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
            0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
            0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7,
            0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5,
            0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
            0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
            0xF9, 0xFA,
        ],
    },
    Codes {
        counts: [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119],
        values: &[
            0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
            0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0,
            0x15, 0x62, 0x72, 0xD1, 0x0A, 0x16, 0x24, 0x34, 0xE1, 0x25, 0xF1, 0x17, 0x18, 0x19, 0x1A, 0x26,
            0x27, 0x28, 0x29, 0x2A, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
            0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
            0x69, 0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
            0x88, 0x89, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5,
            0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3,
            0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
            0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
            0xF9, 0xFA,
        ],
    },
];

impl Codes {
    /// The code and its length for each value.
    fn table(&self) -> [(u16, u8); 256] {
        let mut table = [(0, 0); 256];
        let mut values = self.values.iter();
        let mut code = 0_u32;
        for (count, length) in self.counts.iter().zip(1..) {
            for value in values.by_ref().take((*count).into()) {
                table[usize::from(*value)] = (code as u16, length);
                code += 1;
            }
            code <<= 1;
        }
        table
    }

    fn write(&self, place: u8, out: &mut Vec<u8>) {
        out.push(place);
        out.extend(self.counts);
        out.extend(self.values);
    }
}

/// Puts codes one after the other.
struct Bits {
    out: Vec<u8>,
    waiting: u32,
    count: u8,
}

impl Bits {
    fn put(&mut self, (code, length): (u16, u8)) {
        self.waiting = self.waiting << length | u32::from(code);
        self.count += length;
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.waiting >> self.count) as u8;
            self.out.push(byte);
            // Alone it would start a mark.
            if byte == 0xFF {
                self.out.push(0);
            }
        }
        self.waiting &= (1 << self.count) - 1;
    }

    /// How many bits a number takes, and those bits.
    fn number(value: i32) -> (u16, u8) {
        let length = (32 - value.unsigned_abs().leading_zeros()) as u8;
        let bits = if value < 0 { value + (1 << length) - 1 } else { value };
        (bits as u16, length)
    }
}

/// One of the three channels: brightness, and how blue and how red.
struct Channel {
    /// What each part of a block is divided by.
    divisors: [f32; 64],
    steps: [(u16, u8); 256],
    details: [(u16, u8); 256],
    /// The first part of the block before.
    last: i32,
}

/// How much of each frequency is at each of eight places.
fn waves() -> [[f32; 8]; 8] {
    let wave = |frequency: usize, place: usize| {
        let scale = if frequency == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
        let angle = (2 * place + 1) as f32 * frequency as f32 * std::f32::consts::PI / 16.0;
        scale * angle.cos() / 2.0
    };
    std::array::from_fn(|frequency| std::array::from_fn(|place| wave(frequency, place)))
}

impl Channel {
    fn block(&mut self, block: &[f32; 64], waves: &[[f32; 8]; 8], bits: &mut Bits) {
        // First the rows, then the columns.
        let mut half = [0.0; 64];
        for (row, half) in block.as_chunks::<8>().0.iter().zip(half.as_chunks_mut::<8>().0) {
            for (half, wave) in half.iter_mut().zip(waves) {
                *half = row.iter().zip(wave).map(|(value, wave)| value * wave).sum();
            }
        }
        let part = |place: usize| -> i32 {
            let (down, across) = (place / 8, place % 8);
            let sum: f32 = (0..8).map(|y| half[y * 8 + across] * waves[down][y]).sum();
            (sum / self.divisors[place]).round() as i32
        };
        let parts = ZIGZAG.map(part);

        let step = Bits::number(parts[0] - self.last);
        self.last = parts[0];
        bits.put(self.steps[usize::from(step.1)]);
        bits.put(step);
        let mut zeros = 0;
        for part in &parts[1..] {
            if *part == 0 {
                zeros += 1;
                continue;
            }
            while zeros >= 16 {
                bits.put(self.details[0xF0]);
                zeros -= 16;
            }
            let number = Bits::number(*part);
            bits.put(self.details[zeros << 4 | usize::from(number.1)]);
            bits.put(number);
            zeros = 0;
        }
        if zeros > 0 {
            bits.put(self.details[0]);
        }
    }
}

/// What a color profile starts with, and how much of it fits in one part.
const PROFILE: &[u8] = b"ICC_PROFILE\0";
const PROFILE_PART: usize = 65_519;

/// Whether an image has room for a color profile of that size.
pub(super) fn fits_profile(length: usize) -> bool {
    length <= PROFILE_PART * 255
}

/// `quality` is from 1 to 100. The opacity of the pixels does not matter. Neither
/// side may be longer than a JPEG can be.
/// There may be a color profile.
pub(super) fn encode(pixels: &[Color], width: u32, height: u32, quality: u8, profile: &[u8]) -> Vec<u8> {
    let quality = u32::from(quality.clamp(1, 100));
    let percent = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
    let tables = COARSE.map(|table| table.map(|part| ((u32::from(part) * percent + 50) / 100).clamp(1, 255) as u8));

    let mut out = vec![0xFF, 0xD8];
    let mut part = |mark: u8, content: &[u8]| {
        out.extend([0xFF, mark]);
        out.extend((content.len() as u16 + 2).to_be_bytes());
        out.extend(content);
    };
    // Without any resolution, but square pixels.
    part(0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    let profile = profile.chunks(PROFILE_PART);
    let count = profile.len() as u8;
    for (number, bytes) in (1..=count).zip(profile) {
        part(0xE2, &[PROFILE, &[number, count], bytes].concat());
    }
    for (place, table) in (0..).zip(&tables) {
        part(0xDB, &[&[place], &table[..]].concat());
    }
    let mut frame = vec![8];
    frame.extend((height as u16).to_be_bytes());
    frame.extend((width as u16).to_be_bytes());
    // Which tables the three channels use. None is smaller than the others.
    frame.extend([3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    part(0xC0, &frame);
    let mut codes = Vec::new();
    for (place, (steps, details)) in (0..).zip(STEPS.iter().zip(&DETAILS)) {
        steps.write(place, &mut codes);
        details.write(0x10 | place, &mut codes);
    }
    part(0xC4, &codes);
    part(0xDA, &[3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);

    let mut channels = [0, 1, 1].map(|kind: usize| {
        let mut divisors = [0.0; 64];
        for (place, divisor) in ZIGZAG.iter().zip(tables[kind]) {
            divisors[*place] = divisor.into();
        }
        Channel { divisors, steps: STEPS[kind].table(), details: DETAILS[kind].table(), last: 0 }
    });
    let waves = waves();
    let mut bits = Bits { out, waiting: 0, count: 0 };
    let (width, height) = (width as usize, height as usize);
    for top in (0..height).step_by(8) {
        for left in (0..width).step_by(8) {
            // Past the edges, the outermost pixels go on.
            let color = |place: usize| {
                let (x, y) = ((left + place % 8).min(width - 1), (top + place / 8).min(height - 1));
                let [r, g, b, _] = pixels[y * width + x];
                [r, g, b].map(f32::from)
            };
            let colors: [[f32; 3]; 64] = std::array::from_fn(color);
            let blocks = [
                colors.map(|[r, g, b]| 0.299 * r + 0.587 * g + 0.114 * b - 128.0),
                colors.map(|[r, g, b]| -0.168_736 * r - 0.331_264 * g + 0.5 * b),
                colors.map(|[r, g, b]| 0.5 * r - 0.418_688 * g - 0.081_312 * b),
            ];
            for (channel, block) in channels.iter_mut().zip(&blocks) {
                channel.block(block, &waves, &mut bits);
            }
        }
    }
    // The rest of the last byte is ones.
    if bits.count > 0 {
        let rest = 8 - bits.count;
        bits.put(((1 << rest) - 1, rest));
    }
    bits.out.extend([0xFF, 0xD9]);
    bits.out
}
