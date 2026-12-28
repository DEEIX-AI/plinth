//! 写作预览只在打开时生成一次脚本。绘制和唤醒都按同一条时间轴采样，停顿期间无需重绘。
use super::*;
use crate::app::animation::Clock;
use crate::layout::PreviewExample;
use std::ops::Range;

use plinth_core::LineEnding;
use plinth_richtext::{
    CjkInsertOptions, CopyPayload, ParagraphKind, clipboard, commands, input_rules,
    plan_cjk_insert_rule,
};
use ropey::Rope;

mod files;
mod workspace;
pub(crate) use crate::app::lifecycle::window::strip_markdown_ext;
pub(crate) use files::{FileSample, ImageSource};
pub(crate) use workspace::WorkspaceSample;

const TITLE_DELAY: Duration = Duration::from_millis(350);
const LEAVE_DELAY: Duration = Duration::from_millis(120);
const ICON_FADE: Duration = Duration::from_millis(150);
const PANEL_IN: Duration = Duration::from_millis(160);
const PANEL_OUT: Duration = Duration::from_millis(100);

#[derive(Debug, Default)]
pub(crate) struct PreviewHover {
    pub group: Option<usize>,
    pub fade: Option<Clock>,
    pub target: Option<Setting>,
    /// 有目标时等候标题停留，无目标时等候指针穿过入口和浮层之间的空隙。
    pub(in crate::app) deadline: Option<Instant>,
}

const FADE_OUT: u64 = 280;
const FADE_IN: u64 = 140;
const LINE_MS: u64 = 1420;
const GLIDE_MS: u64 = 300;
const SLIDE_MS: u64 = 520;
const TRAVEL_MS: u64 = 1350;

#[derive(Debug)]
pub(crate) struct Stroke {
    at: u64,
    pub text: String,
    pub caret: usize,
    pub key: String,
    /// 自动替换的字节范围和拼写标记仅在推进脚本时计算。
    pub changed: Option<Range<usize>>,
    pub misspelling: Option<Range<usize>>,
}

/// 复用正文绘制项，排版参数变化时才重新布局。
pub(crate) struct MarkdownSample {
    pub source: &'static str,
    /// 调整栏宽和缩进时会连续重排，共用打开时解析好的段落。
    pub paragraphs: Option<Vec<plinth_preview::markdown::Block>>,
    pub code: bool,
    pub setting: Setting,
    pub layout: Option<SampleLayout>,
}

/// 只规划剪贴板数据。粘贴示例以富文本复制产生的 HTML 作为输入。
#[derive(Debug)]
pub(crate) struct ClipboardSample {
    pub source: &'static str,
    pub copy: bool,
    pub key: String,
    pub markdown: String,
}

impl ClipboardSample {
    fn new(source: &'static str, copy: bool) -> Self {
        let markdown = Self::convert(source, copy).unwrap_or_else(|| source.to_owned());
        Self {
            source,
            copy,
            key: shortcut(if copy { 'c' } else { 'v' }),
            markdown,
        }
    }

    fn convert(source: &str, copy: bool) -> Option<String> {
        let rope = Rope::from_str(source);
        let selection = Selection {
            anchor: 0,
            head: rope.len_chars(),
        };
        let payload = clipboard::plan_copy(
            &rope,
            selection,
            None,
            false,
            None,
            copy,
            plinth_editor::COPY_LIMIT,
        );
        match payload {
            Some(CopyPayload::Plain(text)) if copy => Some(text),
            Some(CopyPayload::Formatted { html, .. }) if !copy => {
                clipboard::prose_spot(&Rope::new(), Selection::point(0), None, false)
                    .and_then(|spot| clipboard::plan_paste_html(&spot, &html, true, true))
            }
            _ => None,
        }
    }
}

impl MarkdownSample {
    pub fn typography(&self) -> bool {
        self.paragraphs.is_some()
    }

    /// 保持源码和渲染结果的缩放比例一致，避免切换时跳动。
    pub(crate) fn fit_scale(&self, height: f32, ui_size: f32) -> f32 {
        let Some(sheet) = &self.layout else {
            return 1.0;
        };
        let mut content = sheet.height();
        if self.typography() {
            content += SampleLayout::TITLE_HEIGHT;
        }
        if !self.typography()
            && !self.code
            && sheet.expanded.is_none()
            && self.setting != Setting::MarkdownTableHorizontalScroll
        {
            // 源码逐行输入，交叉淡入时正文向下移动 5 pt。
            let source = self.source.lines().count() as f32 * (ui_size + 10.5);
            content = content.max(source) + 10.0;
        }
        (height / (content + 20.0)).min(1.0)
    }

    const REVEAL_MS: u64 = 1750;

    /// 开头保留上下文，只逐字补完末尾。返回已输入的原文和下次变化的时刻。
    pub fn typing(&self, ms: u64) -> (&str, u64) {
        const START: u64 = 250;
        // 先停在第一行末尾，单独显示一次回车，再输入第二行。中英文共用相同的节奏。
        if self.setting == Setting::MarkdownPreserveLineBreaks
            && let Some((first, second)) = self.source.split_once('\n')
        {
            if ms < 500 {
                return (first, 500);
            }
            let step = 800 / second.chars().count().clamp(1, 800) as u64;
            let typed = ms.saturating_sub(680) / step;
            if let Some((end, _)) = second.char_indices().nth(typed as usize) {
                return (
                    &self.source[..first.len() + 1 + end],
                    680 + (typed + 1) * step,
                );
            }
            return (self.source, Self::REVEAL_MS);
        }
        let (tail, step) = if self.code { (19, 75) } else { (10, 95) };
        let total = self.source.chars().count();
        let remaining = total.saturating_sub(1).min(tail);
        let typed = (ms.saturating_sub(START) / step) as usize;
        if typed >= remaining {
            return (self.source, Self::REVEAL_MS);
        }
        let end = self
            .source
            .char_indices()
            .nth(total - remaining + typed)
            .unwrap()
            .0;
        (&self.source[..end], START + (typed as u64 + 1) * step)
    }
}

pub(crate) struct SampleLayout {
    pub size: f32,
    pub line_height: f32,
    pub gap: f32,
    pub weight: Option<u16>,
    pub spacing: f32,
    pub indent: f32,
    pub width: f32,
    pub theme_rev: u64,
    pub blocks: Vec<plinth_typeset::LaidBlock>,
    pub expanded: Option<Box<plinth_typeset::LaidBlock>>,
}

impl SampleLayout {
    pub const GAP: f32 = 10.0;
    pub const TITLE_HEIGHT: f32 = 36.0;

    pub fn height(&self) -> f32 {
        self.blocks.iter().map(|block| block.height).sum::<f32>()
            + self.gap * self.blocks.len().saturating_sub(1) as f32
    }
}

impl std::fmt::Debug for MarkdownSample {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("MarkdownSample").field(&self.source).finish()
    }
}

/// 同一次改动的前后两行，标记范围按字符计，与差异编辑器一致。
#[derive(Debug)]
pub(crate) struct DiffSample {
    pub lines: [String; 4],
    pub marks: [Vec<Range<usize>>; 2],
}

impl DiffSample {
    fn new() -> Self {
        let stop = t!("settings-demo-tower");
        let old = format!("08:30  {stop}");
        let new = format!("09:30  {stop}");
        let (removed, added) = plinth_core::diff::inline_changes(&old, &new);
        Self {
            lines: [
                format!("# {}", t!("settings-demo-shore")),
                old,
                new,
                format!("11:00  {}", t!("settings-demo-tides")),
            ],
            marks: [removed, added],
        }
    }
}

/// 输入行展示原始按键，结果行取自实际编辑规则产生的同一份脚本。
#[derive(Debug)]
pub(crate) struct InputComparison {
    pub input: String,
    pub result_index: usize,
}

impl InputComparison {
    fn new(setting: Setting, initial: &str, sequence: &str, keys: &[Stroke]) -> Option<Self> {
        let (input, result_index) = match setting {
            Setting::MarkdownTabEscape => (initial.to_owned(), 1),
            Setting::MarkdownAutoPair | Setting::AutoPairCjk => {
                (format!("{initial}{}", sequence.chars().next()?), 1)
            }
            Setting::AutoSpaceCjk
            | Setting::CornerQuotes
            | Setting::MarkdownSmartQuotes
            | Setting::MarkdownSmartDashes
            | Setting::MarkdownTextReplacements
            | Setting::SpellAutoCorrect => (format!("{initial}{sequence}"), keys.len() - 1),
            _ => return None,
        };
        Some(Self {
            input,
            result_index,
        })
    }
}

#[derive(Debug)]
pub(crate) enum Scene {
    Markdown(MarkdownSample),
    Clipboard(ClipboardSample),
    Files(FileSample),
    Diff(DiffSample),
    LineNumbers,
    Workspace(WorkspaceSample),
    Motion(Option<plinth_config::Motion>),
    Bullets(&'static str),
    Link,
    Toolbar,
    Task,
    HeadingFold,
    HeadingDrag,
    Typing {
        keys: Vec<Stroke>,
        comparison: Option<InputComparison>,
    },
    Focus {
        paragraph: bool,
    },
    Typewriter,
}

#[derive(Debug)]
pub(crate) struct WritingPreview {
    pub setting: Setting,
    pub scene: Scene,
    /// 仅悬停时不改变设置页的焦点、选中项和滚动位置。
    pub(in crate::app) hover_only: bool,
    drag_only: bool,
    pub transition: Option<(bool, Clock)>,
    started: Instant,
    wake: Instant,
    #[cfg(test)]
    pub fixed_ms: Option<u64>,
}

/// 在输入示例中表示某次按键，在多行正文中表示当前行。
pub(crate) struct Moment {
    pub index: usize,
    pub age: u64,
    pub opacity: f32,
    delay: u64,
}

impl Moment {
    pub fn slide(&self, index: usize) -> f32 {
        match self.index.cmp(&index) {
            std::cmp::Ordering::Less => 0.0,
            std::cmp::Ordering::Equal => self.smooth(SLIDE_MS),
            std::cmp::Ordering::Greater => 1.0,
        }
    }

    pub fn stage(&self, index: usize) -> f32 {
        match self.index.cmp(&index) {
            std::cmp::Ordering::Less => 0.0,
            std::cmp::Ordering::Equal => self.glide(),
            std::cmp::Ordering::Greater => 1.0,
        }
    }

    pub fn glide(&self) -> f32 {
        let u = (self.age as f32 / GLIDE_MS as f32).min(1.0);
        1.0 - (1.0 - u).powi(3)
    }

    /// 持续滚动有独立的加速和减速段。时间轴在同一个时刻停止唤醒。
    pub fn travel(&self) -> f32 {
        self.smooth(TRAVEL_MS)
    }

    fn smooth(&self, duration: u64) -> f32 {
        let t = (self.age as f32 / duration as f32).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

impl WritingPreview {
    fn new(
        setting: Setting,
        config: &plinth_config::Config,
        images: impl FnOnce() -> files::ImageDemo,
        started: Instant,
    ) -> Self {
        let scene = match setting
            .preview_example()
            .expect("preview entry must have a scene")
        {
            PreviewExample::Focus => Scene::Focus {
                paragraph: config.markdown_focus_mode() == plinth_config::FocusMode::Paragraph,
            },
            PreviewExample::Bullets(second) => Scene::Bullets(second),
            PreviewExample::Files => Scene::Files(FileSample::new(setting, config, images())),
            PreviewExample::Diff => Scene::Diff(DiffSample::new()),
            PreviewExample::LineNumbers => Scene::LineNumbers,
            PreviewExample::Motion(effect) => Scene::Motion(effect),
            PreviewExample::Workspace => Scene::Workspace(WorkspaceSample::new(setting, config)),
            PreviewExample::Typewriter => Scene::Typewriter,
            PreviewExample::Clipboard(source) => Scene::Clipboard(ClipboardSample::new(
                source,
                setting == Setting::MarkdownCopyAsMarkdown,
            )),
            PreviewExample::Link => Scene::Link,
            PreviewExample::Keys {
                initial,
                input,
                start_ms,
            } => {
                let keys = script(setting, initial, input, start_ms);
                let comparison = InputComparison::new(setting, initial, input, &keys);
                Scene::Typing { keys, comparison }
            }
            example @ (PreviewExample::Markdown(source)
            | PreviewExample::Typography(source)
            | PreviewExample::Code(source)) => Scene::Markdown(MarkdownSample {
                source,
                paragraphs: matches!(example, PreviewExample::Typography(_))
                    .then(|| plinth_preview::markdown::parse(source).blocks),
                code: matches!(example, PreviewExample::Code(_)),
                setting,
                layout: None,
            }),
            PreviewExample::Task => Scene::Task,
            PreviewExample::HeadingFold => Scene::HeadingFold,
            PreviewExample::HeadingDrag => Scene::HeadingDrag,
            PreviewExample::Toolbar => Scene::Toolbar,
        };
        Self {
            setting,
            scene,
            hover_only: false,
            drag_only: false,
            transition: None,
            started,
            wake: started,
            #[cfg(test)]
            fixed_ms: None,
        }
    }

    fn duration(&self) -> u64 {
        match &self.scene {
            Scene::Typing { keys, .. } => keys.last().unwrap().at + 1460,
            Scene::Markdown(_) => 3680,
            Scene::Bullets(_) => 3640,
            Scene::Files(_) | Scene::Diff(_) => 3920,
            Scene::LineNumbers => 3600,
            Scene::Workspace(WorkspaceSample::Outline) => 5110,
            Scene::Workspace(_) => 3960,
            Scene::Toolbar | Scene::Link | Scene::Clipboard(_) => 3720,
            Scene::Motion(_) => 3020,
            Scene::Task => 3080,
            Scene::HeadingFold => 3920,
            Scene::HeadingDrag => 4120,
            Scene::Focus { .. } | Scene::Typewriter => 4 * LINE_MS + FADE_OUT,
        }
    }

    fn static_sample(&self) -> bool {
        matches!(&self.scene, Scene::Markdown(page) if page.typography())
    }

    pub fn moment(&self, animate: bool) -> Moment {
        if self.static_sample() {
            return Moment {
                index: 1,
                age: SLIDE_MS,
                opacity: 1.0,
                delay: 0,
            };
        }
        let ms = if animate {
            self.started.elapsed().as_millis() as u64
        } else {
            // 减弱动态效果时保留最能说明功能的一帧。
            match self.setting {
                Setting::UiAnimations | Setting::Motion(_) => 1200,
                Setting::MarkdownAutoPair => 1920,
                Setting::MarkdownTabEscape => 1100,
                Setting::MarkdownDiagramCollapseTall => 700,
                Setting::MarkdownTableHorizontalScroll => 1400,
                Setting::MarkdownCollapsibleHeadings => 1900,
                Setting::MarkdownDragHeadingSection => 1500,
                Setting::TabBarMode => 1850,
                Setting::ImageAskName => 1740,
                _ if matches!(&self.scene, Scene::Files(file) if file.asks()) => 2100,
                _ => self.duration() - FADE_OUT - 1,
            }
        };
        #[cfg(test)]
        let ms = self.fixed_ms.unwrap_or(ms);
        self.sample(ms)
    }

    fn sample(&self, elapsed: u64) -> Moment {
        let duration = self.duration();
        let t = elapsed % duration;
        let fade = duration - FADE_OUT;
        let steps = |times: &[u64]| {
            let i = times.partition_point(|&start| start <= t) - 1;
            (
                i,
                t - times[i],
                times.get(i + 1).copied().unwrap_or(fade),
                if i == 0 { 0 } else { GLIDE_MS },
            )
        };
        let (index, age, next, motion_end) = match &self.scene {
            Scene::Typing { keys, .. } => {
                let i = keys.partition_point(|key| key.at <= t) - 1;
                let after = keys.get(i + 1).map_or(fade, |key| key.at);
                let motion = if i == 0 {
                    0
                } else if keys[i].key == "Tab" {
                    600
                } else {
                    GLIDE_MS
                };
                (i, t - keys[i].at, after, motion)
            }
            Scene::Motion(_) => {
                let (index, age, next, _) = steps(&[0, 480, 1740]);
                (index, age, next, if index == 0 { 0 } else { SLIDE_MS })
            }
            Scene::Workspace(sample) => {
                let (i, age, next, _) = steps(sample.stages());
                let motion = match sample {
                    _ if i == 0 => 0,
                    WorkspaceSample::Filter { .. } if i <= WorkspaceSample::RULE.len() => 0,
                    WorkspaceSample::Menu if i == 2 => 0,
                    WorkspaceSample::Menu => GLIDE_MS,
                    WorkspaceSample::Outline if i < 4 => GLIDE_MS,
                    _ => SLIDE_MS,
                };
                (i, age, next, motion)
            }
            Scene::Markdown(_) if self.setting == Setting::MarkdownTableHorizontalScroll => {
                if t < 750 {
                    (0, t, 750, 0)
                } else {
                    (1, t - 750, fade, TRAVEL_MS)
                }
            }
            Scene::Markdown(_) if self.setting == Setting::MarkdownDiagramCollapseTall => {
                if t < 1050 {
                    steps(&[0, 800, 1050])
                } else {
                    (2, t - 1050, fade, TRAVEL_MS)
                }
            }
            Scene::Markdown(page) => {
                // 给原文留出阅读时间，收起标记后保留完整排版。打字时只在下一个字出现时刷新。
                if t < MarkdownSample::REVEAL_MS {
                    (0, t, page.typing(t).1, 0)
                } else {
                    let motion = if page.code { 0 } else { GLIDE_MS };
                    (1, t - MarkdownSample::REVEAL_MS, fade, motion)
                }
            }
            Scene::Toolbar => steps(&[0, 450, 1000, 1930]),
            Scene::Task => steps(&[0, 800]),
            Scene::HeadingFold => {
                let (index, age, next, _) = steps(&[0, 520, 1080, 2360]);
                (
                    index,
                    age,
                    next,
                    match index {
                        0 => 0,
                        1 => GLIDE_MS,
                        _ => SLIDE_MS,
                    },
                )
            }
            Scene::HeadingDrag => {
                let (index, age, next, _) = steps(&[0, 520, 1080, 2560]);
                (
                    index,
                    age,
                    next,
                    match index {
                        0 => 0,
                        2 => SLIDE_MS,
                        _ => GLIDE_MS,
                    },
                )
            }
            Scene::Bullets(second) => {
                // 回车后先保留空标记，再按字出现。行内文本变化之间无需重绘。
                const START: u64 = 1180;
                if t < START {
                    steps(&[0, 680, START])
                } else {
                    let len = second.chars().count() as u64;
                    let step = 1050 / len.clamp(1, 1050);
                    let typed = ((t - START) / step + 1).min(len);
                    let next = if typed < len {
                        START + typed * step
                    } else {
                        fade
                    };
                    (1 + typed as usize, 0, next, 0)
                }
            }
            Scene::Diff(_) => steps(&[0, 540, 980, 1380]),
            Scene::LineNumbers => steps(&[0, 560, 1320, 2180]),
            Scene::Files(file) => {
                let (i, age, next, motion) = steps(file.stages());
                let downloading = i == 1 && self.setting == Setting::ImageLocalizeRemote;
                (i, age, next, if downloading { TRAVEL_MS } else { motion })
            }
            Scene::Clipboard(_) => steps(&[0, 450, 1140, 1410]),
            Scene::Link => steps(&[0, 450, 1140, 1410, 2010, 2210]),
            Scene::Typewriter | Scene::Focus { .. } => {
                let line = (t / LINE_MS).min(3);
                let motion = if line == 0 { 0 } else { GLIDE_MS };
                (
                    line as usize,
                    t - line * LINE_MS,
                    (line + 1) * LINE_MS,
                    motion,
                )
            }
        };
        let opacity = if t >= fade {
            (duration - t) as f32 / FADE_OUT as f32
        } else if t < FADE_IN && elapsed >= duration {
            t as f32 / FADE_IN as f32
        } else {
            1.0
        };
        let mut delay = if t >= fade {
            duration - t
        } else {
            next.min(fade) - t
        };
        if opacity < 1.0 || t >= fade || age < motion_end {
            delay = delay.min(16);
        }
        Moment {
            index,
            age,
            opacity,
            delay,
        }
    }
}

impl App {
    pub(in crate::app) fn dismiss_hover_preview(&mut self) -> bool {
        let pending = self.settings.preview_hover.deadline.take().is_some();
        if !self.settings.preview.as_ref().is_some_and(|p| p.hover_only) {
            return pending;
        }
        self.settings.preview = None;
        self.request_overlay_redraw();
        true
    }

    pub(in crate::app) fn track_preview_hover(
        &mut self,
        layout: &SettingsLayout,
        part: Option<SettingsPart>,
    ) {
        if self.dragging() {
            return;
        }
        let (x, y) = self.pointer.mouse;
        let active = self.settings.preview.as_ref().map(|p| p.setting);
        let over_panel = part == Some(SettingsPart::PreviewBody);
        let group = if over_panel {
            self.settings.preview_hover.group
        } else {
            layout.preview_group_at(x, y)
        };
        if group != self.settings.preview_hover.group {
            self.settings.preview_hover.group = group;
            self.settings.preview_hover.fade = group.and_then(|_| self.clock(ICON_FADE));
            self.request_overlay_redraw();
        }
        let target = match part {
            Some(SettingsPart::Preview(setting)) => Some(setting),
            Some(SettingsPart::PreviewBody) => active,
            _ => layout.preview_title_at(x, y),
        };
        let icon = matches!(part, Some(SettingsPart::Preview(_)));
        let hover = &mut self.settings.preview_hover;
        // 标题内微移不重置计时。Esc 后也要先离开，再回来才重新打开。
        if target == hover.target && !(icon && part != self.settings.hover) {
            return;
        }
        hover.target = target;
        hover.deadline = None;
        let now = Instant::now();
        match target {
            Some(setting) if icon || active.is_some() => self.show_hover_preview(setting),
            Some(_) => hover.deadline = Some(now + TITLE_DELAY),
            None if self.settings.preview.as_ref().is_some_and(|p| p.hover_only) => {
                hover.deadline = Some(now + LEAVE_DELAY);
            }
            None => {}
        }
        self.request_overlay_redraw();
    }

    /// 鼠标点击图标与移入图标相同，不固定浮层，也不转移焦点。
    pub(in crate::app) fn show_hover_preview(&mut self, setting: Setting) {
        self.settings.preview_hover.target = Some(setting);
        self.settings.preview_hover.deadline = None;
        if let Some(preview) = &mut self.settings.preview
            && preview.setting == setting
        {
            if let Some((false, clock)) = preview.transition {
                preview.transition = Some((true, clock.reversed()));
            }
            return;
        }
        let mut preview = self.new_writing_preview(setting);
        preview.hover_only = true;
        self.settings.preview = Some(preview);
        self.request_overlay_redraw();
    }

    /// 与拖动手势共用生命周期。只在第一次绘制时解析示例，不改变焦点或写入配置。
    pub(crate) fn sync_slider_preview(&mut self) {
        let active = match self.pointer.drag {
            Drag::Settings(SettingsDrag::Slider { setting, .. })
                if matches!(
                    setting.preview_example(),
                    Some(PreviewExample::Typography(_))
                ) =>
            {
                Some(setting)
            }
            _ => None,
        };
        if let Some(setting) = active {
            if self
                .settings
                .preview
                .as_ref()
                .is_some_and(|p| p.drag_only && p.setting == setting)
            {
                return;
            }
            let mut preview = self.new_writing_preview(setting);
            preview.drag_only = true;
            preview.transition = None;
            self.settings.preview = Some(preview);
        } else if self.settings.preview.as_ref().is_some_and(|p| p.drag_only) {
            self.settings.preview = None;
        }
    }

    fn new_writing_preview(&mut self, setting: Setting) -> WritingPreview {
        let images = || files::ImageDemo {
            location: self.image_location(),
            links: self.image_link_options(),
            action: self.effective_image_insert_action(),
            drop_action: self.effective_drop_file_action(),
            workspace_controlled: self.workspace_controls_attachment(setting),
        };
        let mut preview = WritingPreview::new(setting, &self.config, images, Instant::now());
        preview.transition = self.clock(PANEL_IN).map(|c| (true, c));
        preview
    }

    pub(in crate::app) fn clear_writing_preview(&mut self) {
        self.settings.preview = None;
        self.settings.preview_hover = PreviewHover::default();
        self.settings.preview_focus = false;
    }

    pub(in crate::app) fn can_preview_setting(&self, setting: Setting) -> bool {
        setting.has_preview()
            && self
                .settings_layout()
                .row(setting)
                .is_some_and(|row| row.preview.is_some())
    }

    pub(in crate::app) fn open_writing_preview(&mut self, setting: Setting) {
        if !self.can_preview_setting(setting) {
            return;
        }
        self.clear_writing_preview();
        self.settings.selected = setting;
        self.settings.keyboard = true;
        self.focus = Focus::Settings;
        self.settings_scroll_setting_into_view(setting);
        self.settings.preview = Some(self.new_writing_preview(setting));
        self.request_overlay_redraw();
    }

    pub(in crate::app) fn close_writing_preview(&mut self) {
        self.settings.preview = None;
        self.settings.preview_hover.deadline = None;
        self.settings.preview_focus = self.settings.keyboard;
        self.request_overlay_redraw();
    }

    pub(in crate::app) fn writing_preview_tick(&mut self, now: Instant) -> Option<Instant> {
        if !self.settings.open || self.unseen() {
            return None;
        }
        // 停留和离开是交互计时，关闭动画后依然生效。等待期间无需持续刷新。
        if self
            .settings
            .preview_hover
            .deadline
            .is_some_and(|at| now >= at)
        {
            self.settings.preview_hover.deadline = None;
            if let Some(setting) = self.settings.preview_hover.target {
                let (x, y) = self.pointer.mouse;
                let layout = self.settings_layout();
                if self
                    .settings_ui_input_in::<()>(layout.body)
                    .pointer
                    .is_some()
                    && !self.dragging()
                    && layout.preview_title_at(x, y) == Some(setting)
                {
                    self.show_hover_preview(setting);
                }
            } else if self.settings.preview.as_ref().is_some_and(|p| p.hover_only) {
                if let Some(clock) = self.clock(PANEL_OUT) {
                    if let Some(preview) = &mut self.settings.preview {
                        preview.transition = Some((false, clock));
                    }
                    self.request_overlay_redraw();
                } else {
                    self.dismiss_hover_preview();
                }
            }
        }
        let deadline = self.settings.preview_hover.deadline;
        if self.settings.preview.is_none() || !self.animations_on() {
            return deadline;
        }
        let preview = self.settings.preview.as_mut()?;
        // 静态排版只随设置或主题变化重绘。过渡由窗口动画时钟负责。
        if preview.static_sample() {
            return deadline;
        }
        let wake = if now < preview.wake {
            preview.wake
        } else {
            let ms = now.saturating_duration_since(preview.started).as_millis() as u64;
            let wake = now + Duration::from_millis(preview.sample(ms).delay);
            preview.wake = wake;
            self.request_overlay_redraw();
            wake
        };
        Some(deadline.map_or(wake, |at| wake.min(at)))
    }
}

fn shortcut(c: char) -> String {
    use crate::keymap::{KeyCode, Mods, Os, Stroke};
    Stroke {
        key: KeyCode::Char(c),
        mods: if Os::CURRENT == Os::Mac {
            Mods::META
        } else {
            Mods::CTRL
        },
    }
    .label(Os::CURRENT)
}

/// 始终演示功能开启后的效果。逐键重放在临时 Rope 上，不需要打开文档或修改配置。
fn script(setting: Setting, source: &str, sequence: &str, start: u64) -> Vec<Stroke> {
    let mut rope = Rope::from_str(source);
    let mut caret = source.strip_suffix("**").unwrap_or(source).chars().count();
    let mut keys = vec![Stroke {
        at: 0,
        text: source.to_owned(),
        caret,
        key: String::new(),
        changed: None,
        misspelling: None,
    }];
    let mut at = start;
    if matches!(
        setting,
        Setting::NewDocDefaultH1 | Setting::HeadingShortcutsTypora
    ) {
        let key = if setting == Setting::NewDocDefaultH1 {
            rope.insert(0, "# ");
            caret = 2;
            'n'
        } else {
            let plan = commands::plan_paragraph_kind(
                &rope,
                Selection::point(caret),
                ParagraphKind::Heading(2),
                false,
            );
            rope.remove(plan.replace.clone());
            rope.insert(plan.replace.start, &plan.insert);
            caret = plan.selection.head;
            '2'
        };
        keys.push(Stroke {
            at,
            text: rope.to_string(),
            caret,
            key: shortcut(key),
            changed: None,
            misspelling: None,
        });
        at += 750;
    }
    let prefix = (setting == Setting::CjkShortcuts).then_some(' ');
    for ch in prefix.into_iter().chain(sequence.chars()) {
        let sel = Selection::point(caret);
        let input = ch.to_string();
        let corner = setting == Setting::CornerQuotes;
        let mut changed = None;
        let skip = match ch {
            _ if setting == Setting::MarkdownSmartQuotes => {
                input_rules::plan_smart_quote_skip(&rope, sel, None, &input, true, true)
                    .map(|s| s.head)
            }
            _ if matches!(setting, Setting::AutoPairCjk | Setting::CornerQuotes) => {
                plinth_richtext::plan_cjk_pair_skip(&rope, sel, None, ch, true, corner)
                    .map(|s| s.head)
            }
            '\t' => input_rules::inline_tab_target(&rope, caret, false),
            '*' => input_rules::plan_inline_pair_skip(&rope, sel, None, ch, true).map(|s| s.head),
            _ => None,
        };
        if let Some(target) = skip {
            caret = target;
        } else {
            let rule = match setting {
                Setting::MarkdownAutoPair if ch == '*' => {
                    input_rules::plan_inline_pair_rule(&rope, sel, None, ch, true)
                }
                Setting::MarkdownSmartQuotes => {
                    input_rules::plan_smart_quote_rule(&rope, sel, None, &input, true, true)
                }
                Setting::MarkdownSmartDashes => {
                    input_rules::plan_smart_dash_rule(&rope, sel, None, &input, true)
                }
                Setting::MarkdownTextReplacements => {
                    input_rules::plan_text_replacement_rule(&rope, sel, None, &input, true)
                }
                Setting::SpellAutoCorrect => {
                    App::plan_dictionary_correction(&rope, sel, None, &input, &[])
                }
                Setting::AutoPairCjk | Setting::CornerQuotes | Setting::AutoSpaceCjk => {
                    plan_cjk_insert_rule(
                        &rope,
                        sel,
                        None,
                        &input,
                        CjkInsertOptions {
                            auto_space_cjk: setting == Setting::AutoSpaceCjk,
                            auto_pair_cjk: setting != Setting::AutoSpaceCjk,
                            corner_quotes: corner,
                        },
                    )
                }
                Setting::CjkShortcuts if ch == ' ' => {
                    input_rules::plan_space_input_rule_with(&rope, sel, None, LineEnding::Lf, true)
                }
                _ => None,
            };
            if let Some(plan) = rule {
                plan.raw.apply(&mut rope);
                plan.transform.apply(&mut rope);
                caret = plan.transform.after.head;
                let previous = &keys.last().unwrap().text;
                let now = rope.to_string();
                let begin = previous
                    .chars()
                    .zip(now.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                changed = Some(rope.char_to_byte(begin)..now.len());
            } else {
                rope.insert_char(caret, ch);
                caret += 1;
            }
        }
        let key = match ch {
            '\t' => "Tab".to_owned(),
            ' ' => t!("settings-demo-key-space").to_owned(),
            _ => input,
        };
        let text = rope.to_string();
        let misspelling = if setting == Setting::SpellCheck && ch == '!' {
            plinth_richtext::spell::extract_prose_words(&text)
                .into_iter()
                .find(|(_, word)| *word == "wrold")
                .map(|(range, _)| range)
        } else {
            None
        };
        keys.push(Stroke {
            at,
            text,
            misspelling,
            changed,
            caret,
            key,
        });
        at += match ch {
            '《' | '“' | '"' => 630,
            '-' if setting == Setting::MarkdownSmartDashes => 640,
            '-' | '>' if setting == Setting::MarkdownTextReplacements => 530,
            'd' if matches!(setting, Setting::SpellCheck | Setting::SpellAutoCorrect) => 620,
            '\t' | '*' if skip.is_none() || ch == '\t' => 660,
            '*' => 460,
            ' ' if setting == Setting::CjkShortcuts => 650,
            ' ' | 'P' | '写' => 350,
            't' if setting == Setting::MarkdownAutoPair => 590,
            'h' if setting == Setting::AutoSpaceCjk => 440,
            c if !c.is_ascii() => 285,
            _ => 182,
        };
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(setting: Setting) -> Vec<Stroke> {
        let preview = WritingPreview::new(
            setting,
            &Default::default(),
            Default::default,
            Instant::now(),
        );
        let Scene::Typing { keys, .. } = preview.scene else {
            panic!("expected typing preview")
        };
        keys
    }

    #[test]
    fn static_comparisons_use_the_rule_output_and_preserve_the_tab_caret() {
        for (setting, raw, expected, caret) in [
            (
                Setting::AutoSpaceCjk,
                "我用Plinth写作",
                "我用 Plinth 写作",
                12,
            ),
            (Setting::MarkdownTabEscape, "**Hello**", "**Hello**", 9),
            (Setting::MarkdownAutoPair, "A *", "A **", 3),
            (
                Setting::MarkdownSmartQuotes,
                "Say \"hello\"",
                "Say “hello”",
                11,
            ),
        ] {
            let preview = WritingPreview::new(
                setting,
                &Default::default(),
                || panic!("unrelated image settings"),
                Instant::now(),
            );
            let Scene::Typing {
                keys,
                comparison: Some(pair),
            } = preview.scene
            else {
                panic!("missing comparison")
            };
            assert_eq!(pair.input, raw);
            let result = &keys[pair.result_index];
            assert_eq!((result.text.as_str(), result.caret), (expected, caret));
        }
    }

    #[test]
    fn writing_preview_runs_the_real_input_rules() {
        let pair = script(Setting::MarkdownAutoPair);
        assert_eq!((pair[1].text.as_str(), pair[1].caret), ("A **", 3));
        assert_eq!(pair[6].text, pair[7].text);
        assert_eq!(pair[7].caret, pair[6].caret + 1);
        assert_eq!(pair.last().unwrap().text, "A *quiet* day");
        let tab = script(Setting::MarkdownTabEscape);
        assert_eq!(tab[0].caret + 2, tab[1].caret);
        assert_eq!(tab.last().unwrap().text, "**Hello** world");
        assert_eq!(
            script(Setting::AutoSpaceCjk).last().unwrap().text,
            "我用 Plinth 写作"
        );
        assert_eq!(script(Setting::CjkShortcuts)[1].text, "# ");
    }

    #[test]
    fn writing_preview_converts_rich_text_and_places_the_heading_caret() {
        for source in [
            "带上**相机**",
            "Pack **film**",
            t!("settings-demo-clipboard"),
        ] {
            for copy in [true, false] {
                assert_eq!(
                    ClipboardSample::convert(source, copy).as_deref(),
                    Some(source)
                );
            }
        }
        let new = script(Setting::NewDocDefaultH1);
        assert_eq!((new[1].text.as_str(), new[1].caret), ("# ", 2));
        let heading = script(Setting::HeadingShortcutsTypora);
        for (keys, prefix) in [(new, "# "), (heading, "## ")] {
            let last = keys.last().unwrap();
            assert_eq!(
                last.text,
                format!("{prefix}{}", t!("settings-demo-heading-word"))
            );
            assert_eq!(last.caret, last.text.chars().count());
        }
    }

    #[test]
    fn writing_preview_replays_punctuation_and_spelling() {
        let quotes = script(Setting::MarkdownSmartQuotes);
        assert_eq!(quotes[1].text, "Say “”");
        assert_eq!(quotes.last().unwrap().text, "Say “hello”");
        let dashes = script(Setting::MarkdownSmartDashes);
        assert_eq!(dashes[2].text, "Wait–");
        assert_eq!(dashes[3].text, "Wait—");
        assert_eq!(
            script(Setting::MarkdownTextReplacements)
                .last()
                .unwrap()
                .text,
            "A → B"
        );
        for (setting, end) in [
            (Setting::AutoPairCjk, "重读《小王子》"),
            (Setting::CornerQuotes, "她说：「明天见」"),
        ] {
            let keys = script(setting);
            assert_eq!(keys[1].caret + 1, keys[1].text.chars().count());
            assert_eq!(keys.last().unwrap().text, end);
            assert_eq!(keys.last().unwrap().caret, end.chars().count());
        }
        let spell = script(Setting::SpellCheck);
        let word = spell.last().unwrap();
        assert_eq!(&word.text[word.misspelling.clone().unwrap()], "wrold");
        assert_eq!(
            script(Setting::SpellAutoCorrect).last().unwrap().text,
            "Hello world!"
        );
    }

    #[test]
    fn writing_preview_markdown_samples_render_the_advertised_syntax() {
        use Setting::*;
        use plinth_preview::markdown::{Block, Style, parse};
        for setting in [
            MarkdownHideSyntax,
            MarkdownExtHighlight,
            MarkdownExtSuperSub,
            MarkdownExtWikiLinks,
            MarkdownExtComments,
            MarkdownExtEmoji,
            MarkdownExtAutolink,
            MarkdownExtCallouts,
            MarkdownMathEnabled,
            MarkdownPreserveLineBreaks,
            MarkdownMathSingleDollar,
            MarkdownMathLatexDelimiters,
        ] {
            let p = WritingPreview::new(
                setting,
                &Default::default(),
                Default::default,
                Instant::now(),
            );
            let Scene::Markdown(page) = &p.scene else {
                panic!("{setting:?}")
            };
            let mut ms = 0;
            while p.sample(ms).index == 0 {
                let (text, next) = page.typing(ms);
                assert!(page.source.starts_with(text));
                assert!(next > ms);
                assert_eq!(p.sample(ms).delay, next - ms);
                ms = next;
            }
            assert_eq!(page.typing(ms - 1).0, page.source);
            assert_eq!(p.moment(false).glide(), 1.0);
            if setting == MarkdownPreserveLineBreaks {
                let first = page.source.split_once('\n').unwrap().0;
                assert_eq!(page.typing(0).0, first);
                assert_eq!(page.typing(500).0, format!("{first}\n"));
                continue;
            }
            let parsed = parse(page.source);
            if setting == MarkdownMathEnabled {
                assert!(matches!(
                    parsed.blocks.as_slice(),
                    [Block::Paragraph(_), Block::Math(..)]
                ));
                continue;
            }
            if setting == MarkdownExtCallouts {
                assert!(matches!(
                    parsed.blocks.as_slice(),
                    [Block::Quote(Some(_), _)]
                ));
                continue;
            }
            let [Block::Paragraph(line)] = parsed.blocks.as_slice() else {
                panic!("{setting:?}")
            };
            let styled = |flag| line.runs().any(|(_, style)| style.has(flag));
            let ok = match setting {
                MarkdownHideSyntax => styled(Style::STRONG),
                MarkdownExtHighlight => styled(Style::MARK),
                MarkdownExtSuperSub => styled(Style::SUP) && styled(Style::SUB),
                MarkdownExtWikiLinks | MarkdownExtAutolink => {
                    !line.links.is_empty() && line.runs().any(|(_, style)| style.link != 0)
                }
                MarkdownExtComments => {
                    !line.text.contains("%%") && line.text.len() < page.source.len()
                }
                MarkdownExtEmoji => line.text.contains('🎉'),
                MarkdownMathSingleDollar | MarkdownMathLatexDelimiters => styled(Style::MATH),
                _ => unreachable!(),
            };
            assert!(ok, "{setting:?} {:?}", line.text);
        }
    }

    #[test]
    fn writing_preview_glides_then_sleeps_until_the_next_key_and_repeats() {
        let p = WritingPreview::new(
            Setting::MarkdownTabEscape,
            &Default::default(),
            Default::default,
            Instant::now(),
        );
        assert_eq!(p.sample(0).delay, 760);
        assert_eq!(p.sample(760).glide(), 0.0);
        assert_eq!(p.sample(850).delay, 16);
        assert_eq!(p.sample(1360).delay, 60);
        assert_eq!(p.sample(p.duration()).index, 0);
        assert_eq!(p.sample(p.duration()).opacity, 0.0);
        assert_eq!(p.moment(false).index, 1);
    }
}
