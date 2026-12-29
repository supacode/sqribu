//! Drawing on several sides at once.

use crate::{Bounds, Pixel, Tile};

/// Which lines drawing is mirrored at. Those that are straight together with
/// any that are diagonal mean all four, as the mirror images would have
/// mirror images of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Symmetry {
    pub left_right: bool,
    pub top_bottom: bool,
    /// The diagonal from the bottom left to the top right.
    pub rising: bool,
    pub falling: bool,
    /// Where the lines meet, in half pixels from the corner of the sprite.
    /// `None` for the middle, even if the sprite changes its size.
    pub center: Option<(i32, i32)>,
}

impl Symmetry {
    pub fn is_on(&self) -> bool {
        self.left_right || self.top_bottom || self.rising || self.falling
    }

    /// The lines there really are.
    pub fn resolved(self) -> Self {
        let straight = self.left_right || self.top_bottom;
        if !(straight && (self.rising || self.falling)) {
            return self;
        }
        Self {
            left_right: true,
            top_bottom: true,
            rising: true,
            falling: true,
            ..self
        }
    }

    /// How to get to each mirror image from what is drawn. The last one is what
    /// is drawn itself, so that it goes on top. `center` is in half cells.
    pub(crate) fn mirrors(self, (x, y): (i32, i32)) -> Vec<Mirror> {
        let on = self.resolved();
        let same = Mirror {
            swap: false,
            x: (1, 0),
            y: (1, 0),
        };
        let (left_right, top_bottom) = ((-1, x - 1), (-1, y - 1));
        // If the center is in the middle of one side of a pixel, there is no
        // diagonal that pixels could be mirrored at. This is the closest one.
        let (across, along) = ((x - y) / 2, (x + y).div_euclid(2));
        let falling = Mirror {
            swap: true,
            x: (1, across),
            y: (1, -across),
        };
        let mut mirrors = Vec::new();
        if on.left_right {
            mirrors.push(Mirror { x: left_right, ..same });
        }
        if on.top_bottom {
            mirrors.push(Mirror { y: top_bottom, ..same });
        }
        if on.left_right && on.top_bottom {
            mirrors.push(Mirror { x: left_right, y: top_bottom, ..same });
        }
        if on.falling {
            mirrors.push(falling);
        }
        if on.rising && on.left_right {
            // The other one turned by half, so that all of them go together.
            mirrors.push(Mirror {
                swap: true,
                x: (-1, x - 1 - across),
                y: (-1, y - 1 + across),
            });
        } else if on.rising {
            mirrors.push(Mirror {
                swap: true,
                x: (-1, along - 1),
                y: (-1, along - 1),
            });
        }
        if on.rising && on.falling {
            if on.left_right {
                // Quarter turns.
                mirrors.push(Mirror { x: (-1, x - 1 - across), ..falling });
                mirrors.push(Mirror { y: (-1, y - 1 + across), ..falling });
            } else {
                mirrors.push(Mirror {
                    swap: false,
                    x: (-1, along + across - 1),
                    y: (-1, along - across - 1),
                });
            }
        }
        mirrors.push(same);
        mirrors
    }
}

/// Leads from a position to its mirror image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mirror {
    /// Whether x and y trade places first.
    swap: bool,
    /// What each is multiplied with, 1 or -1, and what is added then.
    x: (i32, i32),
    y: (i32, i32),
}

impl Mirror {
    pub(crate) fn position(self, (x, y): (i32, i32)) -> (i32, i32) {
        let (x, y) = if self.swap { (y, x) } else { (x, y) };
        (self.x.0 * x + self.x.1, self.y.0 * y + self.y.1)
    }

    /// Leads back.
    pub(crate) fn inverse(self) -> Self {
        let back = |(factor, added): (i32, i32)| (factor, -factor * added);
        let (x, y) = if self.swap { (self.y, self.x) } else { (self.x, self.y) };
        Self {
            swap: self.swap,
            x: back(x),
            y: back(y),
        }
    }

    /// The same for a corner between cells.
    pub(crate) fn corner(self, corner: (i32, i32)) -> (i32, i32) {
        let (x, y) = self.position(corner);
        (x + i32::from(self.x.0 < 0), y + i32::from(self.y.0 < 0))
    }

    /// The same for all cells of `bounds`, which must not be empty.
    pub(crate) fn bounds(self, bounds: Bounds) -> Bounds {
        let last = (bounds.x + bounds.width - 1, bounds.y + bounds.height - 1);
        Bounds::around(self.position((bounds.x, bounds.y)), self.position(last))
    }

    /// Turns a tile over, so that its picture is mirrored too. Only `square`
    /// ones can have their sides swapped.
    pub(crate) fn tile(self, pixel: Pixel, square: bool) -> Pixel {
        let mut tile = Tile::from_pixel(pixel);
        if self.swap && square {
            std::mem::swap(&mut tile.flip_x, &mut tile.flip_y);
            tile.swap_axes ^= true;
        }
        if square || !self.swap {
            tile.flip_x ^= self.x.0 < 0;
            tile.flip_y ^= self.y.0 < 0;
        }
        tile.to_pixel()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn all() -> impl Iterator<Item = Symmetry> {
        (0..16).map(|bits| Symmetry {
            left_right: bits & 1 != 0,
            top_bottom: bits & 2 != 0,
            rising: bits & 4 != 0,
            falling: bits & 8 != 0,
            center: None,
        })
    }

    #[test]
    fn all_mirrors_go_around_the_middle_of_a_pixel_edge() {
        let symmetry = all().find(|on| on.left_right && on.top_bottom && on.rising && on.falling).unwrap();
        for (center, x, y) in [((11, 12), (1, 9), (1, 10)), ((12, 11), (1, 10), (1, 9))] {
            let places = || symmetry.mirrors(center).into_iter().flat_map(|mirror| [(3, 1), (5, 2)].map(|at| mirror.position(at)));
            let ends = |of: fn((i32, i32)) -> i32| (places().map(of).min().unwrap(), places().map(of).max().unwrap());
            assert_eq!((ends(|at| at.0), ends(|at| at.1)), (x, y), "{center:?}");
        }
    }

    #[test]
    fn the_images_of_images_are_images_too() {
        for symmetry in all() {
            // Diagonals only work out if both are even or both are odd.
            for center in [(16, 16), (15, 9), (7, 20)] {
                let diagonal = symmetry.rising || symmetry.falling;
                if diagonal && (center.0 + center.1) % 2 != 0 {
                    continue;
                }
                let images = |at| -> BTreeSet<(i32, i32)> {
                    let mirrors = symmetry.mirrors(center);
                    mirrors.into_iter().map(|mirror| mirror.position(at)).collect()
                };
                for at in [(3, 1), (0, 7), (9, 9)] {
                    let first = images(at);
                    assert!(first.contains(&at));
                    for other in &first {
                        assert_eq!(images(*other), first, "{symmetry:?} {center:?} {at:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn positions_on_a_small_sprite() {
        let images = |symmetry: Symmetry| -> Vec<(i32, i32)> {
            let mirrors = symmetry.mirrors((8, 8));
            mirrors.into_iter().map(|mirror| mirror.position((1, 0))).collect()
        };
        let off = Symmetry::default();
        assert_eq!(images(off), [(1, 0)]);
        assert_eq!(images(Symmetry { left_right: true, ..off }), [(6, 0), (1, 0)]);
        assert_eq!(images(Symmetry { top_bottom: true, ..off }), [(1, 7), (1, 0)]);
        assert_eq!(images(Symmetry { falling: true, ..off }), [(0, 1), (1, 0)]);
        assert_eq!(images(Symmetry { rising: true, ..off }), [(7, 6), (1, 0)]);
        let every = images(Symmetry { rising: true, top_bottom: true, ..off });
        assert_eq!(every.into_iter().collect::<BTreeSet<_>>().len(), 8);
    }
}
