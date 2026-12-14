//! 临界阻尼拖拽弹簧原语，用于块、目录树、表格行列与标签页拖拽的平滑让位与归位。

pub(crate) const DRAG_SPRING_OMEGA: f32 = 24.0;
pub(crate) const DRAG_POS_EPS: f32 = 0.25;
pub(crate) const DRAG_VEL_EPS: f32 = 1.0;
pub(crate) const DRAG_MAX_DT: f32 = 0.05;

/// 1D 临界阻尼弹簧（约 180–210 ms 收敛且零过冲），用于位置和矩形尺寸平滑过渡。
#[derive(Clone, Copy, Debug)]
pub(crate) struct DragSpring {
    pub(crate) pos: f32,
    pub(crate) vel: f32,
    pub(crate) target: f32,
}

impl DragSpring {
    pub(crate) fn new(pos: f32) -> Self {
        Self {
            pos,
            vel: 0.0,
            target: pos,
        }
    }

    pub(crate) fn with_target(pos: f32, target: f32) -> Self {
        Self {
            pos,
            vel: 0.0,
            target,
        }
    }

    pub(crate) fn moving(self) -> bool {
        (self.pos - self.target).abs() > DRAG_POS_EPS || self.vel.abs() > DRAG_VEL_EPS
    }

    pub(crate) fn snap(&mut self) {
        self.pos = self.target;
        self.vel = 0.0;
    }

    /// 叠加额外位移并保留当前速度，适合快速换向时连续过渡。
    pub(crate) fn add_offset(&mut self, delta: f32) {
        self.pos += delta;
    }

    pub(crate) fn step(&mut self, dt: f32, animate: bool) {
        if !animate {
            self.snap();
            return;
        }
        if !self.moving() {
            self.snap();
            return;
        }
        let dt = dt.clamp(0.0, DRAG_MAX_DT);
        let x0 = self.pos - self.target;
        let v0 = self.vel;
        let e = (-DRAG_SPRING_OMEGA * dt).exp();
        let c2 = v0 + DRAG_SPRING_OMEGA * x0;
        self.pos = self.target + (x0 + c2 * dt) * e;
        self.vel = (c2 - DRAG_SPRING_OMEGA * (x0 + c2 * dt)) * e;
        if !self.moving() {
            self.snap();
        }
    }
}

/// 推进单个可选槽位坐标轴的临界阻尼弹簧；首次出现时从 `initial` 启动。
pub(crate) fn step_slot_axis(
    slot: &mut Option<DragSpring>,
    initial: f32,
    target: f32,
    dt: f32,
    animate: bool,
) {
    let s = slot.get_or_insert_with(|| DragSpring::new(initial));
    s.target = target;
    s.step(dt, animate);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytic_spring_converges_without_overshoot() {
        let mut s = DragSpring::with_target(0.0, 100.0);
        let mut max_pos = 0.0_f32;
        for _ in 0..30 {
            s.step(1.0 / 60.0, true);
            max_pos = max_pos.max(s.pos);
        }
        assert!(max_pos <= 100.0 + 1e-4, "unexpected overshoot: {max_pos}");
        assert!(!s.moving());
        assert_eq!(s.pos, 100.0);
        assert_eq!(s.vel, 0.0);
    }

    #[test]
    fn disabled_animation_snaps_immediately() {
        let mut s = DragSpring::with_target(12.0, 84.0);
        s.vel = 40.0;
        s.step(1.0 / 60.0, false);
        assert!(!s.moving());
        assert_eq!(s.pos, 84.0);
        assert_eq!(s.vel, 0.0);
    }

    #[test]
    fn add_offset_preserves_velocity_on_reversal() {
        let mut s = DragSpring::with_target(40.0, 0.0);
        for _ in 0..4 {
            s.step(1.0 / 60.0, true);
        }
        let vel_before = s.vel;
        let pos_before = s.pos;
        assert!(vel_before < 0.0);
        s.add_offset(-80.0);
        assert_eq!(s.vel, vel_before);
        assert_eq!(s.pos, pos_before - 80.0);
    }
}
