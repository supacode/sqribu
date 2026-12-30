//! Somebody to stand on an empty canvas, in the color that is drawn with.

use sprite_core::Color;

/// How many pixels it is wide and high.
pub(super) const SIZE: u32 = 16;
/// How long each frame shows, in seconds.
const FRAME: f64 = 0.45;
/// It closes its eyes in one of so many frames.
const BLINKS: u64 = 8;

/// The dark line, the body, its shade, a light spot, and the eyes.
const BODY: [&str; 13] = [
    ".....oooooo.....",
    "...oobbbbbboo...",
    "..obbbbbbbbbbo..",
    ".obllbbbbbbbbbo.",
    ".oblbbbbbbbbbbo.",
    "obbbbbbbbbbbbbbo",
    "obbbbeebbeebbbbo",
    "obbbbeebbeebbbbo",
    "obbbbbbbbbbbbbbo",
    "obbbbbbeebbbbbso",
    "osbbbbbbbbbbbsso",
    ".osssssssssssso.",
    "..oooooooooooo..",
];

/// The time to the next frame.
pub(super) fn until_next(time: f64) -> f64 {
    FRAME - time.rem_euclid(FRAME)
}

/// All pixels from the upper left corner of a square, standing at its bottom.
pub(super) fn pixels(time: f64, [r, g, b, _]: Color) -> Vec<(u32, u32, Color)> {
    let frame = (time / FRAME) as u64;
    let mix = |to: u8, share: f32| {
        let channel = |from: u8| (f32::from(from) + (f32::from(to) - f32::from(from)) * share) as u8;
        [channel(r), channel(g), channel(b), 255]
    };
    // Every other time it is one row lower.
    let low = frame % 2 == 1;
    let rows: Vec<&str> = BODY.iter().enumerate().filter(|(row, _)| !(low && *row == 5)).map(|(_, row)| *row).collect();
    let top = SIZE - rows.len() as u32;
    let eyes = 6 - usize::from(low);
    let mut pixels = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        for (x, kind) in row.bytes().enumerate() {
            let color = match kind {
                b'o' => mix(16, 0.72),
                b'b' => mix(255, 0.0),
                b's' => mix(0, 0.22),
                b'l' => mix(255, 0.65),
                b'e' if y == eyes && frame % BLINKS == BLINKS - 1 => mix(255, 0.0),
                b'e' => [22, 20, 32, 255],
                _ => continue,
            };
            pixels.push((x as u32, top + y as u32, color));
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stands_on_the_ground_in_every_frame() {
        for frame in 0..BLINKS * 2 {
            let pixels = pixels(frame as f64 * FRAME + 0.01, [200, 60, 60, 255]);
            assert!(pixels.iter().all(|(x, y, _)| *x < SIZE && *y < SIZE));
            assert!(pixels.iter().any(|(_, y, _)| *y == SIZE - 1));
        }
        assert!(BODY.iter().all(|row| row.len() == SIZE as usize));
        assert!((until_next(FRAME * 2.5) - FRAME / 2.0).abs() < 1e-9);
    }
}
