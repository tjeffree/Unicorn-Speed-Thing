//! Reads input as late in each refresh of the screen as it safely can.
//!
//! A finished picture waits for the next refresh, and whatever is pressed meanwhile is not in it. So rather than read
//! input as soon as there is somewhere to draw, it is better to hold back and leave just enough time to draw.
//!
//! Leave too little and the picture misses its refresh, which is a stutter, and worse than a moment's delay. So the
//! time to leave comes from what frames have really taken, to the end of the graphics card's work: what the slower ones
//! take, and a good deal to spare. A miss makes it warier at once, and it is slow to forget. Where there is no time to
//! spare, or something other than the screen sets the pace, it does not hold back at all.

/// Seconds to spare, and the share of a refresh besides, as screens round off how fast they say they are. On an RTX 3080
/// one frame in 300 takes 3 ms longer than most do, and with half a millisecond less to spare than this, some miss.
const SPARE: f64 = 0.0025;
const ROUNDING: f64 = 0.02;
/// How far each frame moves what frames are thought to take: a slower one a good way up, a quicker one a little down.
const UP: f64 = 0.15;
const DOWN: f64 = 0.005;
/// What a missed refresh adds to the time left, and how many seconds that takes to wear off.
const WARIER: f64 = 0.0010;
const WARY_FOR: f64 = 300.0;
/// If asking for somewhere to draw took less than this, it was not the screen that the frame was waiting for.
const HELD_UP: f64 = 0.0003;

/// All times are in seconds.
#[derive(Debug, Default)]
pub struct Late {
    /// What the slower frames take, from reading input to being drawn. Unknown to begin with.
    takes: Option<f64>,
    wary: f64,
    /// Whether the last frame was held back.
    held_back: bool,
    pub missed: u32,
}

impl Late {
    /// How long to hold back, now that the screen is ready for another picture. `since` is how long ago it was last
    /// ready, and `waited` how long that was waited for.
    pub fn hold_back(&mut self, refresh: f64, since: f64, waited: f64) -> f64 {
        if self.held_back && since > refresh * 1.5 {
            self.missed += 1;
            self.wary = (self.wary + WARIER).min(refresh);
        }
        self.wary = (self.wary - WARIER * since / WARY_FOR).max(0.0);
        // Nothing is known yet, so to begin with it might take all the time there is.
        let leave = *self.takes.get_or_insert(refresh) + self.wary + SPARE + refresh * ROUNDING;
        let by = if waited < HELD_UP { 0.0 } else { (refresh - leave).max(0.0) };
        self.held_back = by > 0.0;
        by
    }

    /// The frame just drawn took this long. One that took more than a refresh was going to miss it whatever anybody did,
    /// so there is nothing to learn from by how much.
    pub fn drawn(&mut self, took: f64, refresh: f64) {
        self.takes = self.takes.map(|t| t + (took.min(refresh) - t) * if took > t { UP } else { DOWN });
    }

    /// Nobody is playing, or it is not wanted.
    pub fn rest(&mut self) {
        self.held_back = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws on a screen with this many refreshes a second, where each frame takes so long. Gives how old input was
    /// as each picture was shown, and the frames whose picture missed its refresh.
    fn screen(hz: f64, frames: usize, took: impl Fn(usize) -> f64) -> (Vec<f64>, Vec<usize>) {
        let refresh = 1.0 / hz;
        let mut late = Late::default();
        // Counted in refreshes, so that nothing drifts.
        let (mut ready, mut since, mut waited) = (0u64, refresh, refresh);
        let (mut ages, mut missed) = (Vec::new(), Vec::new());
        for i in 0..frames {
            let by = late.hold_back(refresh, since, waited);
            let done = by + took(i);
            late.drawn(took(i), refresh);
            let later = (done / refresh).ceil().max(1.0);
            if later > 1.0 && by > 0.0 {
                missed.push(i);
            }
            ages.push(later * refresh - by);
            (since, waited) = (later * refresh, later * refresh - done);
            ready += later as u64;
        }
        assert!(ready >= frames as u64);
        (ages, missed)
    }

    #[test]
    fn input_is_soon_only_as_old_as_it_has_to_be() {
        for hz in [30.0, 60.0, 144.0, 240.0] {
            let (ages, missed) = screen(hz, 3000, |_| 0.001);
            let (first, last) = (ages[0], ages[2999]);
            assert!((first - 1.0 / hz).abs() < 1e-6, "at {hz} Hz it begins without holding back");
            assert!(last < 0.0037 + 0.02 / hz, "at {hz} Hz input is {:.1} ms old", last * 1000.0);
            assert_eq!(missed, [0usize; 0]);
        }
    }

    #[test]
    fn slow_frames_make_it_careful() {
        // One in 400 takes 5 ms, for 40 seconds.
        let (ages, missed) = screen(144.0, 6000, |i| if i % 400 == 399 { 0.005 } else { 0.001 });
        assert!(missed.len() <= 3 && missed.iter().all(|m| *m < 2000), "missed {missed:?}");
        assert!(ages[5998] < 0.0065, "and it is still better than not trying: {}", ages[5998]);
        // Going from easy to hard for good costs a stutter or two.
        let (_, missed) = screen(144.0, 3000, |i| if i < 1500 { 0.001 } else { 0.0045 });
        assert!(missed.len() <= 3, "missed {missed:?}");
        // One that nothing could have saved is no reason to be timid.
        let (ages, _) = screen(144.0, 3000, |i| if i == 2700 { 0.022 } else { 0.001 });
        assert!(ages[2999] < 0.0055, "{}", ages[2999]);
    }

    #[test]
    fn it_leaves_well_alone_when_there_is_no_time_to_spare() {
        for took in [0.0065, 0.009, 0.030] {
            let (_, missed) = screen(144.0, 2000, |_| took);
            assert!(missed.is_empty(), "{took}: {missed:?}");
        }
        // With a frame limit, asking for somewhere to draw takes no time.
        let mut late = Late::default();
        for _ in 0..2000 {
            assert_eq!(late.hold_back(1.0 / 144.0, 1.0 / 60.0, 0.0001), 0.0);
            late.drawn(0.001, 1.0 / 144.0);
        }
        assert_eq!(late.missed, 0, "a frame it did not hold back is not its fault");
    }
}
