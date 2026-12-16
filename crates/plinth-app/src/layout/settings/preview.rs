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
    Typography(&'static str),
    Code(&'static str),
    Clipboard(&'static str),
    Files,
    Workspace,
    Bullets(&'static str),
    Link,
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
            Self::MarkdownTypewriter | Self::MarkdownTypewriterSyncFocus => Typewriter,
            Self::MarkdownCopyAsMarkdown | Self::MarkdownPasteHtmlAsMarkdown => {
                Clipboard(t!("settings-demo-clipboard"))
            }
            Self::MarkdownLinkClick => Link,
            Self::Outline
            | Self::FileTreeSortOrder
            | Self::FilesVisibility
            | Self::FilesExclude
            | Self::TreeMenuStyle
            | Self::SidebarDensity
            | Self::LayoutPreset
            | Self::TabBarMode => Workspace,
            Self::FirstLineIndent | Self::ParagraphSpacing | Self::ContentWidth => {
                Typography(t!("settings-demo-page"))
            }
            Self::MarkdownDropFileAction
            | Self::CompactFolders
            | Self::HideMarkdownExt
            | Self::AutoUpdateLinksOnRename
            | Self::ImageFolder
            | Self::ImageName
            | Self::ImageRelativePath
            | Self::ImageEscapeUrl => Files,
            Self::NewDocDefaultH1 => keys("", t!("settings-demo-heading-word"), 480),
            Self::HeadingShortcutsTypora => keys(t!("settings-demo-heading-word"), "", 800),
            Self::SelectionToolbar => Toolbar,
            Self::MarkdownTaskStrikethrough => Task,
            Self::MarkdownHideSyntax => Markdown(t!("settings-demo-hide-syntax")),
            Self::MarkdownPreserveLineBreaks => Markdown(t!("settings-demo-line-break")),
            Self::MarkdownBulletMarker => Bullets(t!("settings-demo-task-second")),
            Self::MarkdownFrontMatterView => Markdown(t!("settings-demo-properties")),
            Self::MarkdownHideEmptyFrontMatter => Markdown(t!("settings-demo-empty-properties")),
            Self::MarkdownExtHighlight => Markdown(t!("settings-demo-highlight")),
            Self::MarkdownExtSuperSub => Markdown("H~2~O   ·   x^2^ + y^2^"),
            Self::MarkdownExtWikiLinks => Markdown(t!("settings-demo-wiki")),
            Self::MarkdownExtFootnotes => Markdown(t!("settings-demo-footnote")),
            Self::MarkdownExtToc => Markdown(t!("settings-demo-toc")),
            Self::MarkdownCodeLineNumbers => Code("const x = 3;\nconst y = 4;\nx + y;"),
            Self::MarkdownCodeWordWrap => Code("const path = \"notes/travel/kyoto.md\";"),
            Self::MarkdownTableHorizontalScroll => Markdown(t!("settings-demo-train")),
            Self::MarkdownMermaidEnabled => Markdown(t!("settings-demo-flow")),
            Self::MarkdownDiagramCollapseTall => Markdown(t!("settings-demo-long-flow")),
            Self::MarkdownMathAlign => Markdown(t!("settings-demo-equation")),
            Self::MarkdownExtComments => Markdown(t!("settings-demo-comment")),
            Self::MarkdownExtEmoji => Markdown(t!("settings-demo-emoji")),
            Self::MarkdownExtAutolink => Markdown("https://example.com"),
            Self::MarkdownExtCallouts => Markdown(t!("settings-demo-callout")),
            Self::MarkdownMathEnabled => Markdown("$$\nA = \\frac{b \\cdot h}{2}\n$$"),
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
    let width = 24.0;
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
    /// 只跟踪有演示的分组，避免其他页面在鼠标经过时启动空的淡入动画。
    pub(crate) fn preview_group_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.body.contains(x, y) {
            return None;
        }
        let index = self.groups.iter().position(|group| group.contains(x, y))?;
        self.rows
            .iter()
            .any(|row| {
                row.preview.is_some()
                    && self.groups[index].contains(row.row.x + 1.0, row.row.y + 1.0)
            })
            .then_some(index)
    }

    /// 标题和图标共用一条 24 像素高的区域，不包括说明和控件。标题本身保留原点击行为。
    pub(crate) fn preview_title_at(&self, x: f32, y: f32) -> Option<Setting> {
        if !self.body.contains(x, y) {
            return None;
        }
        let row = self.rows.iter().find(|r| r.row.contains(x, y))?;
        let icon = row.preview?;
        let left = row.row.x + SETTINGS_INSET;
        Rect::new(left, icon.y, icon.x - left, icon.h)
            .contains(x, y)
            .then_some(row.setting)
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
            Setting::MarkdownExtFootnotes | Setting::MarkdownCodeWordWrap => 124.0,
            Setting::MarkdownExtToc | Setting::MarkdownCodeLineNumbers => 148.0,
            Setting::MarkdownTaskStrikethrough | Setting::MarkdownPreserveLineBreaks => 104.0,
            Setting::MarkdownMathEnabled | Setting::MarkdownLinkClick => 120.0,
            Setting::MarkdownFocus => 146.0,
            Setting::MarkdownTypewriter | Setting::MarkdownTypewriterSyncFocus => 154.0,
            Setting::MarkdownTableHorizontalScroll | Setting::MarkdownDiagramCollapseTall => 166.0,
            Setting::MarkdownFrontMatterView => 196.0,
            Setting::MarkdownMermaidEnabled => 138.0,
            Setting::MarkdownHideEmptyFrontMatter | Setting::MarkdownMathAlign => 120.0,
            Setting::MarkdownBulletMarker => 104.0,
            Setting::CompactFolders | Setting::MarkdownDropFileAction => 138.0,
            Setting::HideMarkdownExt | Setting::AutoUpdateLinksOnRename => 124.0,
            Setting::Outline | Setting::LayoutPreset => 168.0,
            Setting::FileTreeSortOrder | Setting::SidebarDensity | Setting::TabBarMode => 144.0,
            Setting::FilesVisibility | Setting::FilesExclude | Setting::TreeMenuStyle => 178.0,
            Setting::FirstLineIndent | Setting::ParagraphSpacing => 154.0,
            Setting::ContentWidth => 176.0,
            Setting::ImageFolder
            | Setting::ImageName
            | Setting::ImageRelativePath
            | Setting::ImageEscapeUrl => 106.0,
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
