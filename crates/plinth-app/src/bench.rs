//! 测量钩子：设置环境变量 `PLINTH_BENCH` 后启用，供 `cargo xtask bench` 使用。
//!
//! 环境变量的值决定测量模式：`startup` 在首帧呈现后退出；`scroll`、`preview`、`terminal:<命令>`
//! 分别在滚动文本、滚动预览、终端输出期间统计帧耗时；`typing`、`live-typing` 逐帧执行
//! 键入字符或在可编辑的预览中键入字符，统计按键处理加出帧的耗时；`wheel` 按
//! 固定间隔送出鼠标滚轮滚动，`wheel-preview` 强制切换到 Markdown 预览；`search:<内容>`、`picker` 完成后保持
//! 运行；`find:<内容>`、`highlight` 输出耗时、帧数和 CPU 时间后退出；其他值只输出时间戳并保持
//! 运行。保持运行的模式由外部进程采样内存；未设置时不测量。

use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::frame_log::FramePhases;

/// 滚动测量采集的帧数（帧）。
///
/// 无外部出处与硬性约束，取自调参：按 60 Hz 刷新率计，该帧数对应约 5 秒的滚动时长，
/// 使 p50、p95 与最大耗时的统计覆盖数百帧。采集满该帧数后输出统计结果并退出。
const SCROLL_FRAMES: usize = 300;

#[cfg(target_os = "macos")]
pub(crate) mod display;

/// 滚轮测量送出的格数（格）。
///
/// 取自调参：按 [`WHEEL_INTERVAL`] 送出约需 1.5 秒，使帧间隔和画面落后的统计覆盖上百帧。
const WHEEL_NOTCHES: usize = 60;

/// 滚轮测量中相邻两格的间隔。
///
/// 短于滚轮过渡的最短时长（50 ms）：各格的过渡必然重叠，测得的是快速转动滚轮时的跟随情况。
const WHEEL_INTERVAL: Duration = Duration::from_millis(25);

/// 滚轮测量在最后一格之后等待画面停止滚动的最长时长；超过后仍然输出统计，不计停止的耗时。
///
/// 远长于滚轮过渡的最长时长（125 ms），只在画面始终未停止时起作用。
const WHEEL_SETTLE_LIMIT: Duration = Duration::from_secs(2);

/// Progress flags reported to [`Bench::on_progress`].
#[derive(Debug, Clone, Copy)]
pub struct ProgressState {
    /// Whether highlighting/search work has finished.
    pub done: bool,
    /// Whether workspace search has at least one result.
    pub has_results: bool,
}

/// 测量模式，由环境变量 `PLINTH_BENCH` 决定。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    /// 不测量。
    Off,
    /// 输出启动时间戳后保持运行，供外部进程采样内存。
    Idle,
    /// 首帧呈现后退出，用于测量启动耗时。
    Startup,
    /// 连续滚动并统计每帧耗时，采集 [`SCROLL_FRAMES`] 帧后退出。
    Scroll,
    /// 每帧键入一个字符，统计按键处理与随后一帧的耗时之和，采集 [`SCROLL_FRAMES`] 帧后退出。
    Typing,
    /// 首帧呈现后切换到只显示预览（可编辑的 Markdown 预览），之后与 [`Mode::Typing`] 相同。
    LiveTyping,
    /// 按帧回放中文组字与提交，计时范围从应用收到输入法事件开始。
    LiveIme,
    /// 排版完成后输入首字或粘贴长文，等编辑后的排版呈现再退出。
    LiveEdit { paste: bool },
    /// 在长列表中间连续键入，保持列表结构。
    LiveListTyping,
    /// 首帧呈现后切换到可编辑的 Markdown 预览，之后每 10 帧按一次 ↓ 或 ↑，统计每一帧的耗时。
    LiveMoves,
    /// 每帧都发方向键，避免空闲帧稀释按键耗时。
    LiveCursor,
    /// 等待首次排版完成再采集滚动帧。
    LiveScroll,
    /// 首帧呈现后切换到只显示预览（Markdown、SVG），之后与 [`Mode::Scroll`] 相同。
    Preview,
    /// 首帧呈现后打开终端面板并运行给定的命令，统计此后 [`SCROLL_FRAMES`] 帧的耗时后退出。
    ///
    /// 帧由终端的输出触发：命令必须持续输出，否则采集不满，进程不会退出。
    Terminal(String),
    /// 按 [`WHEEL_INTERVAL`] 送出 [`WHEEL_NOTCHES`] 格鼠标滚轮滚动，画面停止后输出统计并退出。
    Wheel { preview: bool },
    /// 首帧呈现后在打开的目录里搜索给定的内容，之后保持运行。
    Search(String),
    /// 从发起工作区检索到首批结果出帧。
    FirstSearch(String),
    /// 首帧呈现后打开快速打开面板，之后保持运行。
    QuickOpen,
    /// 首帧呈现后在打开的文件里查找给定的内容，搜到末尾后退出。
    Find(String),
    /// 首帧呈现后跳到文件末尾，高亮状态推算完成后退出。
    Highlight,
}

/// 每帧呈现之后要执行的动作。
pub enum Next {
    /// 不执行动作，继续正常运行。
    Continue,
    /// 预览还在准备，只请求下一帧，不滚动也不发键。
    Redraw,
    /// 滚动测量：调用方向下滚动一段并请求下一帧。
    Scroll,
    /// 按键测量：调用方键入下一个字符并请求下一帧；值是已采集的帧数，用于轮换按键。
    Key {
        /// 已采集的帧数。
        step: usize,
        /// 是否保持同一列表项。
        list_item: bool,
    },
    /// 回放一帧输入法事件。
    Ime(usize),
    /// 直接向编辑器粘贴合成文本，避开系统剪贴板。
    Paste,
    /// 移动光标的测量：调用方按已采集的帧数 `step` 决定是否按方向键，并请求下一帧。
    Move {
        /// 已采集的帧数。
        step: usize,
        /// 是否每帧移动一次。
        continuous: bool,
    },
    /// 把当前标签切换到只显示预览。
    Preview,
    /// 打开终端面板。
    Terminal,
    /// 测量完成，退出事件循环。
    Exit,
    /// 在打开的目录里搜索给定的内容。
    Search(String),
    /// 打开快速打开面板。
    QuickOpen,
    /// 在打开的文件里查找给定的内容。
    Find(String),
    /// 跳到文件末尾。
    Highlight,
}

/// 测量钩子的状态。
pub struct Bench {
    mode: Mode,
    /// 仅供对照测量，避免用户设置影响默认基准。
    pub(crate) hud: bool,
    /// 滚动、按键与预览测量中已采集的每帧分阶段耗时。
    frame_times: Vec<FramePhases>,
    /// 按键测量中最近一次按键的处理耗时，计入随后一帧。
    key_time: Duration,
    /// 请求切到可编辑预览的时间。首个完整排版单独计时，随后才发送第一键。
    live_wait: Option<Instant>,
    /// 从首次绘制到正文排版就绪，包含进度帧之前的同步排版。
    opening_layout_max: Duration,
    /// 一次性编辑的计时起点，与首次排版等待分开。
    edit_start: Option<Instant>,
    /// 查找、高亮测量开始的时刻，当时进程已用的 CPU 时间，以及此后绘制的帧数。
    progress: Option<(Instant, Duration, usize)>,
    /// 滚轮测量的进度；只在 [`Mode::Wheel`] 下、首帧呈现之后存在。
    wheel: Option<WheelRun>,
    /// 终端测量中尚未写给终端的命令，见 [`Bench::terminal_command`]。
    command: Option<String>,
}

/// 滚轮测量的进度。
struct WheelRun {
    /// 下一格的送出时刻。
    next: Instant,
    /// 已送出的格数。
    sent: usize,
    /// 本次测量在目标视图中的预期滚动位置（逻辑像素）。
    target: f64,
    /// 每格的逻辑像素数，将滞后距离换算为格数。
    notch: f32,
    /// 最后一格的送出时刻。
    last: Option<Instant>,
    /// 送出第一格之后各次提交的时刻、落后距离（像素）与渲染耗时。
    frames: Vec<(Instant, f32, Duration)>,
}

impl Bench {
    /// 创建一个不测量的状态，供后续新建的窗口使用。
    ///
    /// 测量只针对启动时的窗口。
    pub fn off() -> Self {
        Self {
            mode: Mode::Off,
            hud: false,
            frame_times: Vec::new(),
            key_time: Duration::ZERO,
            live_wait: None,
            opening_layout_max: Duration::ZERO,
            edit_start: None,
            progress: None,
            wheel: None,
            command: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn live_typing() -> Self {
        Self {
            mode: Mode::LiveTyping,
            ..Self::off()
        }
    }

    /// 按环境变量 `PLINTH_BENCH` 创建测量状态；变量未设置时不测量。
    pub fn from_env() -> Self {
        let mode = match std::env::var("PLINTH_BENCH").as_deref() {
            Err(_) => Mode::Off,
            Ok("startup") => Mode::Startup,
            Ok("scroll") => Mode::Scroll,
            Ok("typing") => Mode::Typing,
            Ok("live-typing") => Mode::LiveTyping,
            Ok("live-ime") => Mode::LiveIme,
            Ok("live-first-key") => Mode::LiveEdit { paste: false },
            Ok("live-paste") => Mode::LiveEdit { paste: true },
            Ok(value) if value.starts_with("first-search:") => {
                Mode::FirstSearch(value["first-search:".len()..].to_owned())
            }
            Ok("live-list-typing") => Mode::LiveListTyping,
            Ok("live-moves") => Mode::LiveMoves,
            Ok("live-cursor") => Mode::LiveCursor,
            Ok("live-scroll") => Mode::LiveScroll,
            Ok("preview") => Mode::Preview,
            Ok("wheel") => Mode::Wheel { preview: false },
            Ok("wheel-preview") => Mode::Wheel { preview: true },
            Ok("picker") => Mode::QuickOpen,
            Ok("highlight") => Mode::Highlight,
            Ok(value) => match (value.strip_prefix("search:"), value.strip_prefix("find:")) {
                (Some(query), _) => Mode::Search(query.to_owned()),
                (_, Some(query)) => Mode::Find(query.to_owned()),
                _ => match value.strip_prefix("terminal:") {
                    Some(command) => Mode::Terminal(command.to_owned()),
                    None => Mode::Idle,
                },
            },
        };

        Self {
            hud: std::env::var("PLINTH_BENCH_HUD").as_deref() == Ok("1"),
            mode,
            ..Self::off()
        }
    }

    /// 是否启用测量模式。
    ///
    /// 测量模式下窗口静默：不激活应用、不出现在程序坞、窗口完全透明且鼠标点击穿透。窗口仍然
    /// 上屏并呈现，因此测得的绘制与呈现耗时与正常运行时相同，仅是不可见、不响应点击。
    pub fn silent(&self) -> bool {
        self.mode != Mode::Off
    }

    /// 输出进程入口的时间戳（Unix 纪元起的毫秒数），由 `main` 的入口处调用；不测量时不输出。
    pub fn on_start(&self) {
        if self.mode != Mode::Off {
            println!("PLINTH main_entry_epoch_ms={:.3}", epoch_ms());
        }
    }

    /// 只给启动诊断记录阶段边界。首屏仍取窗口显示后的第二次呈现。
    pub(crate) fn startup_checkpoint(&self, name: &str) {
        if self.mode == Mode::Startup {
            println!("PLINTH {name}_epoch_ms={:.3}", epoch_ms());
        }
    }

    /// 更新呈现计数与帧耗时，返回下一帧要执行的动作。
    ///
    /// 每次呈现之后调用。
    ///
    /// `presented` 是包括当前帧在内的累计呈现次数，从 1 起；第 1 帧绘制在尚未显示的窗口上，
    /// 因此以第 2 帧作为首次呈现，滚动测量也从第 3 帧起采样。`phases` 是当前帧的分阶段耗时。
    pub fn on_present(
        &mut self,
        presented: usize,
        mut phases: FramePhases,
        live_ready: bool,
    ) -> Next {
        if self.mode == Mode::Off {
            return Next::Continue;
        }

        if presented <= 2 || self.live_wait.is_some() {
            self.opening_layout_max = self.opening_layout_max.max(phases.layout);
        }
        if presented == 1 {
            self.startup_checkpoint("hidden_draw");
            // 等待后台解析可能跳过隐藏预绘。此时第一帧已在窗口显示之后，
            // 仍需保证测量所用的第二帧到达，无须等待鼠标或键盘事件。
            return Next::Redraw;
        }
        if presented == 2 {
            println!("PLINTH first_present_epoch_ms={:.3}", epoch_ms());

            match &self.mode {
                Mode::Startup => return Next::Exit,
                Mode::Search(query) => return Next::Search(query.clone()),
                Mode::FirstSearch(query) => {
                    self.progress = Some((Instant::now(), cpu_time(), 0));
                    return Next::Search(query.clone());
                }
                Mode::QuickOpen => return Next::QuickOpen,
                Mode::Find(query) => {
                    self.progress = Some((Instant::now(), cpu_time(), 0));
                    return Next::Find(query.clone());
                }
                Mode::Highlight => {
                    self.progress = Some((Instant::now(), cpu_time(), 0));
                    return Next::Highlight;
                }
                Mode::Wheel { preview } => {
                    self.wheel = Some(WheelRun {
                        next: Instant::now(),
                        sent: 0,
                        target: 0.0,
                        notch: 0.0,
                        last: None,
                        frames: Vec::new(),
                    });
                    if *preview {
                        return Next::Preview;
                    }
                }
                Mode::Preview => return Next::Preview,
                Mode::LiveTyping
                | Mode::LiveListTyping
                | Mode::LiveMoves
                | Mode::LiveCursor
                | Mode::LiveScroll
                | Mode::LiveIme
                | Mode::LiveEdit { .. } => {
                    self.live_wait = Some(Instant::now());
                    return Next::Preview;
                }
                Mode::Terminal(command) => {
                    self.command = Some(command.clone());
                    return Next::Terminal;
                }
                Mode::Off | Mode::Idle | Mode::Scroll | Mode::Typing => {}
            }
        }

        if let Some(start) = self.edit_start {
            if live_ready {
                println!(
                    "PLINTH edit_present_epoch_ms={:.3} edit_ms={:.3}",
                    epoch_ms(),
                    start.elapsed().as_secs_f64() * 1000.0
                );
                return Next::Exit;
            }
            return Next::Redraw;
        }
        let terminal = matches!(self.mode, Mode::Terminal(_));
        let keys = matches!(
            self.mode,
            Mode::Typing
                | Mode::LiveTyping
                | Mode::LiveListTyping
                | Mode::LiveIme
                | Mode::LiveEdit { .. }
        );
        let moves = matches!(self.mode, Mode::LiveMoves | Mode::LiveCursor);
        let timed = terminal
            || keys
            || moves
            || matches!(self.mode, Mode::Scroll | Mode::Preview | Mode::LiveScroll);
        // 终端测量只统计命令写入终端之后的帧。
        if !timed || presented < 2 || self.command.is_some() {
            return Next::Continue;
        }

        // 长文档异步解析可能跨越数百帧。空白帧不能冒充输入耗时。
        if let Some(start) = self.live_wait {
            if !live_ready {
                if start.elapsed() >= Duration::from_secs(30) {
                    eprintln!("PLINTH live preview did not become ready within 30 seconds");
                    return Next::Exit;
                }
                return Next::Redraw;
            }
            println!(
                "PLINTH live_ready_frame={presented} live_ready_ms={:.2} opening_layout_max_ms={:.2}",
                start.elapsed().as_secs_f64() * 1000.0,
                self.opening_layout_max.as_secs_f64() * 1000.0,
            );
            self.live_wait = None;
            if let Mode::LiveEdit { paste } = self.mode {
                self.edit_start = Some(Instant::now());
                return if paste {
                    Next::Paste
                } else {
                    Next::Key {
                        step: 0,
                        list_item: false,
                    }
                };
            }
        } else if presented > 2 {
            phases.total += std::mem::take(&mut self.key_time);
            self.frame_times.push(phases);
        }

        if self.frame_times.len() < SCROLL_FRAMES {
            return if terminal {
                Next::Continue
            } else if moves {
                Next::Move {
                    step: self.frame_times.len(),
                    continuous: self.mode == Mode::LiveCursor,
                }
            } else if self.mode == Mode::LiveIme {
                Next::Ime(self.frame_times.len())
            } else if keys {
                Next::Key {
                    step: self.frame_times.len(),
                    list_item: self.mode == Mode::LiveListTyping,
                }
            } else {
                Next::Scroll
            };
        }

        let pick = |extract: fn(&FramePhases) -> Duration, q: f64| {
            let mut values: Vec<Duration> = self.frame_times.iter().map(extract).collect();
            values.sort_unstable();
            values[((values.len() - 1) as f64 * q) as usize].as_secs_f64() * 1000.0
        };
        println!(
            "PLINTH scroll_frames={} p50_ms={:.2} p95_ms={:.2} max_ms={:.2} \
             parse_p95_ms={:.2} layout_p95_ms={:.2} draw_p95_ms={:.2} present_p95_ms={:.2}",
            self.frame_times.len(),
            pick(|p| p.total, 0.5),
            pick(|p| p.total, 0.95),
            pick(|p| p.total, 1.0),
            pick(|p| p.parse, 0.95),
            pick(|p| p.layout, 0.95),
            pick(|p| p.draw, 0.95),
            pick(|p| p.present, 0.95),
        );
        if self.mode == Mode::LiveIme {
            let slow = self
                .frame_times
                .iter()
                .filter(|p| p.total.as_secs_f64() > 1.0 / 120.0)
                .count();
            println!("PLINTH ime_over_120hz_frames={slow}");
        }
        // 单独报告最慢一帧的组成，避免拿各阶段不同帧的 P95 猜尖峰来源。
        if let Some((index, frame)) = self
            .frame_times
            .iter()
            .enumerate()
            .max_by_key(|(_, f)| f.total)
        {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            let other = frame
                .total
                .saturating_sub(frame.parse + frame.layout + frame.draw + frame.present);
            println!(
                "PLINTH peak_frame={} peak_parse_ms={:.2} peak_layout_ms={:.2} peak_draw_ms={:.2} peak_present_ms={:.2} peak_other_ms={:.2}",
                index + 1,
                ms(frame.parse),
                ms(frame.layout),
                ms(frame.draw),
                ms(frame.present),
                ms(other)
            );
        }
        Next::Exit
    }
}

impl Bench {
    /// 记录按键测量中一次按键的处理耗时 `elapsed`，计入随后一帧的耗时。
    pub fn key_handled(&mut self, elapsed: Duration) {
        self.key_time = elapsed;
    }

    /// 返回终端测量中待写入终端的命令：终端可以写入（`ready`）后返回一次，其余情况返回 `None`。
    pub fn terminal_command(&mut self, ready: bool) -> Option<String> {
        self.command.take_if(|_| ready)
    }

    /// 返回滚轮测量中是否已到送出下一格的时刻，以及之后需要唤醒的时刻；不在滚轮测量中或已
    /// 全部送出时返回 `(false, None)`。
    pub fn wheel_due(&self, now: Instant) -> (bool, Option<Instant>) {
        match &self.wheel {
            Some(run) if run.sent < WHEEL_NOTCHES => {
                let send = now >= run.next;
                let next = if send { now + WHEEL_INTERVAL } else { run.next };
                (send, Some(next))
            }
            _ => (false, None),
        }
    }

    /// 记录一格的目标位置。短文档到达末尾后不再累计无法实际滚动的距离。
    pub fn wheel_sent(&mut self, start: f64, step: f32, limit: f64) {
        if let Some(run) = &mut self.wheel {
            let now = Instant::now();
            run.next = run.next.max(now) + WHEEL_INTERVAL;
            if run.sent == 0 {
                run.target = start;
            }
            run.sent += 1;
            run.target = (run.target + f64::from(step)).min(limit);
            run.notch = step;
            run.last = Some(now);
        }
    }

    /// 最后一格没有产生新帧时也要按时收尾。
    pub fn wheel_deadline(&self) -> Option<Instant> {
        let run = self.wheel.as_ref()?;
        run.last
            .filter(|_| run.sent == WHEEL_NOTCHES)
            .map(|last| last + WHEEL_SETTLE_LIMIT)
    }

    /// 滚轮测量中记录一次呈现，`scroll` 是画面滚动到的逻辑像素；返回测量是否已完成。
    ///
    /// 送完全部格数且画面停在目标位置时，或最后一格之后超过 [`WHEEL_SETTLE_LIMIT`] 时，输出
    /// 帧间隔的 p50、p95，画面落后格数的 p95 和最大值，以及最后一格之后画面停止的耗时。
    pub fn on_wheel_frame(&mut self, scroll: f64, render: Option<Duration>) -> bool {
        let Some(run) = &mut self.wheel else {
            return false;
        };
        if run.sent == 0 {
            return false;
        }
        let now = Instant::now();
        let behind = (run.target - scroll).max(0.0) as f32;
        // 截止时间检查也会走到这里，仅把实际提交计入帧率。
        if let Some(render) = render {
            run.frames.push((now, behind, render));
        }
        let Some(last) = run.last.filter(|_| run.sent == WHEEL_NOTCHES) else {
            return false;
        };
        let settled = behind < 0.01;
        if !settled && now < last + WHEEL_SETTLE_LIMIT {
            return false;
        }

        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let mut intervals: Vec<f64> = (run.frames.windows(2))
            .map(|w| ms(w[1].0 - w[0].0))
            .collect();
        intervals.sort_by(f64::total_cmp);
        let notch = f64::from(run.notch.max(f32::EPSILON));
        let mut lags: Vec<f64> = (run.frames.iter())
            .map(|f| f64::from(f.1) / notch)
            .collect();
        lags.sort_by(f64::total_cmp);
        let mut render: Vec<_> = run.frames.iter().map(|f| ms(f.2)).collect();
        render.sort_by(f64::total_cmp);
        let pick = |v: &[f64], q: f64| {
            v.get((v.len().saturating_sub(1) as f64 * q) as usize)
                .copied()
        };
        let span = intervals.iter().sum::<f64>() / 1000.0;
        println!(
            "PLINTH wheel_frames={} interval_p50_ms={:.2} interval_p95_ms={:.2} \
             lag_p95_notches={:.2} lag_max_notches={:.2} settle_ms={:.1} \
             submit_fps={:.2} render_p50_ms={:.3} render_p95_ms={:.3} interval_max_ms={:.2}",
            run.frames.len(),
            pick(&intervals, 0.5).unwrap_or(0.0),
            pick(&intervals, 0.95).unwrap_or(0.0),
            pick(&lags, 0.95).unwrap_or(0.0),
            pick(&lags, 1.0).unwrap_or(0.0),
            if settled { ms(now - last) } else { f64::NAN },
            if span > 0.0 {
                intervals.len() as f64 / span
            } else {
                0.0
            },
            pick(&render, 0.50).unwrap_or(0.0),
            pick(&render, 0.95).unwrap_or(0.0),
            pick(&intervals, 1.0).unwrap_or(0.0),
        );
        true
    }

    /// 记录一帧进度，返回测量是否已完成。
    ///
    /// 查找、高亮测量使用 `state.done`，工作区首批命中使用 `state.has_results`。完成时输出从开始到当前的
    /// 耗时、累计帧数和期间进程消耗的 CPU 时间，返回 `true`，调用方应退出事件循环。
    pub fn on_progress(&mut self, state: ProgressState) -> bool {
        let ProgressState { done, has_results } = state;
        let Some((started, cpu, frames)) = &mut self.progress else {
            return false;
        };
        *frames += 1;
        // 开始测量的一帧中刚发出查找或跳转，`done` 仍是上一帧的结果，不作为完成的依据。
        let ready = if matches!(self.mode, Mode::FirstSearch(_)) {
            has_results
        } else {
            done
        };
        if *frames == 1 || !ready {
            return false;
        }
        println!(
            "PLINTH progress_ms={:.1} progress_frames={} progress_cpu_ms={:.1}",
            started.elapsed().as_secs_f64() * 1000.0,
            frames,
            cpu_time().saturating_sub(*cpu).as_secs_f64() * 1000.0
        );
        true
    }
}

/// 返回进程启动以来消耗的 CPU 时间（用户态加内核态，包含所有线程）。
#[allow(
    unsafe_code,
    reason = "calling platform process or OS APIs requires unsafe"
)] // getrusage
fn cpu_time() -> Duration {
    #[cfg(unix)]
    {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: `getrusage` 只写入传入的结构体。
        if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } == 0 {
            // SAFETY: `getrusage` 返回 0 表示调用成功，此时结构体已完整写入。
            let usage = unsafe { usage.assume_init() };
            let time = |t: libc::timeval| {
                Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64)
            };
            return time(usage.ru_utime) + time(usage.ru_stime);
        }
    }
    Duration::ZERO
}

/// 返回当前时间距 Unix 纪元的毫秒数；系统时钟早于纪元时返回 0。
fn epoch_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

#[test]
fn live_typing_waits_for_layout_before_sending_or_timing_keys() {
    let mut bench = Bench::live_typing();
    let frame = FramePhases::default();
    assert!(matches!(bench.on_present(2, frame, false), Next::Preview));
    let slow = FramePhases {
        layout: Duration::from_millis(15),
        ..frame
    };
    assert!(matches!(bench.on_present(3, slow, false), Next::Redraw));
    assert!(matches!(
        bench.on_present(17, frame, true),
        Next::Key { step: 0, .. }
    ));
    assert_eq!(bench.opening_layout_max, slow.layout);
    // 输入引发的后续重排仍需计入耗时，即使当帧尚未完成排版。
    assert!(matches!(
        bench.on_present(18, frame, false),
        Next::Key { step: 1, .. }
    ));
}

#[test]
fn first_edit_requires_layout_both_before_and_after_input() {
    for paste in [false, true] {
        let mut bench = Bench {
            mode: Mode::LiveEdit { paste },
            ..Bench::off()
        };
        let frame = FramePhases::default();
        assert!(matches!(bench.on_present(2, frame, false), Next::Preview));
        assert!(matches!(bench.on_present(3, frame, false), Next::Redraw));
        let action = bench.on_present(4, frame, true);
        assert!(matches!(
            (paste, action),
            (true, Next::Paste) | (false, Next::Key { step: 0, .. })
        ));
        assert!(matches!(bench.on_present(5, frame, false), Next::Redraw));
        assert!(matches!(bench.on_present(6, frame, true), Next::Exit));
    }
}

#[test]
fn first_search_ignores_find_completion_and_waits_for_matches() {
    let mut bench = Bench {
        mode: Mode::FirstSearch("Plinth".into()),
        ..Bench::off()
    };
    assert!(matches!(
        bench.on_present(2, FramePhases::default(), false),
        Next::Search(_)
    ));
    assert!(!bench.on_progress(ProgressState {
        done: true,
        has_results: true,
    }));
    assert!(!bench.on_progress(ProgressState {
        done: true,
        has_results: false,
    }));
    assert!(bench.on_progress(ProgressState {
        done: false,
        has_results: true,
    }));
}

#[test]
fn startup_waits_for_the_first_visible_present() {
    let mut bench = Bench {
        mode: Mode::Startup,
        ..Bench::off()
    };
    let frame = FramePhases::default();
    assert!(matches!(bench.on_present(1, frame, true), Next::Redraw));
    assert!(matches!(bench.on_present(2, frame, true), Next::Exit));
}
