//! Ported from Quiet MD (`folder_card.rs`, `sidebar_drag.rs`, revision 2450b5b6).
//! Copyright (c) 2026 s1dashu, MIT; see the repository NOTICE.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use web_time::{Duration, Instant};

use super::{Attachments, Card};
use crate::app::animation::spring::{Fade, Spring};
use crate::app::animation::{
    Clock, LIBRARY_ENTER_ANIMATION, LIBRARY_EXIT_ANIMATION, LIBRARY_SWITCH_ANIMATION, stage,
};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct FolderPose {
    pub(crate) flap: f32,
    pub(crate) mouth: f32,
    pub(crate) dip: f32,
    pub(crate) papers: [f32; 3],
    pub(crate) arrival: Option<[f32; 4]>,
}

impl FolderPose {
    const OPEN: Self = Self {
        flap: 1.0,
        mouth: 0.0,
        dip: 0.0,
        papers: [1.0; 3],
        arrival: None,
    };

    pub(crate) fn lift(self) -> f32 {
        -5.0 * self.flap - 2.0 * self.mouth + 3.0 * self.dip
    }

    /// Quiet MD 的纸张静止位置、悬停位移、张口分离与倾角。
    pub(crate) fn paper(self, i: usize, w: f32, h: f32) -> (f32, f32, f32) {
        let (rest, rise, part) = [
            ((0.0, 0.16, 0.0_f32), (0.0, -0.07, 0.0), (0.0, -0.03, 0.0)),
            ((0.03, 0.135, 2.5), (0.03, -0.055, 2.0), (0.01, -0.02, 1.5)),
            (
                (-0.035, 0.115, -3.0),
                (-0.03, -0.05, -2.5),
                (-0.01, -0.02, -1.5),
            ),
        ][i];
        let p = self.papers[i];
        let m = self.mouth;
        (
            (rest.0 + rise.0 * p + part.0 * m) * w,
            (rest.1 + rise.1 * p + part.1 * m) * h + self.lift(),
            (rest.2 + rise.2 * p + part.2 * m).to_radians(),
        )
    }
}

struct FolderFx {
    flap: Fade,
    mouth: Fade,
    dip: Fade,
    papers: [Fade; 3],
    arrival: Option<(PathBuf, Spring<4>)>,
    last: Option<Instant>,
}

impl FolderFx {
    fn new(open: bool) -> Self {
        let p = f32::from(u8::from(open));
        Self {
            flap: Fade::new(p, 260.0, 21.0),
            mouth: Fade::new(0.0, 300.0, 23.0),
            dip: Fade::new(0.0, 520.0, 15.0),
            papers: [
                Fade::new(p, 320.0, 21.0),
                Fade::new(p, 230.0, 18.0),
                Fade::new(p, 170.0, 15.5),
            ],
            arrival: None,
            last: None,
        }
    }

    fn advance(&mut self, open: bool, mouth: bool, w: f32, h: f32, now: Instant) -> bool {
        let dt = self.last.replace(now).map_or(1.0 / 120.0, |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.032)
        });
        self.step(open, mouth, w, h, dt)
    }

    fn step(&mut self, open: bool, mouth: bool, w: f32, h: f32, dt: f32) -> bool {
        let open_to = f32::from(u8::from(open || mouth));
        let mouth_to = f32::from(u8::from(mouth));
        self.flap.to = open_to;
        self.mouth.to = mouth_to;
        let mut moving = self.flap.step(dt) | self.mouth.step(dt) | self.dip.step(dt);
        for paper in &mut self.papers {
            paper.to = open_to + 0.35 * mouth_to;
            moving |= paper.step(dt);
        }
        if let Some((_, s)) = &mut self.arrival {
            let p0 = FolderPose {
                flap: self.flap.p,
                mouth: self.mouth.p,
                dip: self.dip.p,
                papers: self.papers.map(|p| p.p),
                arrival: None,
            };
            let (dx, top, _) = p0.paper(0, w, h);
            let (pw, ph) = (0.80 * w, 0.64 * h);
            s.target = [w * 0.10 + dx, top, pw, ph];
            let still = !s.step(dt);
            moving |= !still;
            if still {
                self.arrival = None;
            }
        }
        moving
    }

    fn pose(&self) -> FolderPose {
        FolderPose {
            flap: self.flap.p,
            mouth: self.mouth.p,
            dip: self.dip.p,
            papers: self.papers.map(|p| p.p),
            arrival: self.arrival.as_ref().map(|(_, s)| s.p),
        }
    }
}

/// Plinth 调度适配：按目录路径追踪悬停、拖入开口、滑入落袋、卡片轻抬与网格让位弹簧。
#[derive(Default)]
pub(in crate::app::workspace) struct FolderMotion {
    hot: Option<PathBuf>,
    over: Option<PathBuf>,
    affected: HashMap<PathBuf, FolderFx>,
    pub(in crate::app::workspace) card_offsets: HashMap<PathBuf, (Spring<2>, Instant)>,
    moving: bool,
    #[cfg(test)]
    frozen: Option<(PathBuf, FolderPose)>,
}

impl FolderMotion {
    pub(in crate::app::workspace) fn update(
        &mut self,
        hot_folder: Option<PathBuf>,
        _hot_card: Option<PathBuf>,
        over_folder: Option<PathBuf>,
        card_size: (f32, f32),
        enabled: bool,
        now: Instant,
    ) {
        #[cfg(test)]
        if self.frozen.is_some() {
            return;
        }
        let previous = self.hot.clone();
        self.hot = hot_folder.clone();
        self.over = over_folder.clone();
        self.moving = false;
        if !enabled {
            self.affected.clear();
            self.card_offsets.clear();
            return;
        }
        for path in [hot_folder.as_ref(), over_folder.as_ref()]
            .into_iter()
            .flatten()
        {
            let already_open = previous.as_ref() == Some(path);
            self.affected
                .entry(path.clone())
                .or_insert_with(|| FolderFx::new(already_open));
        }
        self.affected.retain(|path, fx| {
            let open = hot_folder.as_ref() == Some(path);
            let mouth = over_folder.as_ref() == Some(path);
            let moving = fx.advance(open, mouth, card_size.0, card_size.1, now);
            self.moving |= moving;
            open || mouth || moving
        });

        self.card_offsets.retain(|_, (spring, last)| {
            let dt = now
                .saturating_duration_since(*last)
                .as_secs_f32()
                .min(0.032);
            *last = now;
            let moving = spring.step(dt);
            self.moving |= moving;
            moving || spring.target != [0.0, 0.0]
        });
    }

    pub(in crate::app::workspace) fn pose(&self, path: &Path) -> FolderPose {
        #[cfg(test)]
        if let Some((frozen_path, pose)) = &self.frozen
            && frozen_path == path
        {
            return *pose;
        }
        if let Some(fx) = self.affected.get(path) {
            return fx.pose();
        }
        if self.hot.as_deref() == Some(path) {
            FolderPose::OPEN
        } else {
            FolderPose::default()
        }
    }

    pub(in crate::app::workspace) fn card_offset(&self, path: &Path) -> [f32; 2] {
        self.card_offsets.get(path).map_or([0.0, 0.0], |(s, _)| s.p)
    }

    pub(in crate::app::workspace) fn set_card_target(
        &mut self,
        path: &Path,
        target: [f32; 2],
        animate: bool,
        now: Instant,
    ) {
        if target == [0.0, 0.0] && !self.card_offsets.contains_key(path) {
            return;
        }
        let (spring, _) = self
            .card_offsets
            .entry(path.to_path_buf())
            .or_insert_with(|| (Spring::new([0.0, 0.0]), now));
        spring.target = target;
        if !animate {
            spring.snap();
        } else if spring.p != spring.target || spring.v != [0.0, 0.0] {
            self.moving = true;
        }
    }

    pub(in crate::app::workspace) fn insert_card_glide(
        &mut self,
        path: PathBuf,
        from: [f32; 2],
        animate: bool,
        now: Instant,
    ) {
        let mut s = Spring::from_to(from, [0.0, 0.0]);
        if !animate {
            s.snap();
            return;
        }
        self.card_offsets.insert(path, (s, now));
        self.moving = true;
    }

    pub(in crate::app::workspace) fn press(&mut self, path: &Path) {
        if let Some(fx) = self.affected.get_mut(path) {
            fx.dip.v += 2.2;
        }
    }

    pub(in crate::app::workspace) fn notice_over(&mut self, path: &Path) {
        let fx = self
            .affected
            .entry(path.to_path_buf())
            .or_insert_with(|| FolderFx::new(false));
        fx.dip.v -= 1.6;
        self.moving = true;
    }

    pub(in crate::app::workspace) fn accept_drop(
        &mut self,
        folder: &Path,
        local_rect: [f32; 4],
        dropped_doc: PathBuf,
        animate: bool,
    ) {
        if !animate {
            return;
        }
        let fx = self
            .affected
            .entry(folder.to_path_buf())
            .or_insert_with(|| FolderFx::new(true));
        fx.arrival = Some((dropped_doc, Spring::new(local_rect)));
        fx.dip.v += 5.5;
        self.moving = true;
    }

    pub(in crate::app::workspace) fn moving(&self) -> bool {
        self.moving
    }

    #[cfg(test)]
    pub(in crate::app::workspace) fn freeze(&mut self, path: PathBuf, open: bool, millis: u64) {
        let mut fx = FolderFx::new(!open);
        let dt = 1.0 / 120.0;
        let seconds = millis as f32 / 1000.0;
        let frames = (seconds / dt).floor() as u64;
        for _ in 0..frames {
            fx.step(open, false, 200.0, 240.0, dt);
        }
        let remaining = seconds - frames as f32 * dt;
        if remaining > 0.0 {
            fx.step(open, false, 200.0, 240.0, remaining);
        }
        self.frozen = Some((path, fx.pose()));
    }
}

/// 笔记库目录切换的空间方向，决定焦点缩放、圆角收敛与卡片涌现轨迹。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NavDirection {
    /// 深入子目录：旧网格绕被点击文件夹放大淡出，新卡片自该方向舒展落位。
    Enter,
    /// 返回上级目录或主页：当前子目录缩小并收圆角回落至父目录对应文件夹处。
    Exit,
    /// 同级目录切换或从文档切入目录：轻柔交叉淡入上浮。
    Switch,
}

impl NavDirection {
    pub(crate) fn between(old: Option<&Path>, new: &Path) -> Self {
        match old {
            Some(old) if new.starts_with(old) && new != old => Self::Enter,
            Some(old) if old.starts_with(new) && old != new => Self::Exit,
            _ => Self::Switch,
        }
    }

    pub(crate) fn duration(self) -> Duration {
        match self {
            Self::Enter => LIBRARY_ENTER_ANIMATION,
            Self::Exit => LIBRARY_EXIT_ANIMATION,
            Self::Switch => LIBRARY_SWITCH_ANIMATION,
        }
    }
}

/// 切换瞬间暂存的旧目录视图状态：在首帧截取像素快照后立即释放，平时零拷贝开销。
pub(crate) struct OutgoingLibrary {
    pub(crate) folder: Option<PathBuf>,
    pub(crate) cards: Vec<Card>,
    pub(crate) attachments: Attachments,
    pub(crate) scroll: f32,
    pub(crate) poses: Vec<FolderPose>,
    pub(crate) error: Option<String>,
}

/// 过渡期间旧画面的生命周期。
pub(crate) enum OutgoingLayer {
    /// 首帧待绘制并截取快照的旧目录数据。
    Pending(Box<OutgoingLibrary>),
    /// 已截取的旧目录像素快照，后续各帧直接多线程 SIMD 缩放叠加。
    Captured(plinth_render::Snapshot),
    /// 无旧目录画面（例如从笔记文档进入目录）。
    None,
}

/// 过渡期间新目录画面的快照缓存，避免动画每帧重复排版折行与重绘所有卡片。
pub(crate) enum IncomingLayer {
    /// 尚未截取，或目录卡片/摘要刚有更新需要刷新一次快照。
    Dirty,
    /// 已截取的新目录像素快照（无悬停高亮框）及其对应的滚动位置。
    Captured {
        snap: plinth_render::Snapshot,
        scroll: f32,
    },
}

/// 单个快照图层在当前帧的变换与淡入淡出参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LayerTransform {
    pub(crate) pivot: (f32, f32),
    pub(crate) offset: (f32, f32),
    pub(crate) scale: f32,
    pub(crate) radius: f32,
    pub(crate) opacity: f32,
}

/// 过渡动画时钟：先短暂等待首屏目录摘要就绪再正式起表，杜绝首帧跳过数十毫秒的卡顿感。
enum TransitionClock {
    Waiting { since: Instant, duration: Duration },
    Running(Clock),
}

/// 最多等待本地目录首批真实摘要的时长；超时后立刻起表展示骨架淡入，避免慢盘阻塞。
const READY_WAIT_CAP: Duration = Duration::from_millis(50);

/// 笔记库进入/退出/切换文件夹的双快照焦点缩放过渡状态。
pub(crate) struct FolderTransition {
    pub(crate) direction: NavDirection,
    clock: TransitionClock,
    /// 焦点锚点（窗口逻辑坐标）：`Enter` 为被点文件夹中心，`Exit` 在父目录就绪后解析。
    pub(crate) origin: Option<(f32, f32)>,
    /// 离开的目录路径，供 `Exit` 在父目录卡片网格中定位对应的目标文件夹卡片。
    pub(crate) from_folder: Option<PathBuf>,
    pub(crate) outgoing: OutgoingLayer,
    pub(crate) incoming: IncomingLayer,
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

/// 临界阻尼弹簧曲线（无超调、起步 C1 柔和、收尾轻盈）：`1 - (1 + ωt) e^(-ωt)` 并归一化到 `[0, 1]`。
fn spring_curve(t: f32, omega: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let end = 1.0 - (1.0 + omega) * (-omega).exp();
    ((1.0 - (1.0 + omega * t) * (-omega * t).exp()) / end).clamp(0.0, 1.0)
}

impl FolderTransition {
    pub(crate) fn new_waiting(
        direction: NavDirection,
        origin: Option<(f32, f32)>,
        from_folder: Option<PathBuf>,
        outgoing: OutgoingLayer,
    ) -> Self {
        Self {
            direction,
            clock: TransitionClock::Waiting {
                since: Instant::now(),
                duration: direction.duration(),
            },
            origin,
            from_folder,
            outgoing,
            incoming: IncomingLayer::Dirty,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_running(
        direction: NavDirection,
        clock: Clock,
        origin: Option<(f32, f32)>,
        from_folder: Option<PathBuf>,
        outgoing: OutgoingLayer,
    ) -> Self {
        Self {
            direction,
            clock: TransitionClock::Running(clock),
            origin,
            from_folder,
            outgoing,
            incoming: IncomingLayer::Dirty,
        }
    }

    pub(crate) fn is_waiting(&self) -> bool {
        matches!(self.clock, TransitionClock::Waiting { .. })
    }

    pub(crate) fn wait_expired(&self) -> bool {
        match self.clock {
            TransitionClock::Waiting { since, .. } => since.elapsed() >= READY_WAIT_CAP,
            TransitionClock::Running(_) => true,
        }
    }

    /// 首批真实卡片就绪（或超过等待上限）时正式启动动画时钟，使第一动画帧严格从 `t = 0` 起步。
    pub(crate) fn start_now(&mut self) {
        if let TransitionClock::Waiting { duration, .. } = self.clock {
            self.clock = TransitionClock::Running(Clock::new(duration));
        }
    }

    /// 目录卡片或批次摘要更新时标记新快照脏，下帧重捕一次真实内容。
    pub(crate) fn invalidate_incoming(&mut self) {
        self.incoming = IncomingLayer::Dirty;
    }

    pub(crate) fn done(&self) -> bool {
        match self.clock {
            TransitionClock::Waiting { .. } => false,
            TransitionClock::Running(clock) => clock.done(),
        }
    }

    fn linear(&self) -> f32 {
        match self.clock {
            TransitionClock::Waiting { .. } => 0.0,
            TransitionClock::Running(clock) => clock.linear(),
        }
    }

    fn has_outgoing(&self) -> bool {
        !matches!(self.outgoing, OutgoingLayer::None)
    }

    /// 旧目录快照在当前帧的变换；在前 36% 利落淡出，避免与新目录正文双影糊成一片。
    pub(crate) fn outgoing_style(&self, anchor: (f32, f32)) -> Option<LayerTransform> {
        let t = self.linear();
        let fade_end = 0.36;
        if t >= fade_end {
            return None;
        }
        let u = (t / fade_end).clamp(0.0, 1.0);
        let ease = ease_out_cubic(u);
        let opacity = 1.0 - stage(t, 0.0, fade_end);
        let (scale, offset, radius) = match self.direction {
            NavDirection::Enter => (1.0 + 0.14 * ease, (0.0, 0.0), 0.0),
            NavDirection::Exit => (1.0 - 0.12 * ease, (0.0, 0.0), 18.0 * ease),
            NavDirection::Switch => (1.0 - 0.03 * ease, (0.0, -10.0 * ease), 0.0),
        };
        Some(LayerTransform {
            pivot: anchor,
            offset,
            scale,
            radius,
            opacity,
        })
    }

    /// 新目录快照在当前帧的变换：与旧画面保持同向镜头纵深动势，借助临界阻尼弹簧丝滑减速落位。
    pub(crate) fn incoming_style(&self, anchor: (f32, f32)) -> Option<LayerTransform> {
        let t = self.linear();
        let opacity = if self.has_outgoing() {
            stage(t, 0.10, 0.44)
        } else {
            stage(t, 0.0, 0.40)
        };
        if opacity <= 0.005 {
            return None;
        }
        let s = spring_curve(t, 7.5);
        let (scale, offset, radius) = match self.direction {
            NavDirection::Enter => (0.90 + 0.10 * s, (0.0, 0.0), 16.0 * (1.0 - s)),
            NavDirection::Exit => (1.09 - 0.09 * s, (0.0, 0.0), 0.0),
            NavDirection::Switch => (0.96 + 0.04 * s, (0.0, 14.0 * (1.0 - s)), 10.0 * (1.0 - s)),
        };
        Some(LayerTransform {
            pivot: anchor,
            offset,
            scale,
            radius,
            opacity,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn folder_transition_curves_zoom_anchor_and_settle_cleanly() {
        let anchor = (200.0, 180.0);

        // Enter: t=0 只有旧画面 100% 像素级无缝衔接；新画面在旧画面开始消退后同向放大浮现。
        let start = FolderTransition::new_running(
            NavDirection::Enter,
            Clock::stopped(LIBRARY_ENTER_ANIMATION, Duration::ZERO),
            Some(anchor),
            None,
            OutgoingLayer::Captured(plinth_render::Snapshot::default()),
        );
        let out0 = start.outgoing_style(anchor).unwrap();
        assert!((out0.scale - 1.0).abs() < 1e-4);
        assert!((out0.opacity - 1.0).abs() < 1e-4);
        assert!(start.incoming_style(anchor).is_none());

        // t=22%：旧画面已大幅淡出并向焦点放大，新画面同向放大浮现，无双黑字糊成一片。
        let mid = FolderTransition::new_running(
            NavDirection::Enter,
            Clock::stopped(LIBRARY_ENTER_ANIMATION, Duration::from_millis(80)),
            Some(anchor),
            None,
            OutgoingLayer::Captured(plinth_render::Snapshot::default()),
        );
        let out_mid = mid.outgoing_style(anchor).unwrap();
        let in_mid = mid.incoming_style(anchor).unwrap();
        assert!(out_mid.scale > 1.08 && out_mid.opacity < 0.45);
        assert!(in_mid.scale > 0.90 && in_mid.scale < 0.99 && in_mid.opacity > 0.15);

        // t=60%：旧画面彻底消失，新画面全不透明（走直写快路径）继续丝滑减速至 1.0×。
        let tail = FolderTransition::new_running(
            NavDirection::Enter,
            Clock::stopped(LIBRARY_ENTER_ANIMATION, Duration::from_millis(216)),
            Some(anchor),
            None,
            OutgoingLayer::Captured(plinth_render::Snapshot::default()),
        );
        assert!(tail.outgoing_style(anchor).is_none());
        let in_tail = tail.incoming_style(anchor).unwrap();
        assert!(
            (in_tail.opacity - 1.0).abs() < 1e-4 && in_tail.scale > 0.98 && in_tail.scale < 1.0
        );

        // t=100%：完整落位并结束。
        let end = FolderTransition::new_running(
            NavDirection::Enter,
            Clock::stopped(LIBRARY_ENTER_ANIMATION, LIBRARY_ENTER_ANIMATION),
            Some(anchor),
            None,
            OutgoingLayer::None,
        );
        assert!(end.done());
        assert!(end.outgoing_style(anchor).is_none());
        let in_end = end.incoming_style(anchor).unwrap();
        assert!((in_end.scale - 1.0).abs() < 1e-4 && (in_end.opacity - 1.0).abs() < 1e-4);

        // Exit: 旧画面缩小并收圆角回落，新父目录同向从放大态回落至 1.0×。
        let exit_mid = FolderTransition::new_running(
            NavDirection::Exit,
            Clock::stopped(LIBRARY_EXIT_ANIMATION, Duration::from_millis(75)),
            None,
            Some(PathBuf::from("/notes/blog")),
            OutgoingLayer::Captured(plinth_render::Snapshot::default()),
        );
        let out_exit = exit_mid.outgoing_style(anchor).unwrap();
        let in_exit = exit_mid.incoming_style(anchor).unwrap();
        assert!(out_exit.scale < 0.95 && out_exit.radius > 6.0);
        assert!(in_exit.scale > 1.01 && in_exit.scale < 1.09);
    }

    #[test]
    fn nav_direction_distinguishes_enter_exit_and_switch() {
        let root = Path::new("/notes");
        let blog = Path::new("/notes/blog");
        let work = Path::new("/notes/work");
        assert_eq!(NavDirection::between(Some(root), blog), NavDirection::Enter);
        assert_eq!(NavDirection::between(Some(blog), root), NavDirection::Exit);
        assert_eq!(
            NavDirection::between(Some(blog), work),
            NavDirection::Switch
        );
        assert_eq!(NavDirection::between(None, root), NavDirection::Switch);
    }

    #[test]
    fn a_hovered_stack_keeps_its_momentum_on_exit_and_settles() {
        let mut motion = FolderMotion::default();
        let start = Instant::now();
        let p3 = PathBuf::from("/notes/folder-3");
        let p2 = Path::new("/notes/folder-2");
        let card_size = (200.0, 220.0);
        for f in 0..7 {
            motion.update(
                Some(p3.clone()),
                None,
                None,
                card_size,
                true,
                start + Duration::from_millis(f * 8),
            );
        }
        let p = motion.pose(&p3);
        assert!(motion.moving() && p.papers[0] > p.papers[1] && p.papers[1] > p.papers[2]);
        assert_eq!(motion.pose(p2), FolderPose::default());
        motion.update(
            None,
            None,
            None,
            card_size,
            true,
            start + Duration::from_millis(48),
        );
        assert_eq!(motion.pose(&p3), p, "转向时不跳变");
        motion.update(
            None,
            None,
            None,
            card_size,
            true,
            start + Duration::from_millis(56),
        );
        assert!(
            motion.pose(&p3).papers[0] > p.papers[0],
            "移走时仍有向上的惯性"
        );
        for f in 8..240 {
            motion.update(
                None,
                None,
                None,
                card_size,
                true,
                start + Duration::from_millis(f * 8),
            );
        }
        assert_eq!(motion.pose(&p3), FolderPose::default());
        assert!(!motion.moving() && motion.affected.is_empty());
    }

    #[test]
    fn motion_disabled_changes_pose_without_scheduling_frames() {
        let mut motion = FolderMotion::default();
        let p0 = PathBuf::from("/notes/folder-0");
        let card_size = (200.0, 220.0);
        motion.update(
            Some(p0.clone()),
            None,
            None,
            card_size,
            false,
            Instant::now(),
        );
        assert_eq!(motion.pose(&p0), FolderPose::OPEN);
        assert!(!motion.moving());
        motion.update(None, None, None, card_size, false, Instant::now());
        assert_eq!(motion.pose(&p0), FolderPose::default());
    }
}
