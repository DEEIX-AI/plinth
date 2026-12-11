//! Damped spring primitives ported from Quiet MD (`sidebar_drag.rs`, revision 2450b5b6).
//! Copyright (c) 2026 s1dashu, MIT; see the repository NOTICE.

/// Default spring stiffness and damping (`k = 420`, `c = 31`, slightly underdamped for subtle give).
pub(crate) const DEFAULT_STIFFNESS: f32 = 420.0;
pub(crate) const DEFAULT_DAMPING: f32 = 31.0;

/// Hover wash spring tunings: asymmetric enter, leave, and row-switch (~80 ms).
pub(crate) const HOVER_IN: (f32, f32) = (1100.0, 66.0);
pub(crate) const HOVER_OUT: (f32, f32) = (300.0, 35.0);
pub(crate) const HOVER_SWITCH: (f32, f32) = (2500.0, 100.0);

/// Multi-axis damped spring (`k = 420`, `c = 31`), integrated in 4 substeps relative to `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spring<const N: usize> {
    pub(crate) p: [f32; N],
    pub(crate) v: [f32; N],
    pub(crate) target: [f32; N],
    remainder: [f32; N],
}

impl<const N: usize> Spring<N> {
    /// Creates a spring resting at `p`.
    pub(crate) fn new(p: [f32; N]) -> Self {
        Self::from_to(p, p)
    }

    /// Creates a spring starting at `p` and aiming at `target`.
    pub(crate) fn from_to(p: [f32; N], target: [f32; N]) -> Self {
        Self {
            p,
            v: [0.0; N],
            target,
            remainder: [0.0; N],
        }
    }

    /// Snaps position directly to `target` and zeroes velocity.
    pub(crate) fn snap(&mut self) {
        self.p = self.target;
        self.v = [0.0; N];
        self.remainder = [0.0; N];
    }

    /// Advances the spring by `dt` seconds; returns `true` while still moving.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        if self.p == self.target && self.v == [0.0; N] {
            self.remainder = [0.0; N];
            return false;
        }
        let dt = dt.clamp(0.0, 0.032);
        let sub_dt = dt / 4.0;
        let mut moving = false;
        for i in 0..N {
            if self.p[i] == self.target[i] && self.v[i] == 0.0 {
                self.remainder[i] = 0.0;
                continue;
            }
            // Integrate relative to `target` with residual accumulation so deep scroll
            // coordinates never lose sub-ULP increments and stall animation settling.
            let mut distance = (self.p[i] - self.target[i]) + self.remainder[i];
            for _ in 0..4 {
                self.v[i] += (-DEFAULT_STIFFNESS * distance - DEFAULT_DAMPING * self.v[i]) * sub_dt;
                distance += self.v[i] * sub_dt;
            }
            self.p[i] = self.target[i] + distance;
            self.remainder[i] = distance - (self.p[i] - self.target[i]);
            if distance.abs() < 0.05 && self.v[i].abs() < 0.1 {
                self.p[i] = self.target[i];
                self.v[i] = 0.0;
                self.remainder[i] = 0.0;
            } else {
                moving = true;
            }
        }
        moving
    }
}

/// Scalar damped spring with customizable stiffness `k` and damping `c`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fade {
    pub(crate) p: f32,
    pub(crate) v: f32,
    pub(crate) to: f32,
    k: f32,
    c: f32,
}

impl Fade {
    /// Creates a scalar spring resting at `p` with stiffness `k` and damping `c`.
    pub(crate) const fn new(p: f32, k: f32, c: f32) -> Self {
        Self {
            p,
            v: 0.0,
            to: p,
            k,
            c,
        }
    }

    /// Updates stiffness and damping without resetting state.
    pub(crate) fn set_tuning(&mut self, (k, c): (f32, f32)) {
        self.k = k;
        self.c = c;
    }

    /// Clamps current value into `0.0..=1.0`.
    #[allow(dead_code)]
    pub(crate) fn unit(&self) -> f32 {
        self.p.clamp(0.0, 1.0)
    }

    /// Advances the scalar spring by `dt` seconds; returns `true` while still moving.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        if self.p == self.to && self.v == 0.0 {
            return false;
        }
        let sub_dt = dt.clamp(0.0, 0.032) / 4.0;
        for _ in 0..4 {
            self.v += (self.k * (self.to - self.p) - self.c * self.v) * sub_dt;
            self.p += self.v * sub_dt;
        }
        if (self.p - self.to).abs() < 0.002 && self.v.abs() < 0.02 {
            self.p = self.to;
            self.v = 0.0;
            false
        } else {
            true
        }
    }
}
