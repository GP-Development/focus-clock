//! The simulation clock for "time travel": real time by default, or accelerated / reversed / paused / jumped.

/// Steps of the rate ladder, simulated seconds per real second (`] ` goes up, `[` goes down; sign = direction).
pub const RATE_STEPS: [f64; 9] = [
    1.0,
    60.0,
    3_600.0,
    86_400.0,
    604_800.0,
    2_629_800.0,
    31_557_600.0,
    315_576_000.0,
    3_155_760_000.0,
];

/// Furthest simulated Unix time either way (about ±3 000 years — beyond this the ephemeris series are meaningless).
pub const MAX_ABS_UNIX_S: f64 = 1.0e11;

/// The simulation clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimClock {
    /// Simulated Unix time, seconds.
    pub unix_s: f64,
    /// Simulated seconds per real second (negative = backwards).
    pub rate: f64,
    /// `true` = tracks the real clock exactly.
    pub live: bool,
    /// `false` = frozen.
    pub playing: bool,
}

impl SimClock {
    /// A live clock at `now`.
    #[must_use]
    pub fn live(now_unix_s: f64) -> Self {
        Self {
            unix_s: now_unix_s,
            rate: 1.0,
            live: true,
            playing: true,
        }
    }

    /// Advances one frame. `real_now` is the real Unix time, `dt` the real seconds since the previous frame.
    pub fn update(&mut self, real_now: f64, dt: f64) {
        if self.live {
            self.unix_s = real_now;
        } else if self.playing {
            self.unix_s += dt.clamp(0.0, 0.5) * self.rate;
        }
        self.unix_s = if self.unix_s.is_finite() {
            self.unix_s.clamp(-MAX_ABS_UNIX_S, MAX_ABS_UNIX_S)
        } else {
            real_now
        };
    }

    /// Back to real time.
    pub fn reset(&mut self, real_now: f64) {
        *self = Self::live(real_now);
    }

    /// Pause/resume (leaves live mode).
    pub fn toggle_play(&mut self) {
        self.live = false;
        self.playing = !self.playing;
    }

    /// Faster (`+1`) or slower (`-1`) along the ladder; crossing zero reverses direction.
    pub fn step_rate(&mut self, dir: i32) {
        let was_live = self.live;
        self.live = false;
        if was_live {
            self.playing = true;
        }
        let cur = self.rate;
        let mag = cur.abs();
        let idx = RATE_STEPS
            .iter()
            .position(|r| (*r - mag).abs() < 1e-9)
            .unwrap_or(0);
        let forward = cur >= 0.0;
        let up = (dir > 0) == forward; // moving away from 1×?
        self.rate = if up {
            let next = RATE_STEPS[(idx + 1).min(RATE_STEPS.len() - 1)];
            if forward { next } else { -next }
        } else if idx == 0 {
            -cur.signum() // through ±1× reverses
        } else {
            let prev = RATE_STEPS[idx - 1];
            if forward { prev } else { -prev }
        };
        if self.rate == 0.0 || !self.rate.is_finite() {
            self.rate = 1.0;
        }
    }

    /// Jumps by `seconds`.
    pub fn jump(&mut self, seconds: f64) {
        if seconds.is_finite() {
            self.live = false;
            self.unix_s = (self.unix_s + seconds).clamp(-MAX_ABS_UNIX_S, MAX_ABS_UNIX_S);
        }
    }

    /// `LIVE`, `PAUSED`, `+1 DAY/S`, … for the HUD.
    #[must_use]
    pub fn label(&self) -> String {
        if self.live {
            return "LIVE".to_owned();
        }
        if !self.playing {
            return "PAUSED".to_owned();
        }
        let m = self.rate.abs();
        let (v, u) = match m {
            m if m < 60.0 => (m, "SEC"),
            m if m < 3_600.0 => (m / 60.0, "MIN"),
            m if m < 86_400.0 => (m / 3_600.0, "HR"),
            m if m < 2_629_800.0 => (m / 86_400.0, "DAY"),
            m if m < 31_557_600.0 => (m / 2_629_800.0, "MON"),
            m => (m / 31_557_600.0, "YR"),
        };
        format!("{}{v:.0} {u}/S", if self.rate < 0.0 { "−" } else { "+" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_clock_tracks_real_time() {
        let mut c = SimClock::live(100.0);
        c.update(105.0, 5.0);
        assert_eq!(c.unix_s, 105.0);
        assert_eq!(c.label(), "LIVE");
    }

    #[test]
    fn rate_ladder_goes_up_down_and_reverses_through_realtime() {
        let mut c = SimClock::live(0.0);
        c.step_rate(1);
        assert_eq!((c.live, c.rate), (false, 60.0));
        c.step_rate(1);
        assert_eq!(c.rate, 3_600.0);
        c.step_rate(-1);
        c.step_rate(-1);
        assert_eq!(c.rate, 1.0);
        c.step_rate(-1);
        assert_eq!(c.rate, -1.0, "slowing below 1× reverses");
        c.step_rate(-1);
        assert_eq!(c.rate, -60.0, "reverse speeds up as we keep going");
        c.step_rate(1);
        assert_eq!(c.rate, -1.0);
        for _ in 0..30 {
            c.step_rate(1);
        }
        assert!(c.rate.abs() <= RATE_STEPS[RATE_STEPS.len() - 1] && c.rate != 0.0);
    }

    #[test]
    fn accelerated_time_advances_and_pause_freezes() {
        let mut c = SimClock::live(0.0);
        c.step_rate(1);
        c.step_rate(1); // 3600 ×
        c.update(10.0, 0.5);
        assert!((c.unix_s - 1_800.0).abs() < 1e-9);
        c.toggle_play();
        let t = c.unix_s;
        c.update(11.0, 0.5);
        assert_eq!(c.unix_s, t);
        assert_eq!(c.label(), "PAUSED");
        c.reset(50.0);
        assert!(c.live && c.unix_s == 50.0);
    }

    #[test]
    fn time_is_bounded_and_non_finite_input_is_survivable() {
        let mut c = SimClock::live(0.0);
        c.jump(1.0e30);
        assert!(c.unix_s <= MAX_ABS_UNIX_S);
        c.jump(f64::NAN);
        c.unix_s = f64::NAN;
        c.update(7.0, 0.1);
        assert_eq!(c.unix_s, 7.0);
        c.live = false;
        c.rate = 3.1e9;
        for _ in 0..10_000 {
            c.update(0.0, 0.5);
        }
        assert!(c.unix_s <= MAX_ABS_UNIX_S);
    }

    #[test]
    fn labels_are_human() {
        let mut c = SimClock::live(0.0);
        c.step_rate(1);
        assert_eq!(c.label(), "+1 MIN/S");
        c.step_rate(1);
        c.step_rate(1);
        assert_eq!(c.label(), "+1 DAY/S");
        c.rate = -c.rate;
        assert_eq!(c.label(), "−1 DAY/S");
    }
}
