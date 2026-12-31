//! Keeping a shaky hand from showing in what it draws.

/// Closer than that, in pixels, the pen is where it should be.
const THERE: f64 = 0.02;

/// A pen that is pulled along behind the hand, which evens out small movements.
#[derive(Clone, Copy, Debug, Default)]
pub struct Steady {
    pen: (f64, f64),
    hand: (f64, f64),
}

impl Steady {
    /// Puts the pen down.
    pub fn start(&mut self, at: (f64, f64)) {
        *self = Self { pen: at, hand: at };
    }

    /// Goes on for some `time`, in which the hand moves evenly to another place.
    /// The pen stays about as far behind as the hand gets during the `delay`,
    /// both in seconds. How often this is called makes no difference.
    pub fn follow(&mut self, hand: (f64, f64), time: f64, delay: f64) {
        if time > 0.0 {
            let left = if delay > 0.0 { (-time / delay).exp() } else { 0.0 };
            let step = |pen: f64, from: f64, to: f64| {
                let behind = (to - from) / time * delay;
                to - behind + (pen - from + behind) * left
            };
            self.pen = (
                step(self.pen.0, self.hand.0, hand.0),
                step(self.pen.1, self.hand.1, hand.1),
            );
        }
        self.hand = hand;
        let (x, y) = (hand.0 - self.pen.0, hand.1 - self.pen.1);
        if x.hypot(y) < THERE {
            self.pen = hand;
        }
    }

    pub fn pen(&self) -> (f64, f64) {
        self.pen
    }

    /// Whether the pen still has some way to go.
    pub fn is_behind(&self) -> bool {
        self.pen != self.hand
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Follows a hand for a second.
    fn followed(rate: i32, delay: f64, hand: impl Fn(f64) -> (f64, f64)) -> Vec<(f64, f64)> {
        let mut steady = Steady::default();
        steady.start(hand(0.0));
        let step = 1.0 / f64::from(rate);
        let pens = (1..=rate).map(|i| {
            steady.follow(hand(f64::from(i) * step), step, delay);
            steady.pen()
        });
        pens.collect()
    }

    #[test]
    fn shaking_is_evened_out() {
        let shaky = |t: f64| (100.0 * t, 3.0 * (60.0 * t).sin());
        let off = |delay| followed(120, delay, shaky).iter().map(|pen| pen.1.abs()).fold(0.0, f64::max);
        assert!(off(0.0) > 2.9);
        assert!(off(0.15) < 0.7, "{}", off(0.15));
        assert!(off(0.4) < off(0.15));
    }

    #[test]
    fn it_does_not_depend_on_how_often_the_hand_is_seen() {
        let even = |t: f64| (200.0 * t, 80.0 * t);
        let ends = [30, 60, 240].map(|rate| *followed(rate, 0.15, even).last().unwrap());
        for end in ends {
            assert!((end.0 - ends[0].0).abs() < 1e-6 && (end.1 - ends[0].1).abs() < 1e-6);
        }
        // As far behind as the hand gets in that time.
        assert!((200.0 - ends[0].0 - 30.0).abs() < 0.1);
    }

    #[test]
    fn the_pen_catches_up_with_a_hand_that_rests() {
        let mut steady = Steady::default();
        steady.start((0.0, 0.0));
        steady.follow((50.0, 0.0), 0.02, 0.1);
        assert!(steady.is_behind());
        let mut last = steady.pen().0;
        for _ in 0..100 {
            steady.follow((50.0, 0.0), 0.02, 0.1);
            assert!(steady.pen().0 >= last && steady.pen().0 <= 50.0);
            last = steady.pen().0;
        }
        assert_eq!((steady.pen(), steady.is_behind()), ((50.0, 0.0), false));
    }
}
