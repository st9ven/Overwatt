//! Eco mode decision logic.
//!
//! Pure and hardware-free: it receives measurements and returns what to do.
//! Applying the decision is the job of [`crate::control`], the only module
//! allowed to change GPU state. Keeping the two apart lets every rule below be
//! unit-tested without a GPU.
//!
//! Rules (see SAFETY.md):
//! - Lower only: the limit never goes above the ceiling (the limit that was
//!   active before eco mode started) nor below the driver minimum.
//! - Performance first: if FPS falls below the target, full power is restored
//!   on that very sample, and the limit that caused it becomes a floor.
//! - No game, no eco: without frame-rate data the GPU runs at full power.

use serde::{Deserialize, Serialize};

/// FPS below `target × this` restores full power immediately.
const RESTORE_BELOW: f64 = 1.03;
/// FPS between the restore line and `target × this` raises the limit gently.
const RAISE_BELOW: f64 = 1.10;
/// FPS above `target × this` lowers the limit.
const LOWER_ABOVE: f64 = 1.25;
/// Aim for this much headroom above the target when lowering.
const AIM: f64 = 1.15;
/// Minimum time between two adjustments, in session seconds.
const MIN_INTERVAL_S: f64 = 1.0;
const MIN_STEP_W: f64 = 3.0;
const MAX_STEP_W: f64 = 20.0;
const RAISE_STEP_W: f64 = 5.0;
/// After a performance restore, never go within this many watts of the limit that caused it.
const FLOOR_MARGIN_W: f64 = 10.0;

/// Power limits that bound eco mode, in watts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    /// Lowest limit the driver accepts.
    pub min_w: f64,
    /// Limit active before the session started; eco never goes above it.
    pub ceiling_w: f64,
    /// Highest limit the driver accepts; only performance mode goes up to it.
    #[serde(default)]
    pub max_w: f64,
}

/// What the controller wants done after a sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    None,
    /// Apply this limit (always within `[min_w, ceiling_w]`).
    Set(f64),
    /// Go back to the ceiling (the user's original limit).
    Restore,
}

/// Statistics kept for the session summary.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EcoStats {
    pub ceiling_w: f64,
    pub lowest_limit_w: Option<f64>,
    /// Number of limit changes applied.
    pub changes: u32,
    /// Times full power was restored because FPS fell below the target.
    pub performance_restores: u32,
}

#[derive(Debug, Clone)]
pub struct EcoController {
    target_fps: f64,
    limits: Limits,
    /// Limit currently applied; equal to the ceiling when nothing is lowered.
    current_w: f64,
    /// Never lower below this (raised after each performance restore).
    floor_w: f64,
    last_change_t: Option<f64>,
    stats: EcoStats,
}

impl EcoController {
    pub fn new(target_fps: f64, limits: Limits) -> Self {
        let limits = Limits {
            min_w: limits.min_w.min(limits.ceiling_w),
            ..limits
        };
        Self {
            target_fps,
            limits,
            current_w: limits.ceiling_w,
            floor_w: limits.min_w,
            last_change_t: None,
            stats: EcoStats {
                ceiling_w: limits.ceiling_w,
                ..Default::default()
            },
        }
    }

    pub fn current_w(&self) -> f64 {
        self.current_w
    }

    pub fn is_lowered(&self) -> bool {
        self.current_w < self.limits.ceiling_w
    }

    pub fn stats(&self) -> &EcoStats {
        &self.stats
    }

    fn restore(&mut self, t: f64) -> Action {
        if !self.is_lowered() {
            return Action::None;
        }
        self.current_w = self.limits.ceiling_w;
        self.last_change_t = Some(t);
        self.stats.changes += 1;
        Action::Restore
    }

    fn set(&mut self, t: f64, w: f64) -> Action {
        let w = w
            .max(self.floor_w)
            .max(self.limits.min_w)
            .min(self.limits.ceiling_w);
        if (w - self.current_w).abs() < 0.5 {
            return Action::None;
        }
        self.current_w = w;
        self.last_change_t = Some(t);
        self.stats.changes += 1;
        self.stats.lowest_limit_w = Some(self.stats.lowest_limit_w.map_or(w, |l| l.min(w)));
        Action::Set(w)
    }

    /// Decide what to do after a sample at session time `t`.
    pub fn update(&mut self, t: f64, fps: Option<f64>, power_w: Option<f64>) -> Action {
        // No game presenting frames: run at full power.
        let Some(fps) = fps.filter(|f| f.is_finite() && *f > 0.0) else {
            return self.restore(t);
        };
        let target = self.target_fps;

        // Performance first: below target, restore at once and remember the bad limit.
        if fps < target * RESTORE_BELOW {
            if self.is_lowered() {
                self.floor_w = self
                    .floor_w
                    .max(self.current_w + FLOOR_MARGIN_W)
                    .min(self.limits.ceiling_w);
                self.stats.performance_restores += 1;
            }
            return self.restore(t);
        }

        if self
            .last_change_t
            .is_some_and(|last| t - last < MIN_INTERVAL_S)
        {
            return Action::None;
        }

        if fps > target * LOWER_ABOVE {
            // Start from what the card actually draws: a limit above it changes nothing.
            let base = power_w
                .filter(|p| p.is_finite() && *p > 0.0)
                .map_or(self.current_w, |p| p.min(self.current_w));
            let step = ((fps / (target * AIM) - 1.0) * base * 0.5).clamp(MIN_STEP_W, MAX_STEP_W);
            return self.set(t, base - step);
        }

        if fps < target * RAISE_BELOW && self.is_lowered() {
            return self.set(t, self.current_w + RAISE_STEP_W);
        }
        Action::None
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

    fn ctl() -> EcoController {
        EcoController::new(60.0, LIMITS)
    }

    #[test]
    fn lowers_when_far_above_target() {
        let mut c = ctl();
        let a = c.update(0.0, Some(140.0), Some(210.0));
        assert!(
            matches!(a, Action::Set(w) if (190.0..210.0).contains(&w)),
            "{a:?}"
        );
    }

    #[test]
    fn never_above_ceiling_or_below_minimum() {
        let mut c = ctl();
        for i in 0..500 {
            let fps = if i % 7 == 0 { 30.0 } else { 900.0 };
            c.update(i as f64 * 0.5, Some(fps), Some(250.0));
            assert!(c.current_w() >= LIMITS.min_w && c.current_w() <= LIMITS.ceiling_w);
        }
    }

    #[test]
    fn restores_immediately_below_target() {
        let mut c = ctl();
        c.update(0.0, Some(140.0), Some(210.0));
        assert!(c.is_lowered());
        // Same instant: the rate limit must not delay a performance restore.
        assert_eq!(c.update(0.1, Some(55.0), Some(150.0)), Action::Restore);
        assert!(!c.is_lowered());
        assert_eq!(c.stats().performance_restores, 1);
    }

    #[test]
    fn no_game_means_full_power() {
        let mut c = ctl();
        c.update(0.0, Some(140.0), Some(210.0));
        assert_eq!(c.update(2.0, None, Some(40.0)), Action::Restore);
        assert_eq!(c.update(4.0, None, Some(40.0)), Action::None);
    }

    #[test]
    fn rate_limited_between_adjustments() {
        let mut c = ctl();
        assert!(matches!(
            c.update(0.0, Some(300.0), Some(200.0)),
            Action::Set(_)
        ));
        assert_eq!(c.update(0.5, Some(300.0), Some(200.0)), Action::None);
        assert!(matches!(
            c.update(1.0, Some(300.0), Some(200.0)),
            Action::Set(_)
        ));
    }

    #[test]
    fn learns_a_floor_and_does_not_oscillate() {
        // A game that needs 150 W for 60 FPS: below that, FPS collapses.
        let mut c = ctl();
        let mut restores = 0;
        for i in 0..400 {
            let t = i as f64 * 0.5;
            let limit = c.current_w();
            let fps = if limit >= 150.0 { 90.0 } else { 50.0 };
            if c.update(t, Some(fps), Some(limit.min(200.0))) == Action::Restore {
                restores += 1;
            }
        }
        assert!(restores <= 3, "too many restores: {restores}");
        assert!(c.current_w() >= 150.0);
    }

    #[test]
    fn ceiling_respects_a_user_limit_below_default() {
        // The user had already set 180 W elsewhere: eco must never raise it.
        let mut c = EcoController::new(
            60.0,
            Limits {
                min_w: 100.0,
                ceiling_w: 180.0,
                max_w: 248.0,
            },
        );
        for i in 0..50 {
            c.update(
                i as f64,
                Some(if i % 3 == 0 { 40.0 } else { 200.0 }),
                Some(170.0),
            );
            assert!(c.current_w() <= 180.0);
        }
    }

    #[test]
    fn holds_inside_the_comfort_band() {
        let mut c = ctl();
        c.update(0.0, Some(200.0), Some(200.0));
        let w = c.current_w();
        assert_eq!(c.update(2.0, Some(70.0), Some(w)), Action::None); // 1.10 ≤ 70/60 ≤ 1.25
        assert_eq!(c.current_w(), w);
    }
}
