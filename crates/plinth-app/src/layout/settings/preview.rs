//! 设置行预览按钮和浮层。渲染、悬停、点击共用逻辑坐标。

use super::*;
use plinth_cpui::popover::clamp_rect;
use plinth_i18n::t;

/// 所有入口共用这一份演示清单。只保存短文本，用户打开后才生成逐键帧或排版。
#[derive(Clone, Copy, Debug)]
pub(crate) enum PreviewExample {
    Keys {
        initial: &'static str,
        input: &'static str,
        start_ms: u64,
    },
    Markdown(&'static str),
    Toolbar,
    Task,
    Focus,
    Typewriter,
}

impl Setting {
    pub(crate) fn has_preview(self) -> bool {
        self.preview_example().is_some()
    }

    pub(crate) fn preview_example(self) -> Option<PreviewExample> {
        use PreviewExample::*;
        let keys = |initial, input, start_ms| Keys {
            initial,
            input,
            start_ms,
        };
        Some(match self {
            Self::MarkdownAutoPair => keys("A ", "*quiet* day", 390),
            Self::MarkdownTabEscape => keys("**Hello**", "\t world", 760),
            Self::AutoSpaceCjk => keys("我用", "Plinth写作", 450),
            Self::CjkShortcuts => keys("＃", t!("settings-demo-heading-word"), 710),
            Self::MarkdownSmartQuotes => keys("Say ", "\"hello\"", 490),
            Self::MarkdownSmartDashes => keys("Wait", "---what?", 530),
            Self::MarkdownTextReplacements => keys("A ", "-> B", 520),
            Self::AutoPairCjk => keys("重读", "《小王子》", 480),
            Self::CornerQuotes => keys("她说：", "“明天见”", 490),
            Self::SpellCheck | Self::SpellAutoCorrect => keys("Hello ", "wrold!", 430),
            Self::MarkdownFocus => Focus,
            Self::MarkdownTypewriter => Typewriter,
            Self::SelectionToolbar => Toolbar,
            Self::MarkdownTaskStrikethrough => Task,
            Self::MarkdownHideSyntax => Markdown(t!("settings-demo-hide-syntax")),
            Self::MarkdownExtHighlight => Markdown(t!("settings-demo-highlight")),
            Self::MarkdownExtSuperSub => Markdown("H~2~O   ·   x^2^ + y^2^"),
            Self::MarkdownExtWikiLinks => Markdown(t!("settings-demo-wiki")),
            Self::MarkdownExtComments => Markdown(t!("settings-demo-comment")),
            Self::MarkdownExtEmoji => Markdown(t!("settings-demo-emoji")),
            Self::MarkdownExtAutolink => Markdown("https://example.com"),
            Self::MarkdownExtCallouts => Markdown(t!("settings-demo-callout")),
            Self::MarkdownMathSingleDollar => Markdown("$E = mc^2$"),
            Self::MarkdownMathLatexDelimiters => Markdown(r"\(a^2 + b^2 = c^2\)"),
            _ => return None,
        })
    }
}

pub(super) fn trigger(
    setting: Setting,
    row: Rect,
    control: Rect,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> Option<Rect> {
    if !setting.has_preview() {
        return None;
    }
    let room = description_room(row, control);
    let label = measure(SettingsMeasure::UiText(setting.label())).ceil() + 4.0;
    let full = measure(SettingsMeasure::SmallText(t!("settings-preview"))).ceil() + 29.0;
    let width = if room >= label + full + 4.0 {
        full
    } else {
        24.0
    };
    if room < width {
        return None;
    }
    let x = row.x + SETTINGS_INSET + (label + 4.0).min(room - width);
    let y = row.y
        + if row.h >= SETTINGS_ROW_TALL {
            7.0
        } else {
            (row.h - 24.0) / 2.0
        };
    Some(Rect::new(x, y, width, 24.0))
}

impl SettingsLayout {
    /// 整行都能唤出预览入口，点击范围仍然只有按钮本身。
    pub(crate) fn preview_row_at(&self, pointer: Option<(f32, f32)>) -> Option<Setting> {
        let (x, y) = pointer?;
        if !self.body.contains(x, y) {
            return None;
        }
        self.rows
            .iter()
            .find(|row| row.preview.is_some() && row.row.contains(x, y))
            .map(|row| row.setting)
    }

    /// 悬浮层以入口为中心，沿设置行的上下边缘避让说明文字。
    pub fn preview(&self, setting: Setting) -> Option<Rect> {
        const MARGIN: f32 = 8.0;
        const GAP: f32 = 9.0;
        let row = self.row(setting)?;
        let trigger = row.preview?;
        let height = match setting {
            Setting::SelectionToolbar => 116.0,
            Setting::MarkdownExtCallouts => 144.0,
            Setting::MarkdownTaskStrikethrough => 104.0,
            Setting::MarkdownFocus => 146.0,
            Setting::MarkdownTypewriter => 154.0,
            _ => 82.0,
        };
        // 顶部固定标题不算可用空间。两边都够时尽量向组外展开，
        // 否则取空间大的一侧，极矮窗口也尽量少遮挡当前行。
        let above = row.row.y - self.body.y - MARGIN - GAP;
        let below = self.body.bottom() - row.row.bottom() - MARGIN - GAP;
        let down = if above >= height && below >= height {
            row.prefer_preview_below
        } else {
            below > above
        };
        let top = if down {
            row.row.bottom() + GAP
        } else {
            row.row.y - GAP - height
        };
        let width = 304.0_f32.min(self.body.w.max(248.0));
        let left = (trigger.x + trigger.w / 2.0 - width / 2.0).max(row.row.x + 6.0);
        Some(clamp_rect(
            Rect::new(left, top, width, height),
            self.body,
            MARGIN,
        ))
    }
}
