//! Keeps the game on its fixed 60 Hz tick while drawing as often as wanted.
//!
//! Each pass of the main loop asks how many game ticks are due (usually 0
//! or 1 when drawing faster than 60 fps), runs them, then draws with
//! `alpha`, the fraction of the next tick already elapsed, so the 3D views
//! can place the camera and characters between ticks.
use std::time::{Duration, Instant};

/// The arcade game's tick, as the original window loop ran it.
pub const TICK_HZ: f64 = 60.0;
/// Most ticks run in one pass; beyond this the game slows rather than
/// freezing the window while it catches up.
pub const MAX_CATCH_UP: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameCap {
    Unlimited,
    Fps(f64),
}

impl FrameCap {
    /// Reads `--fps unlimited` or `--fps N` (0 also means unlimited).
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let Some(i) = args.iter().position(|a| a == "--fps") else {
            return Ok(Self::Unlimited);
        };
        let value = args.get(i + 1).ok_or("--fps needs unlimited or a number")?;
        if value.eq_ignore_ascii_case("unlimited") {
            return Ok(Self::Unlimited);
        }
        match value.parse::<f64>() {
            Ok(n) if n == 0.0 => Ok(Self::Unlimited),
            Ok(n) if (1.0..=10_000.0).contains(&n) => Ok(Self::Fps(n)),
            _ => Err(format!("--fps needs unlimited or a number from 1 to 10000, not {value}")),
        }
    }
}

pub struct FrameClock {
    tick: Duration,
    acc: Duration,
    last: Instant,
    cap: FrameCap,
    next_frame: Instant,
}

impl FrameClock {
    pub fn new(cap: FrameCap, now: Instant) -> Self {
        Self { tick: Duration::from_secs_f64(1.0 / TICK_HZ), acc: Duration::ZERO, last: now, cap, next_frame: now }
    }

    pub fn set_cap(&mut self, cap: FrameCap) {
        self.cap = cap;
    }

    pub fn tick_seconds(&self) -> f32 {
        self.tick.as_secs_f32()
    }

    /// Adds the time since the last call and returns how many ticks to run now.
    pub fn ticks_due(&mut self, now: Instant) -> u32 {
        self.acc += now.saturating_duration_since(self.last);
        self.last = now;
        let mut due = 0;
        while self.acc >= self.tick {
            self.acc -= self.tick;
            due += 1;
        }
        if due > MAX_CATCH_UP {
            // Too far behind (a stall or a slow frame): drop the backlog.
            due = MAX_CATCH_UP;
            self.acc = Duration::ZERO;
        }
        due
    }

    /// How far into the next tick the drawn frame is, from 0 to 1.
    pub fn alpha(&self) -> f32 {
        (self.acc.as_secs_f64() / self.tick.as_secs_f64()).clamp(0.0, 1.0) as f32
    }

    /// With a frame cap, waits until the next frame is due.
    pub fn wait_for_next_frame(&mut self) {
        let FrameCap::Fps(fps) = self.cap else { return };
        let period = Duration::from_secs_f64(1.0 / fps);
        self.next_frame += period;
        let now = Instant::now();
        if self.next_frame < now {
            // Running behind: start the schedule again from now.
            self.next_frame = now;
            return;
        }
        loop {
            let remaining = self.next_frame.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            // Sleep for most of it (sleep is coarse on Windows), spin the rest.
            if remaining > Duration::from_millis(2) {
                std::thread::sleep(remaining - Duration::from_millis(1));
            } else {
                std::hint::spin_loop();
            }
        }
    }
}

/// Counts drawn frames and game ticks over half-second windows.
pub struct FpsMeter {
    start: Instant,
    frames: u32,
    ticks: u32,
    pub fps: f64,
    pub tps: f64,
}

impl FpsMeter {
    pub fn new(now: Instant) -> Self {
        Self { start: now, frames: 0, ticks: 0, fps: 0.0, tps: 0.0 }
    }

    /// Records one drawn frame and the ticks run for it. Returns true when
    /// the numbers were just refreshed.
    pub fn frame(&mut self, ticks: u32, now: Instant) -> bool {
        self.frames += 1;
        self.ticks += ticks;
        let elapsed = now.saturating_duration_since(self.start).as_secs_f64();
        if elapsed < 0.5 {
            return false;
        }
        self.fps = self.frames as f64 / elapsed;
        self.tps = self.ticks as f64 / elapsed;
        self.start = now;
        self.frames = 0;
        self.ticks = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn fps_flag_reads_unlimited_or_a_number() {
        assert_eq!(FrameCap::parse(&args(&[])).unwrap(), FrameCap::Unlimited);
        assert_eq!(FrameCap::parse(&args(&["--fps", "unlimited"])).unwrap(), FrameCap::Unlimited);
        assert_eq!(FrameCap::parse(&args(&["--fps", "0"])).unwrap(), FrameCap::Unlimited);
        assert_eq!(FrameCap::parse(&args(&["--fps", "144"])).unwrap(), FrameCap::Fps(144.0));
        assert!(FrameCap::parse(&args(&["--fps", "fast"])).is_err());
        assert!(FrameCap::parse(&args(&["--fps"])).is_err());
    }

    #[test]
    fn game_ticks_stay_at_60_hz_however_often_frames_are_drawn() {
        let start = Instant::now();
        for frame_hz in [30.0, 60.0, 144.0, 1000.0] {
            let mut clock = FrameClock::new(FrameCap::Unlimited, start);
            let mut ticks = 0;
            let frames = (frame_hz * 10.0) as u32;
            for f in 1..=frames {
                let now = start + Duration::from_secs_f64(f as f64 / frame_hz);
                ticks += clock.ticks_due(now);
                assert!((0.0..=1.0).contains(&clock.alpha()));
            }
            // Ten seconds at 60 Hz, give or take one tick of rounding.
            assert!((599..=600).contains(&ticks), "{frame_hz} fps ran {ticks} ticks");
        }
    }

    #[test]
    fn a_long_stall_runs_a_few_ticks_then_drops_the_rest() {
        let start = Instant::now();
        let mut clock = FrameClock::new(FrameCap::Unlimited, start);
        assert_eq!(clock.ticks_due(start + Duration::from_secs(2)), MAX_CATCH_UP);
        assert_eq!(clock.alpha(), 0.0);
        assert_eq!(clock.ticks_due(start + Duration::from_secs(2) + Duration::from_millis(17)), 1);
    }

    #[test]
    fn alpha_shows_progress_into_the_next_tick() {
        let start = Instant::now();
        let mut clock = FrameClock::new(FrameCap::Unlimited, start);
        assert_eq!(clock.ticks_due(start + Duration::from_secs_f64(1.5 / 60.0)), 1);
        assert!((clock.alpha() - 0.5).abs() < 0.01);
    }
}
