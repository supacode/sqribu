//! Tables of weights that make new colours out of those around a pixel.

/// Largest width and height of a [`Matrix`].
pub const MAX_MATRIX: usize = 17;

/// How much each of the pixels around one counts for its new colour. The sum
/// is divided by something, and then a fixed amount is added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matrix {
    /// Width and height, which is odd, so that there is a middle.
    size: usize,
    /// Row by row.
    values: Vec<i32>,
    /// `None` divides by the sum of the values, which keeps the brightness.
    pub divisor: Option<i32>,
    /// What to add to each channel.
    pub bias: i32,
}

/// A matrix that comes with the app.
pub struct ReadyMade {
    /// What scripts call it, which is the same in every language.
    pub name: &'static str,
    pub label: &'static str,
    pub matrix: Matrix,
    /// Whether it is meant to change how opaque pixels are, too. The others
    /// would make most of a picture transparent.
    pub alpha: bool,
}

impl Matrix {
    /// `size` rows of as many values. Has to be odd, and at most [`MAX_MATRIX`].
    pub fn new(size: usize, values: Vec<i32>) -> Self {
        assert!(size % 2 == 1 && size <= MAX_MATRIX && values.len() == size * size);
        Self { size, values, divisor: None, bias: 0 }
    }

    /// The value for each position, seen from the middle.
    fn from_fn(size: usize, value: impl Fn(i32, i32) -> i32) -> Self {
        let half = size as i32 / 2;
        let at = |index: usize| ((index % size) as i32 - half, (index / size) as i32 - half);
        let values = (0..size * size).map(at).map(|(x, y)| value(x, y));
        Self::new(size, values.collect())
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn values(&self) -> &[i32] {
        &self.values
    }

    pub fn values_mut(&mut self) -> &mut [i32] {
        &mut self.values
    }

    /// The same around the middle, with zeros where there was nothing.
    pub fn resized(&self, size: usize) -> Self {
        let half = self.size as i32 / 2;
        let new = Self::from_fn(size, |x, y| {
            let within = x.abs() <= half && y.abs() <= half;
            let index = || (y + half) as usize * self.size + (x + half) as usize;
            if within { self.values[index()] } else { 0 }
        });
        Self { divisor: self.divisor, bias: self.bias, ..new }
    }

    pub fn sum(&self) -> i32 {
        self.values.iter().sum()
    }

    /// What the sum is divided by. Never 0.
    pub fn divides_by(&self) -> i32 {
        let divisor = self.divisor.unwrap_or_else(|| self.sum());
        if divisor == 0 { 1 } else { divisor }
    }

    fn divided(self, by: i32, bias: i32) -> Self {
        Self { divisor: Some(by), bias, ..self }
    }

    /// Those to start from.
    pub fn ready_made() -> Vec<ReadyMade> {
        let three = |values: [i32; 9]| Self::new(3, values.to_vec());
        // Counts less from the middle on, in a straight line.
        let blur = |size: usize| {
            let part = move |at: i32| size as i32 / 2 + 1 - at.abs();
            Self::from_fn(size, move |x, y| part(x) * part(y))
        };
        let line = |on: fn(i32, i32) -> bool| Self::from_fn(9, move |x, y| i32::from(on(x, y)));
        let ghosts = |size: usize, on: fn(i32, i32) -> bool| {
            let half = size as i32 / 2;
            Self::from_fn(size, move |x, y| {
                let at_end = x % half == 0 && y % half == 0;
                i32::from((x, y) == (0, 0) || at_end && on(x.abs() / half, y.abs() / half))
            })
        };
        let keeps_shape = |name, label, matrix| ReadyMade { name, label, matrix, alpha: false };
        let changes_shape = |name, label, matrix| ReadyMade { name, label, matrix, alpha: true };
        vec![
            changes_shape("Soft Blur", t!("core.matrix.soft_blur"), three([0, 1, 0, 1, 8, 1, 0, 1, 0])),
            changes_shape("Blur", t!("core.matrix.blur"), blur(3)),
            changes_shape("Blur 5 × 5", t!("core.matrix.blur_5_5"), blur(5)),
            changes_shape("Blur 7 × 7", t!("core.matrix.blur_7_7"), blur(7)),
            changes_shape("Blur 9 × 9", t!("core.matrix.blur_9_9"), blur(9)),
            changes_shape("Blur 17 × 17", t!("core.matrix.blur_17_17"), blur(17)),
            changes_shape("Motion Blur, Horizontal", t!("core.matrix.motion_blur_horizontal"), line(|_, y| y == 0)),
            changes_shape("Motion Blur, Vertical", t!("core.matrix.motion_blur_vertical"), line(|x, _| x == 0)),
            changes_shape("Motion Blur, Falling", t!("core.matrix.motion_blur_falling"), line(|x, y| x == y)),
            changes_shape("Motion Blur, Rising", t!("core.matrix.motion_blur_rising"), line(|x, y| x == -y)),
            keeps_shape("Sharpen", t!("core.matrix.sharpen"), three([-1, -1, -1, -1, 16, -1, -1, -1, -1])),
            keeps_shape("Sharpen More", t!("core.matrix.sharpen_more"), three([-1, -1, -1, -1, 9, -1, -1, -1, -1])),
            keeps_shape("Find Edges", t!("core.matrix.find_edges"), three([-1, -1, -1, -1, 8, -1, -1, -1, -1])),
            keeps_shape("Find Horizontal Edges", t!("core.matrix.find_horizontal_edges"), three([-1, -2, -1, 0, 0, 0, 1, 2, 1])),
            keeps_shape("Find Vertical Edges", t!("core.matrix.find_vertical_edges"), three([-1, 0, 1, -2, 0, 2, -1, 0, 1])),
            keeps_shape("Contour", t!("core.matrix.contour"), three([1, 1, 1, 1, -8, 1, 1, 1, 1]).divided(1, 255)),
            keeps_shape("Emboss", t!("core.matrix.emboss"), three([-4, -2, -1, -2, 1, 2, 1, 2, 4])),
            keeps_shape("Relief", t!("core.matrix.relief"), three([-4, -2, -1, -2, 0, 2, 1, 2, 4]).divided(1, 128)),
            keeps_shape("Texture", t!("core.matrix.texture"), three([-2, -2, 1, -2, 1, 2, -1, 2, 2]).divided(1, 0)),
            keeps_shape("Marble", t!("core.matrix.marble"), three([-1, -1, 1, -1, 0, 1, -1, 1, 1]).divided(2, 128)),
            changes_shape("Ghosts, Straight", t!("core.matrix.ghosts_straight"), ghosts(9, |x, y| x + y == 1)),
            changes_shape("Ghosts, Diagonal", t!("core.matrix.ghosts_diagonal"), ghosts(9, |x, y| x * y == 1)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_ones() {
        let all = Matrix::ready_made();
        let find = |name: &str| &all.iter().find(|made| made.name == name).unwrap().matrix;
        assert_eq!(find("Blur").values(), [1, 2, 1, 2, 4, 2, 1, 2, 1]);
        assert_eq!(find("Ghosts, Straight").sum(), 5);
        assert_eq!(find("Ghosts, Diagonal").sum(), 5);
        assert_eq!(find("Ghosts, Straight").values()[4], 1);
        assert_eq!(find("Motion Blur, Rising").values()[8], 1);
        for (index, made) in all.iter().enumerate() {
            // Otherwise the list could not tell which one is chosen.
            assert!(all[..index].iter().all(|other| other.matrix != made.matrix), "{}", made.name);
            // Those keep an area of one opaque colour as opaque.
            assert!(!made.alpha || made.matrix.sum() == made.matrix.divides_by());
        }
        assert_eq!(find("Find Edges").divides_by(), 1);
    }

    #[test]
    fn another_size_keeps_the_middle() {
        let small = Matrix::new(3, (1..=9).collect());
        let large = small.resized(5);
        assert_eq!(large.values()[6..9], [1, 2, 3]);
        assert_eq!(large.values()[12], 5);
        assert_eq!(large.sum(), small.sum());
        assert_eq!(large.resized(3), small);
        assert_eq!(small.resized(1).values(), [5]);
    }
}
