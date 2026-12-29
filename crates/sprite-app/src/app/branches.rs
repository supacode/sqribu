//! The lines beside the undo steps that show which of them belong together.
//!
//! The way to the present state and on from there is a straight line at the left.
//! Other branches leave it to the right, each where it was made. A line that goes
//! past other rows belongs to the state that it came from, so whatever leaves it
//! there was made from that one too. This way, trying many things from one state
//! takes no more room than trying two.

use eframe::egui::{Color32, Pos2, Rangef, Stroke, Ui, epaint::QuadraticBezierShape, pos2};
use sprite_core::Branches;

use super::theme;

/// How far lines are apart, and what they all may take at most.
const GAP: f32 = 11.0;
const MOST: f32 = 66.0;

/// Steps that follow each other in one line.
#[derive(Debug, PartialEq, Eq)]
struct Line {
    lane: usize,
    /// The rows of the first and the last step in it.
    first: usize,
    last: usize,
    /// Where it leaves another line: the row, and the lane there. If the row is
    /// before the first step, it is that of the state the step was made from.
    leaves: Option<(usize, usize)>,
}

impl Line {
    /// The rows that it goes through.
    fn start(&self) -> usize {
        self.leaves.map_or(self.first, |(row, _)| row)
    }
}

pub(super) struct Lines {
    lines: Vec<Line>,
    /// The lane of each row.
    lanes: Vec<usize>,
    count: usize,
}

impl Lines {
    pub(super) fn new(branches: &Branches) -> Self {
        let Branches { origins, way } = branches;
        let rows = origins.len();
        // The last state made from each, and the one in the same line.
        let mut latest = vec![None; rows];
        (1..rows).for_each(|row| latest[origins[row]] = Some(row));
        let mut next = latest.clone();
        (1..rows).filter(|row| way[*row]).for_each(|row| next[origins[row]] = Some(row));

        let mut starts: Vec<(usize, usize)> = vec![(0, 0)];
        for row in (1..rows).filter(|row| next[origins[*row]] != Some(*row)) {
            let from = origins[row];
            // The last one made from a state may need a line of its own, which
            // those between can leave.
            let alone = latest[from] == Some(row);
            starts.push((if alone { from } else { row }, row));
        }
        starts.sort_unstable();

        let mut lanes = vec![0; rows];
        // The last row that is taken in each lane.
        let mut taken: Vec<usize> = Vec::new();
        let mut lines: Vec<Line> = Vec::new();
        for (start, first) in starts {
            let lane = match taken.iter().position(|last| *last < start) {
                Some(lane) => lane,
                None => taken.len(),
            };
            let mut last = first;
            lanes[first] = lane;
            while let Some(row) = next[last] {
                lanes[row] = lane;
                last = row;
            }
            if lane == taken.len() {
                taken.push(0);
            }
            // Nothing else goes where the present way is, also after its end.
            taken[lane] = if lane == 0 { rows } else { last };
            let leaves = (first > 0).then(|| {
                let from = origins[first];
                // Past the next step in the same line, only the other one is left.
                let passed = start == first && next[from].is_some_and(|next| next < first);
                let other = latest[from].filter(|_| passed);
                (start, other.map_or(lanes[from], |row| lanes[row]))
            });
            lines.push(Line { lane, first, last, leaves });
        }
        Self { lines, lanes, count: taken.len() }
    }

    fn gap(&self) -> f32 {
        GAP.min(MOST / self.count as f32)
    }

    pub(super) fn width(&self) -> f32 {
        self.gap() * self.count as f32
    }

    /// Draws them for some rows of a list, whose first row begins at `corner`.
    pub(super) fn paint(&self, ui: &Ui, corner: Pos2, height: f32, rows: std::ops::Range<usize>, current: usize) {
        let painter = ui.painter();
        let (strong, weak) = (theme::colors().text, theme::colors().muted);
        let x = |lane: usize| corner.x + self.gap() * (lane as f32 + 0.5);
        let y = |row: usize| corner.y + height * (row as f32 + 0.5);
        let stroke = |color: Color32| Stroke::new(1.5, color);
        for line in self.lines.iter().filter(|line| line.start() < rows.end && line.last >= rows.start) {
            let mut top = y(line.first);
            if let Some((row, lane)) = line.leaves {
                let (from, bend, to) = if row == line.first {
                    let (x0, x1) = (x(lane), x(line.lane));
                    (pos2(x0, y(row) - height / 2.0), pos2(x0, y(row)), pos2(x1, y(row)))
                } else {
                    let (x0, x1) = (x(lane), x(line.lane));
                    top = y(row) + height / 2.0;
                    (pos2(x0, y(row)), pos2(x1, y(row)), pos2(x1, top))
                };
                painter.add(QuadraticBezierShape::from_points_stroke([from, bend, to], false, Color32::TRANSPARENT, stroke(weak)));
            }
            painter.vline(x(line.lane), Rangef::new(top, y(line.last)), stroke(weak));
        }
        // Over the others, what led here.
        painter.vline(x(0), Rangef::new(y(0), y(current)), stroke(strong));
        for row in rows {
            let led_here = self.lanes[row] == 0 && row <= current;
            let radius = if row == current { 4.0 } else { 2.5 };
            painter.circle_filled(pos2(x(self.lanes[row]), y(row)), radius, if led_here { strong } else { weak });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the ways that lead to one state and on from there to the last ones.
    fn lines(origins: &[usize], current: usize) -> Lines {
        let mut way = vec![false; origins.len()];
        let mut row = current;
        while row > 0 {
            way[row] = true;
            row = origins[row];
        }
        way[0] = true;
        row = current;
        while let Some(next) = (row + 1..origins.len()).rev().find(|next| origins[*next] == row) {
            way[next] = true;
            row = next;
        }
        Lines::new(&Branches { origins: origins.to_vec(), way })
    }

    #[test]
    fn lines_share_lanes() {
        // Four tries from the first step, the last of which is there now.
        let origins = [0, 0, 1, 2, 1, 1, 5, 1];
        assert_eq!(lines(&origins, 7).lanes, [0, 0, 1, 1, 1, 1, 1, 0]);
        // Going to the first one takes a line for the last, which others leave.
        let first = lines(&origins, 3);
        assert_eq!(first.lanes, [0, 0, 0, 0, 2, 2, 2, 1]);
        assert_eq!(first.lines[1], Line { lane: 1, first: 7, last: 7, leaves: Some((1, 0)) });
        assert_eq!(first.lines[2], Line { lane: 2, first: 4, last: 4, leaves: Some((4, 1)) });
        assert_eq!((first.count, first.width()), (3, 33.0));
        // However many there are.
        let many: Vec<usize> = (0..200).map(|row| usize::from(row > 1)).collect();
        assert!([2, 50, 199].iter().all(|current| lines(&many, *current).count <= 3));
    }

    #[test]
    fn lines_never_run_over_each_other() {
        let mut number = 7_u64;
        let mut roll = |sides: usize| {
            number = number.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (number >> 33) as usize % sides
        };
        for count in 2..60 {
            let mut origins = vec![0];
            (1..count).for_each(|row| origins.push(if roll(3) > 0 { row - 1 } else { roll(row) }));
            let all = lines(&origins, roll(count));
            for (index, line) in all.lines.iter().enumerate() {
                for other in &all.lines[..index] {
                    let apart = line.start() > other.last || other.start() > line.last;
                    assert!(line.lane != other.lane || apart, "{line:?} {other:?}");
                }
                let Some((row, lane)) = line.leaves else {
                    assert_eq!((line.lane, line.first), (0, 0));
                    continue;
                };
                // Where it begins, the other line belongs to the state it is from.
                let from = origins[line.first];
                let to = (from + 1..count).filter(|next| origins[*next] == from && all.lanes[*next] == lane).max();
                assert!(row == from || to.is_some_and(|to| from < row && row < to), "{line:?} {origins:?}");
            }
            // Only the way itself is at the left.
            let first = &all.lines[0];
            assert!(all.lines[1..].iter().all(|line| line.lane > 0 && line.lane < all.count) && first.leaves.is_none());
        }
    }
}
