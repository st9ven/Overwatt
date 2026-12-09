//! Performance mode decision logic.
//!
//! Pure and hardware-free, like [`crate::eco`]: it receives measurements and
//! returns what to do; [`crate::control`] applies it.
//!
//! Rules (see SAFETY.md):
//! - Within the manufacturer's range: the limit only goes up to the highest value
//!   the driver accepts for this card, never above it, and never below the limit
//!   that was active before the session.
//! - Temperature first: at [`PERF_TEMP_LIMIT_C`] the normal limit comes back on
//!   that very sample, and stays for at least [`COOLDOWN_S`] and until the GPU has
//!   cooled to [`RESUME_C`].
//! - No temperature reading, no raise: if the sensor cannot be read, the GPU runs
//!   at its normal limit.
//! - No game, no raise: without frame-rate data the GPU runs at its normal limit.
//! - Nothing else: voltage, clocks and fans are never touched; the card's own
//!   protections stay fully in charge.

use crate::eco::{Action, Limits};
use serde::{Deserialize, Serialize};

/// GPU temperature (°C) at which the normal limit comes back immediately.
pub const PERF_TEMP_LIMIT_C: f64 = 80.0;
/// After a temperature restore, raise again only once the GPU is this cool.
pub const RESUME_C: f64 = 74.0;
/// After a temperature restore, keep the normal limit at least this long (session seconds).
pub const COOLDOWN_S: f64 = 60.0;
/// A raise smaller than this (W) is not worth changing a setting for.
const MIN_GAIN_W: f64 = 2.0;

/// Statistics kept for the session summary.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PerfStats {
    /// Limit active before the session (W).
    pub normal_w: f64,
    /// Highest limit the driver accepts (W): the limit used while raised.
    pub raised_w: f64,
    /// Number of limit changes applied.
    pub changes: u32,
    /// Times the normal limit came back because the GPU reached the temperature limit.
    pub thermal_restores: u32,
    pub max_temp_c: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct PerfController {
    limits: Limits,
    raised: bool,
    /// Set after a temperature restore: no raise before this session time.
    cooldown_until: Option<f64>,
    stats: PerfStats,
}

impl PerfController {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            raised: false,
            cooldown_until: None,
            stats: PerfStats {
                normal_w: limits.ceiling_w,
                raised_w: limits.max_w.max(limits.ceiling_w),
                ..Default::default()
            },
        }
    }

    /// True when the driver allows more than the normal limit at all.
    pub fn can_raise(&self) -> bool {
        self.limits.max_w >= self.limits.ceiling_w + MIN_GAIN_W
    }

    pub fn is_raised(&self) -> bool {
        self.raised
    }

    pub fn current_w(&self) -> f64 {
        if self.raised {
            self.stats.raised_w
        } else {
            self.limits.ceiling_w
        }
    }

    pub fn stats(&self) -> &PerfStats {
        &self.stats
    }

    fn normal(&mut self) -> Action {
        if !self.raised {
            return Action::None;
        }
        self.raised = false;
        self.stats.changes += 1;
        Action::Restore
    }

    /// Decide what to do after a sample at session time `t`.
    pub fn update(&mut self, t: f64, fps: Option<f64>, temp_c: Option<f64>) -> Action {
        // Cannot watch the temperature: do not raise anything.
        let Some(temp) = temp_c.filter(|c| c.is_finite() && *c > 0.0) else {
            return self.normal();
        };
        self.stats.max_temp_c = Some(self.stats.max_temp_c.map_or(temp, |m| m.max(temp)));

        // Temperature first.
        if temp >= PERF_TEMP_LIMIT_C {
            self.cooldown_until = Some(t + COOLDOWN_S);
            if self.raised {
                self.stats.thermal_restores += 1;
            }
            return self.normal();
        }
        if let Some(until) = self.cooldown_until {
            if t < until || temp > RESUME_C {
                return self.normal();
            }
            self.cooldown_until = None;
        }

        // No game presenting frames, or nothing to gain: normal limit.
        if !fps.is_some_and(|f| f.is_finite() && f > 0.0) || !self.can_raise() {
            return self.normal();
        }
        if self.raised {
            return Action::None;
        }
        self.raised = true;
        self.stats.changes += 1;
        Action::Set(self.stats.raised_w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        min_w: 100.0,
        ceiling_w: 225.0,
        max_w: 248.0,
    };

    #[test]
    fn raises_to_driver_maximum_while_gaming() {
        let mut c = PerfController::new(LIMITS);
        assert_eq!(c.update(0.0, Some(150.0), Some(65.0)), Action::Set(248.0));
        assert_eq!(c.update(1.0, Some(150.0), Some(66.0)), Action::None);
        assert!(c.is_raised());
        assert_eq!(c.current_w(), 248.0);
    }

    #[test]
    fn no_game_means_normal_limit() {
        let mut c = PerfController::new(LIMITS);
        assert_eq!(c.update(0.0, None, Some(50.0)), Action::None);
        c.update(1.0, Some(100.0), Some(60.0));
        assert_eq!(c.update(2.0, None, Some(60.0)), Action::Restore);
    }

    #[test]
    fn missing_temperature_never_raises() {
        let mut c = PerfController::new(LIMITS);
        assert_eq!(c.update(0.0, Some(150.0), None), Action::None);
        c.update(1.0, Some(150.0), Some(60.0));
        assert_eq!(c.update(2.0, Some(150.0), Some(f64::NAN)), Action::Restore);
    }

    #[test]
    fn temperature_limit_restores_and_cools_down() {
        let mut c = PerfController::new(LIMITS);
        c.update(0.0, Some(150.0), Some(70.0));
        assert_eq!(c.update(1.0, Some(150.0), Some(80.0)), Action::Restore);
        assert_eq!(c.stats().thermal_restores, 1);
        // Cool already, but still inside the cooldown window.
        assert_eq!(c.update(30.0, Some(150.0), Some(70.0)), Action::None);
        assert!(!c.is_raised());
        // Window over, but not cool enough yet.
        assert_eq!(c.update(62.0, Some(150.0), Some(76.0)), Action::None);
        // Window over and cool: raise again.
        assert_eq!(c.update(63.0, Some(150.0), Some(73.0)), Action::Set(248.0));
        assert_eq!(c.stats().max_temp_c, Some(80.0));
    }

    #[test]
    fn hot_from_the_start_never_raises() {
        let mut c = PerfController::new(LIMITS);
        for t in 0..10 {
            assert_eq!(
                c.update(f64::from(t), Some(150.0), Some(82.0)),
                Action::None
            );
        }
        assert_eq!(c.stats().changes, 0);
    }

    #[test]
    fn nothing_to_raise_does_nothing() {
        let mut c = PerfController::new(Limits {
            max_w: 225.0,
            ..LIMITS
        });
        assert!(!c.can_raise());
        assert_eq!(c.update(0.0, Some(150.0), Some(60.0)), Action::None);
        assert_eq!(c.stats().changes, 0);
    }
}
