//! Finds out how many connections are worth it for one download.
//!
//! It starts with a few and adds more for as long as that makes the download
//! noticeably faster. A step that does not pay off is taken back and tried
//! again later, because networks change.

use crate::segments::MIN_SPLIT;

/// Where a download starts when nothing is known about its server: what was
/// the fixed default before, so short downloads lose nothing.
const FIRST: u32 = 8;
/// A step has to gain this much to count.
const GAIN: f64 = 1.08;
/// Intervals to wait before trying again after a step that did not help.
const HOLD: u32 = 8;

#[derive(Debug)]
pub struct Controller {
    target: u32,
    max: u32,
    /// Speed before the last step.
    base: f64,
    /// Target to go back to if the running step does not help.
    probing: Option<u32>,
    hold: u32,
    /// The first interval only shows connections that are still warming up.
    warm: bool,
}

/// Small files do not get more connections than they have room for.
pub fn size_cap(total: Option<u64>, max: u32) -> u32 {
    match total {
        Some(total) => (total / (2 * MIN_SPLIT)).clamp(1, max.max(1).into()) as u32,
        None => 1,
    }
}

impl Controller {
    /// `known` is what worked for this server before.
    pub fn new(total: Option<u64>, max: u32, known: Option<u32>) -> Self {
        let max = size_cap(total, max);
        let target = known.unwrap_or(FIRST).clamp(1, max);
        Self { target, max, base: 0.0, probing: None, hold: 0, warm: false }
    }

    pub fn target(&self) -> u32 {
        self.target
    }

    /// The server has turned a connection away.
    pub fn throttled(&mut self, still_open: u32) {
        self.max = still_open.max(1);
        self.target = self.target.min(self.max);
        self.probing = None;
        self.hold = HOLD;
    }

    /// Takes the average speed of the last interval and returns how many
    /// connections there should be. `limited` means a speed limit is in the
    /// way, so more connections could not show what they are worth.
    pub fn observe(&mut self, rate: f64, limited: bool) -> u32 {
        if !std::mem::replace(&mut self.warm, true) {
            return self.target;
        }
        if limited {
            if let Some(back) = self.probing.take() {
                self.target = back.min(self.max);
            }
            return self.target;
        }
        if let Some(back) = self.probing.take() {
            if rate >= self.base * GAIN {
                self.step_up(rate);
            } else {
                self.target = back.min(self.max);
                self.hold = HOLD;
            }
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.step_up(rate);
        }
        self.target
    }

    fn step_up(&mut self, rate: f64) {
        if self.target < self.max {
            self.probing = Some(self.target);
            self.base = rate;
            self.target = (self.target + (self.target / 2).max(1)).min(self.max);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MB: u64 = 1024 * 1024;

    /// Runs against a server that gives `each` per connection up to `line`.
    fn settle(each: f64, line: f64, max: u32) -> u32 {
        let mut c = Controller::new(Some(1024 * MB), max, None);
        let mut seen = Vec::new();
        for _ in 0..60 {
            let rate = (f64::from(c.target()) * each).min(line);
            seen.push(c.observe(rate, false));
        }
        // The value it rests at, not the one it is probing with.
        let mut sorted = seen[30..].to_vec();
        sorted.sort_unstable();
        sorted[sorted.len() / 2]
    }

    #[test]
    fn small_files_get_few_connections() {
        assert_eq!(size_cap(Some(200_000), 16), 1);
        assert_eq!(size_cap(Some(4 * MB), 16), 4);
        assert_eq!(size_cap(Some(1024 * MB), 16), 16);
        assert_eq!(size_cap(None, 16), 1);
        assert_eq!(Controller::new(Some(2 * MB), 16, Some(12)).target(), 2);
    }

    #[test]
    fn grows_as_long_as_it_pays_off() {
        assert_eq!(settle(1e6, 1e9, 16), 16, "a server that limits each connection");
        let shared = settle(10e6, 40e6, 32);
        assert_eq!(shared, 8, "a full line needs no more");
        assert_eq!(settle(50e6, 20e6, 32), 8);
    }

    #[test]
    fn respects_a_server_that_turns_connections_away() {
        let mut c = Controller::new(Some(1024 * MB), 16, None);
        c.throttled(2);
        for _ in 0..40 {
            assert!(c.observe(1e6, false) <= 2);
        }
    }

    #[test]
    fn does_not_probe_under_a_speed_limit() {
        let mut c = Controller::new(Some(1024 * MB), 16, None);
        for _ in 0..20 {
            assert_eq!(c.observe(1e6, true), 8);
        }
    }
}
