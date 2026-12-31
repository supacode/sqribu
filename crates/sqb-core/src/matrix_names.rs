//! Matrices by the names that scripts have for them. The app itself offers fewer.

use crate::{Channels, Matrix};

const RGB: Channels = [true, true, true, false];
const RGBA: Channels = [true; 4];
const ALPHA: Channels = [false, false, false, true];

/// One from what is at each place, seen from the middle.
fn made(size: usize, value: impl Fn(i32, i32) -> i32) -> Matrix {
    let half = size as i32 / 2;
    let places = (-half..=half).flat_map(|y| (-half..=half).map(move |x| (x, y)));
    Matrix::new(size, places.map(|(x, y)| value(x, y)).collect())
}

fn divided(mut matrix: Matrix, by: i32, bias: i32) -> Matrix {
    (matrix.divisor, matrix.bias) = (Some(by), bias);
    matrix
}

fn three(values: [i32; 9]) -> Matrix {
    Matrix::new(3, values.to_vec())
}

fn blur(size: usize) -> Matrix {
    made(size, |x, y| size as i32 - x.abs() - y.abs())
}

/// Counts less the further away it is, half as much with each step.
fn sharpen(size: usize, middle: i32, by: i32) -> Matrix {
    let most = size as i32 - 1;
    let value = move |x: i32, y: i32| match x.abs() + y.abs() {
        0 => middle,
        far if far == most => 0,
        far => -(1 << (most - 1 - far)),
    };
    divided(made(size, value), by, 0)
}

/// The middle and what is as far away as possible, at the corners or the sides.
fn copies(size: usize, corners: bool) -> Matrix {
    let half = size as i32 / 2;
    made(size, move |x, y| {
        let far = if corners { x.abs() == half && y.abs() == half } else { x.abs() + y.abs() == half && x * y == 0 };
        i32::from(far || (x, y) == (0, 0))
    })
}

fn ring() -> Matrix {
    // How far each row is from the middle, from the outermost row to the middle one.
    const ROWS: [&[i32]; 9] = [&[8], &[8], &[7], &[7], &[6], &[5], &[4], &[2, 3], &[0, 1]];
    made(17, |x, y| i32::from(ROWS[y.unsigned_abs() as usize].contains(&x.abs())))
}

impl Matrix {
    /// Also says which channels it is for. `None` for a name that is unknown, or a
    /// matrix that is larger than possible.
    pub fn by_name(name: &str) -> Option<(Self, Channels)> {
        let edges = || three([-1, -1, -1, -1, 8, -1, -1, -1, -1]);
        Some(match name {
            "brightness" => (divided(Self::new(1, vec![1]), 1, 8), RGB),
            "contrast" => (divided(Self::new(1, vec![1]), 1, -8), RGB),
            "negative" => (divided(Self::new(1, vec![-1]), 1, 255), RGB),
            "blur-3x3" => (three([1, 2, 1, 2, 4, 2, 1, 2, 1]), RGBA),
            "blur-3x3-hard" => (three([0, 1, 0, 1, 8, 1, 0, 1, 0]), RGBA),
            "blur-5x5" => (blur(5), RGBA),
            "blur-7x7" => (blur(7), RGBA),
            "blur-9x9" => (blur(9), RGBA),
            "blur-17x17" => (blur(17), RGBA),
            "blur-5x3-left" => {
                const ROWS: [[i32; 5]; 2] = [[6, 4, 3, 2, 1], [2, 3, 2, 1, 0]];
                let row = |y: i32| ROWS.get(y.unsigned_abs() as usize);
                let value = |x: i32, y: i32| usize::try_from(x).ok().zip(row(y)).map_or(0, |(x, row)| row[x]);
                (made(9, value), RGBA)
            }
            "blur-5x5-diagonal(\\)" => (made(5, |x, y| (3 - x.abs().max(y.abs()).max((x - y).abs())).max(0)), RGBA),
            "blur-5x5-diagonal(/)" => (made(5, |x, y| (3 - x.abs().max(y.abs()).max((x + y).abs())).max(0)), RGBA),
            "sharpen-3x3" => (divided(three([-1, -1, -1, -1, 16, -1, -1, -1, -1]), 8, 0), RGBA),
            "sharpen-5x5" => (sharpen(5, 48, 8), RGBA),
            "sharpen-7x7" => (sharpen(7, 224, 16), RGBA),
            "edges-find" => (divided(edges(), 1, 0), RGBA),
            "edges-find-horizontal" => (divided(three([-1, -2, -1, 0, 0, 0, 1, 2, 1]), 1, 0), RGBA),
            "edges-find-vertical" => (divided(three([-1, 0, 1, -2, 0, 2, -1, 0, 1]), 1, 0), RGBA),
            "misc-contour" => (divided(three([1, 1, 1, 1, -8, 1, 1, 1, 1]), 1, 255), RGB),
            "misc-texturize" => (divided(three([-2, -2, 1, -2, 1, 2, -1, 2, 2]), 1, 0), RGBA),
            "misc-emboss" => (divided(three([-4, -2, -1, -2, 1, 2, 1, 2, 4]), 1, 0), RGBA),
            "misc-marmolize" => (divided(three([-1, -1, 1, -1, 0, 1, -1, 1, 1]), 2, 128), RGB),
            "misc-rock" => (divided(three([-4, -2, -1, -2, 0, 2, 1, 2, 4]), 1, 128), RGB),
            "misc-rock-edges" => (divided(edges(), 1, 128), RGB),
            "drunk-3x3_x" => (copies(3, true), RGBA),
            "drunk-3x3_+" => (copies(3, false), RGBA),
            "drunk-5x5_x" => (copies(5, true), RGBA),
            "drunk-5x5_+" => (copies(5, false), RGBA),
            "drunk-7x7_x" => (copies(7, true), RGBA),
            "drunk-7x7_+" => (copies(7, false), RGBA),
            "drunk-9x9_x" => (copies(9, true), RGBA),
            "drunk-9x9_+" => (copies(9, false), RGBA),
            "drunk-17x17_x" => (copies(17, true), RGBA),
            "drunk-17x17_+" => (copies(17, false), RGBA),
            "drunk-17x17_o" => (ring(), RGBA),
            "outline-transparent-layer-(cross)" => {
                (divided(made(3, |x, y| if x * y == 0 { 255 } else { 0 }), 1, 0), ALPHA)
            }
            "outline-transparent-layer-(square)" => (divided(made(3, |_, _| 255), 1, 0), ALPHA),
            _ => {
                let made = Self::ready_made().into_iter().find(|made| made.name == name)?;
                (made.matrix, [true, true, true, made.alpha])
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(name: &str) -> Vec<i32> {
        Matrix::by_name(name).unwrap().0.values().to_vec()
    }

    #[test]
    fn matrices_by_name() {
        let five = [1, 2, 3, 2, 1, 2, 3, 4, 3, 2, 3, 4, 5, 4, 3, 2, 3, 4, 3, 2, 1, 2, 3, 2, 1];
        assert_eq!(values("blur-5x5"), five);
        assert_eq!(values("blur-17x17")[8], 9);
        let falling = [1, 1, 1, 0, 0, 1, 2, 2, 1, 0, 1, 2, 3, 2, 1, 0, 1, 2, 2, 1, 0, 0, 1, 1, 1];
        assert_eq!(values("blur-5x5-diagonal(\\)"), falling);
        assert_eq!(values("blur-5x5-diagonal(/)")[..5], [0, 0, 1, 1, 1]);
        assert_eq!(values("sharpen-5x5")[..10], [0, -1, -2, -1, 0, -1, -2, -4, -2, -1]);
        assert_eq!(values("sharpen-7x7")[21..28], [-4, -8, -16, 224, -16, -8, -4]);
        assert_eq!(values("blur-5x3-left")[27..36], [0, 0, 0, 0, 2, 3, 2, 1, 0]);
        for (name, sum) in [("drunk-5x5_x", 5), ("drunk-9x9_+", 5), ("sharpen-5x5", 8), ("sharpen-7x7", 16)] {
            assert_eq!(values(name).iter().sum::<i32>(), sum, "{name}");
        }
        assert_eq!(Matrix::by_name("Emboss").unwrap().1, RGB);
        assert_eq!(Matrix::by_name("nothing"), None);
    }
}
