//! 开发者面板只保留有界的内存样本，不采集输入内容。

use super::{Duration, FramePhases, Instant, VecDeque};
use plinth_editor::DocumentId;

pub(crate) const HISTORY: usize = 60;
/// 短于光标的闪烁间隔，按需绘制的空档不计入下一次滚动。
const IDLE_AFTER: Duration = Duration::from_millis(300);
/// 每帧采样，文字与图表最多每秒重排十次。
const UPDATE: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub(crate) struct Sample {
    at: Instant,
    y: f64,
    pub(crate) render: Duration,
    pub(crate) budget: Duration,
    pub(crate) scrolling: bool,
    pub(crate) long_gap: bool,
}

#[derive(Default)]
pub(crate) struct Monitor {
    pub(crate) view: Option<(DocumentId, bool)>,
    samples: VecDeque<Sample>,
    inputs: VecDeque<Duration>,
    pending_input: Option<Instant>,
    idle_at: Option<Instant>,
    last_edit: Option<Instant>,
    checked_at: Option<Instant>,
    pub(crate) revision: Option<Instant>,
    pub(crate) slow: u64,
    submitted: u64,
    pub(crate) skipped: u64,
    pub(crate) last_slow: Option<FramePhases>,
    pub(crate) scroll_frames: u64,
    pub(crate) reused: u64,
    pub(crate) scroll_intervals: u64,
    pub(crate) long_gaps: u64,
}

impl Monitor {
    /// 多次编辑被合并为同一帧时，从最早一次编辑开始计时。
    pub(crate) fn edited(&mut self, start: Instant) {
        self.pending_input.get_or_insert(start);
    }

    /// 避免每次绘制都向系统查询显示器。跨屏或切换刷新率后最多一秒跟进。
    pub(crate) fn budget(&mut self, now: Instant, read: impl FnOnce() -> Duration) -> Duration {
        if let Some(last) = self.samples.back()
            && self
                .checked_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(1))
        {
            return last.budget;
        }
        self.checked_at = Some(now);
        read()
    }

    /// 只在成功提交后采样。y 为本帧实际绘制的纵向位置，包含平滑滚动的插值。
    pub(crate) fn presented(
        &mut self,
        at: Instant,
        phases: FramePhases,
        budget: Duration,
        y: f64,
        moved: bool,
    ) {
        self.submitted += 1;
        let edited = self.pending_input.take();
        if let Some(start) = edited {
            self.last_edit = Some(at);
            push(&mut self.inputs, at.saturating_duration_since(start));
        }
        if phases.total > budget {
            self.slow += 1;
            self.last_slow = Some(phases);
        }

        let mut scrolling = false;
        let mut long_gap = false;
        if let Some(prev) = self.samples.back()
            && edited.is_none()
            && prev.y != y
        {
            scrolling = true;
            self.scroll_frames += 1;
            self.reused += u64::from(moved);
            let gap = at.saturating_duration_since(prev.at);
            // 只比较连续移动的两次提交。停下阅读、键入换行和跨刷新率切换不计为长间隔。
            if prev.scrolling && prev.budget == budget && gap < IDLE_AFTER {
                self.scroll_intervals += 1;
                long_gap = gap > budget + budget / 2;
                self.long_gaps += u64::from(long_gap);
            }
        }
        push(
            &mut self.samples,
            Sample {
                at,
                y,
                render: phases.total,
                budget,
                scrolling,
                long_gap,
            },
        );
        if self.idle_at.is_none()
            || self
                .revision
                .is_none_or(|last| at.saturating_duration_since(last) >= UPDATE)
        {
            self.revision = Some(at);
        }
        self.idle_at = Some(at + IDLE_AFTER);
    }

    /// 取走到期的空闲提示，每次活动结束只触发一次局部重绘，补上最后一帧的数据。
    pub(crate) fn idle_tick(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let expired = self.idle_at.take_if(|at| *at <= now).is_some();
        if expired {
            self.revision = Some(now);
        }
        (expired, self.idle_at)
    }

    pub(crate) fn samples(&self) -> &VecDeque<Sample> {
        &self.samples
    }

    pub(crate) fn input(&self) -> Option<Duration> {
        self.inputs.back().copied()
    }

    pub(crate) fn input_p95(&self) -> Option<Duration> {
        let mut values = [Duration::ZERO; HISTORY];
        for (dst, value) in values.iter_mut().zip(&self.inputs) {
            *dst = *value;
        }
        p95(&mut values[..self.inputs.len()])
    }

    pub(crate) fn active(&self) -> bool {
        self.idle_at.is_some()
    }

    pub(crate) fn typing(&self) -> bool {
        self.last_edit
            .zip(self.samples.back())
            .is_some_and(|(at, last)| last.at.saturating_duration_since(at) < IDLE_AFTER)
    }

    /// 自面板显示以来，因无法获取缓冲而跳过的绘制占全部尝试的比例。
    pub(crate) fn skipped_percent(&self) -> f64 {
        self.skipped as f64 * 100.0 / (self.submitted + self.skipped).max(1) as f64
    }

    /// 只看最近一秒内连续的帧。静止后冻结数据，由界面单独标示空闲。
    pub(crate) fn pacing(&self) -> (Option<f32>, Option<Duration>) {
        let Some(last) = self.samples.back().map(|sample| sample.at) else {
            return (None, None);
        };
        let mut first = last;
        let mut intervals = [Duration::ZERO; HISTORY];
        let mut len = 0;
        for sample in self.samples.iter().rev().skip(1) {
            let gap = first.saturating_duration_since(sample.at);
            if gap >= IDLE_AFTER
                || last.saturating_duration_since(sample.at) > Duration::from_secs(1)
            {
                break;
            }
            intervals[len] = gap;
            first = sample.at;
            len += 1;
        }
        let span = last.saturating_duration_since(first);
        // 刚开始滚动时相邻两次重绘可能挤在一起，先积累几个刷新周期。
        let active = span >= Duration::from_millis(40);
        (
            active.then(|| len as f32 / span.as_secs_f32()),
            p95(&mut intervals[..len]),
        )
    }

    pub(crate) fn render_p95(&self) -> Option<Duration> {
        let mut values = [Duration::ZERO; HISTORY];
        for (dst, sample) in values.iter_mut().zip(&self.samples) {
            *dst = sample.render;
        }
        p95(&mut values[..self.samples.len()])
    }
}

fn push<T>(history: &mut VecDeque<T>, sample: T) {
    if history.len() == HISTORY {
        history.pop_front();
    }
    history.push_back(sample);
}

/// 与帧日志和基准使用相同的分位索引。
fn p95(values: &mut [Duration]) -> Option<Duration> {
    let index = values.len().checked_sub(1)? * 95 / 100;
    let (_, value, _) = values.select_nth_unstable(index);
    Some(*value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_uses_submission_intervals_and_restarts_after_idle() {
        let mut monitor = Monitor::default();
        let start = Instant::now();
        let budget = Duration::from_micros(8_333);
        let frame = FramePhases::total_only(Duration::from_millis(1));
        monitor.presented(start, frame, budget, 0.0, false);
        assert_eq!(monitor.pacing(), (None, None));
        for i in 1..=12 {
            monitor.presented(start + budget * i, frame, budget, 0.0, false);
        }
        let end = start + budget * 12;
        assert!((monitor.pacing().0.unwrap() - 120.0).abs() < 0.1);
        let idle = end + IDLE_AFTER;
        assert_eq!(monitor.idle_tick(end), (false, Some(idle)));
        assert_eq!(monitor.idle_tick(idle), (true, None));
        assert_eq!(monitor.idle_tick(idle), (false, None));
        assert!(!monitor.active());
        assert_eq!(monitor.pacing().1, Some(budget));
        monitor.presented(idle, frame, budget, 0.0, false);
        assert_eq!(monitor.pacing(), (None, None));
    }

    #[test]
    fn render_history_is_bounded_and_slow_frames_use_the_current_budget() {
        let mut monitor = Monitor::default();
        let start = Instant::now();
        for i in 1..=100 {
            let cost = Duration::from_millis(i);
            monitor.presented(
                start + cost,
                FramePhases::total_only(cost),
                Duration::from_millis(95),
                0.0,
                false,
            );
        }
        assert_eq!(monitor.samples().len(), HISTORY);
        assert_eq!(monitor.render_p95(), Some(Duration::from_millis(97)));
        assert_eq!(monitor.slow, 5);
        monitor.skipped = 25;
        assert_eq!(monitor.skipped_percent(), 20.0);
        assert_eq!(monitor.last_slow.unwrap().total, Duration::from_millis(100));
    }

    #[test]
    fn coalesced_edits_time_the_earliest_input_until_a_successful_submit() {
        let mut monitor = Monitor::default();
        let start = Instant::now();
        let ms = Duration::from_millis;
        monitor.edited(start);
        monitor.edited(start + ms(2));
        monitor.presented(
            start + ms(5),
            FramePhases::total_only(ms(1)),
            ms(8),
            0.0,
            false,
        );
        monitor.presented(
            start + ms(12),
            FramePhases::total_only(ms(1)),
            ms(8),
            0.0,
            false,
        );
        assert_eq!(monitor.input(), Some(ms(5)));
    }

    #[test]
    fn scroll_gaps_exclude_stops_typing_and_refresh_changes() {
        let mut monitor = Monitor::default();
        let start = Instant::now();
        let ms = Duration::from_millis;
        let frame = FramePhases::total_only(ms(1));
        for (offset, y, moved) in [
            (0, 0., false),
            (8, 10., true),
            (20, 20., true), // 正好 1.5 倍预算。
            (36, 30., false),
            (48, 30., false),
            (128, 40., true),
            (500, 50., false),
        ] {
            monitor.presented(start + ms(offset), frame, ms(8), y, moved);
        }
        monitor.presented(start + ms(530), frame, ms(16), 60., true);
        monitor.edited(start + ms(560));
        monitor.presented(start + ms(563), frame, ms(16), 70., false);
        assert_eq!((monitor.long_gaps, monitor.scroll_intervals), (1, 2));
        assert_eq!((monitor.reused, monitor.scroll_frames), (4, 6));
        assert_eq!(monitor.slow, 0);
        assert_eq!(monitor.input_p95(), Some(ms(3)));
    }

    #[test]
    fn submissions_keep_sampling_between_panel_updates_and_flush_on_idle() {
        let mut monitor = Monitor::default();
        let start = Instant::now();
        let ms = Duration::from_millis;
        for i in 0..=100 {
            let now = start + ms(i * 8);
            monitor.edited(now - ms(i));
            let budget = monitor.budget(now, || {
                assert_eq!(i, 0);
                ms(8)
            });
            monitor.presented(now, FramePhases::total_only(ms(1)), budget, 0., false);
            if i < 13 {
                assert_eq!(monitor.revision, Some(start));
            }
        }
        assert_eq!(monitor.input_p95(), Some(ms(97)));
        assert_eq!(monitor.input(), Some(ms(100)));
        let idle = start + ms(800) + IDLE_AFTER;
        assert_eq!(monitor.idle_tick(idle), (true, None));
        assert!(!monitor.active());
        assert_eq!(monitor.revision, Some(idle));
        assert_eq!(monitor.budget(idle, || ms(16)), ms(16));
    }
}
