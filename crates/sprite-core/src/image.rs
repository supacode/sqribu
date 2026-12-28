/// Straight (unmultiplied) RGBA, 8 bits per channel.
pub type Color = [u8; 4];

pub const TRANSPARENT: Color = [0; 4];

/// Largest supported width or height, in pixels.
pub const MAX_SIZE: u32 = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<Color>,
}

impl Image {
    /// A transparent image. Each side is clamped to `1..=MAX_SIZE`.
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.clamp(1, MAX_SIZE);
        let height = height.clamp(1, MAX_SIZE);
        Self {
            width,
            height,
            pixels: vec![TRANSPARENT; width as usize * height as usize],
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed RGBA rows, top to bottom.
    pub fn as_bytes(&self) -> &[u8] {
        self.pixels.as_flattened()
    }

    pub(crate) fn as_bytes_mut(&mut self) -> &mut [u8] {
        self.pixels.as_flattened_mut()
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Color> {
        self.index(x, y).map(|i| self.pixels[i])
    }

    pub(crate) fn index(&self, x: i32, y: i32) -> Option<usize> {
        let x = u32::try_from(x).ok().filter(|x| *x < self.width)?;
        let y = u32::try_from(y).ok().filter(|y| *y < self.height)?;
        Some(y as usize * self.width as usize + x as usize)
    }

    pub(crate) fn pixel_mut(&mut self, index: usize) -> &mut Color {
        &mut self.pixels[index]
    }
}
