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
    Diff,
    LineNumbers,
    Workspace,
    Motion(Option<plinth_config::Motion>),
    Bullets(&'static str),
    Link,
    Toolbar,
    Task,
    HeadingFold,
    HeadingDrag,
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
            Self::UiAnimations => Motion(None),
            Self::Motion(effect) => Motion(Some(effect)),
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
            Self::MarkdownCopyAsMarkdown | Self::MarkdownPasteHtmlAsMarkdown => {
                Clipboard(t!("settings-demo-clipboard"))
            }
            Self::MarkdownLinkClick => Link,
            Self::Outline
            | Self::FilesExclude
            | Self::TreeMenuStyle
            | Self::LayoutPreset
            | Self::TabBarMode => Workspace,
            Self::MarkdownFontSize
            | Self::LineHeight
            | Self::ParagraphSpacing
            | Self::FirstLineIndent => Typography(t!("settings-demo-page")),
            Self::DiffInline => Diff,
            Self::LineNumbers => LineNumbers,
            Self::MarkdownDropFileAction
            | Self::CompactFolders
            | Self::AutoUpdateLinksOnRename
            | Self::ImageLocation
            | Self::ImageAskName
            | Self::ImageInsertAction
            | Self::ImageLocalizeRemote
            | Self::ImageName
            | Self::ImageRelativePath
            | Self::ImageEscapeUrl => Files,
            Self::NewDocDefaultH1 => keys("", t!("settings-demo-heading-word"), 480),
            Self::HeadingShortcutsTypora => keys(t!("settings-demo-heading-word"), "", 800),
            Self::MarkdownCollapsibleHeadings => HeadingFold,
            Self::MarkdownDragHeadingSection => HeadingDrag,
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
            Self::MarkdownCodeWordWrap => {
                Code("const path = \"notes/travel/kyoto.md\";\nopen(path);")
            }
            Self::MarkdownTableHorizontalScroll => Markdown(t!("settings-demo-train")),
            Self::MarkdownMermaidEnabled => Markdown(t!("settings-demo-flow")),
            Self::MarkdownDiagramCollapseTall => Markdown(t!("settings-demo-long-flow")),
            Self::MarkdownExtComments => Markdown(t!("settings-demo-comment")),
            Self::MarkdownExtEmoji => Markdown(t!("settings-demo-emoji")),
            Self::MarkdownExtAutolink => Markdown("https://example.com"),
            Self::MarkdownExtCallouts => Markdown(t!("settings-demo-callout")),
            Self::MarkdownMathEnabled => Markdown(t!("settings-demo-equation")),
            Self::MarkdownMathSingleDollar => Markdown("$E = mc^2$"),
            Self::MarkdownMathLatexDelimiters => Markdown(r"\(a^2 + b^2 = c^2\)"),
            _ => return None,
        })
    }
}

pub(super) fn trigger(
    setting: Setting,
    text: Rect,
    measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
) -> Option<Rect> {
    let width = 24.0;
    if !setting.has_preview() || text.w < width {
        return None;
    }
    let label = measure(SettingsMeasure::Title(setting.label())).ceil();
    let x = text.x + (label + 8.0).min(text.w - width);
    let y = text.y
        + if text.h >= SETTINGS_ROW_TALL {
            7.0
        } else {
            (text.h - width) / 2.0
        };
    Some(Rect::new(x, y, width, width))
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
            Setting::UiAnimations | Setting::Motion(_) => 144.0,
            Setting::SelectionToolbar => 116.0,
            Setting::MarkdownExtCallouts => 144.0,
            Setting::MarkdownExtFootnotes => 124.0,
            Setting::MarkdownExtToc | Setting::MarkdownCodeWordWrap => 148.0,
            Setting::MarkdownTaskStrikethrough | Setting::MarkdownPreserveLineBreaks => 104.0,
            Setting::MarkdownMathEnabled | Setting::MarkdownLinkClick => 120.0,
            Setting::MarkdownFocus => 146.0,
            Setting::MarkdownTypewriter => 154.0,
            Setting::MarkdownTableHorizontalScroll | Setting::MarkdownDiagramCollapseTall => 166.0,
            Setting::MarkdownCollapsibleHeadings => 148.0,
            Setting::MarkdownDragHeadingSection => 158.0,
            Setting::MarkdownFrontMatterView => 196.0,
            Setting::MarkdownMermaidEnabled => 138.0,
            Setting::MarkdownHideEmptyFrontMatter => 120.0,
            Setting::MarkdownBulletMarker => 104.0,
            Setting::CompactFolders | Setting::MarkdownDropFileAction => 138.0,
            Setting::AutoUpdateLinksOnRename => 124.0,
            Setting::Outline | Setting::LayoutPreset => 168.0,
            Setting::TabBarMode => 144.0,
            Setting::FilesExclude | Setting::TreeMenuStyle => 178.0,
            Setting::MarkdownFontSize
            | Setting::LineHeight
            | Setting::ParagraphSpacing
            | Setting::FirstLineIndent => 212.0,
            Setting::ImageLocation
            | Setting::ImageAskName
            | Setting::ImageName
            | Setting::DiffInline => 144.0,
            Setting::LineNumbers => 148.0,
            Setting::ImageInsertAction | Setting::ImageLocalizeRemote => 138.0,
            Setting::ImageRelativePath | Setting::ImageEscapeUrl => 106.0,
            _ => 82.0,
        };
        // 优先避开整行。上下都不够时，移到标题右侧，只借用控件上、下方的空白，
        // 以免夹回视口时盖住播放按钮或拦截输入框和分段控件的点击。
        let mut anchor = row.row;
        let preferred: f32 = match setting {
            Setting::MarkdownFontSize
            | Setting::LineHeight
            | Setting::ParagraphSpacing
            | Setting::FirstLineIndent
            | Setting::ImageLocation
            | Setting::ImageAskName
            | Setting::ImageRelativePath
            | Setting::ImageEscapeUrl
            | Setting::ImageInsertAction => 376.0,
            _ => 304.0,
        };
        let mut width = preferred.min(self.body.w.max(248.0));
        let mut left = (trigger.x + trigger.w / 2.0 - width / 2.0).max(row.row.x + 6.0);
        let space = |r: Rect| {
            (
                r.y - self.body.y - MARGIN - GAP,
                self.body.bottom() - r.bottom() - MARGIN - GAP,
            )
        };
        let (above, below) = space(anchor);
        let side = trigger.right() + GAP;
        let side_width = self.body.right() - MARGIN - side;
        // 英文标题与分段控件分成两行时，标题右侧仍可借用控件上方的空间。
        if above.max(below) < height && side_width >= 220.0 {
            left = side;
            width = width.min(side_width);
            anchor = row.control;
        }
        let (above, below) = space(anchor);
        let height = height.min(above.max(below).max(0.0));
        if height == 0.0 {
            return None;
        }
        let down = if above >= height && below >= height {
            row.prefer_preview_below
        } else {
            below > above
        };
        let top = if down {
            anchor.bottom() + GAP
        } else {
            anchor.y - GAP - height
        };
        Some(clamp_rect(
            Rect::new(left, top, width, height),
            self.body,
            MARGIN,
        ))
    }
}
