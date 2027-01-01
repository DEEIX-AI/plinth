//! 表单外观与状态反馈。输入法、文本选区和异步任务由宿主管理。
use super::{Theme, UiCtx};
use crate::wrap::truncate_end;
use plinth_render::{Color, FontKind, Frame, Rect, rounded_outline};

/// 文本输入框与组合框的外观状态。
#[derive(Default, Clone, Copy)]
pub struct FieldChrome {
    /// 正在编辑。
    pub editing: bool,
    /// 鼠标在编辑区内。
    pub hovered: bool,
    /// 下拉菜单已展开。
    pub open: bool,
    /// 当前不可编辑。
    pub disabled: bool,
    /// 校验未通过。
    pub invalid: bool,
    /// 主题覆盖的边线。
    pub border: Option<Color>,
}

impl FieldChrome {
    /// 只绘制底色、描边与焦点环，不截获输入。
    pub fn paint(self, frame: &mut Frame<'_>, theme: &Theme, rect: Rect, clip: Rect) {
        let radius = theme.row_radius;
        if self.editing && !self.disabled {
            let ring = if self.invalid {
                theme.error
            } else {
                theme.accent.alpha(0.85)
            };
            let outer = if radius == 0. { 0. } else { radius + 1.5 };
            frame.rect_clipped(rect.inset(-1.5, -1.5), ring, outer, clip);
            frame.rect_clipped(rect, theme.surface, radius, clip);
            return;
        }
        let (bg, border) = if self.disabled {
            (
                if theme.dark {
                    Color::hex(0xffffff).alpha(0.04)
                } else {
                    Color::hex(0).alpha(0.025)
                },
                None,
            )
        } else if self.open {
            (theme.pill_bg_active(), Some(theme.hairline()))
        } else {
            (
                theme.pill_bg(self.hovered),
                self.border
                    .or_else(|| (!theme.dark).then_some(theme.surface_border)),
            )
        };
        frame.rect_clipped(rect, bg, radius, clip);
        if let Some(color) = self.invalid.then_some(theme.error).or(border) {
            frame.stroke(
                &rounded_outline(rect.x, rect.y, rect.w, rect.h, radius),
                1.,
                color,
                clip,
            );
        }
    }
}

/// 表单和列表中的单行反馈。
#[derive(Clone, Copy)]
pub enum Feedback<'a> {
    /// 暂时没有内容。
    Empty(&'a str),
    /// 字段校验或操作失败。
    Error(&'a str),
    /// 任务进度，取值 0 到 1。
    Progress(f32),
}
impl Feedback<'_> {
    /// 在指定区域内绘制，文字过长时在末尾截断。
    pub fn paint(self, frame: &mut Frame<'_>, ctx: UiCtx<'_>, rect: Rect, clip: Rect) {
        let clip = clip.intersect(rect);
        if clip.w <= 0. || clip.h <= 0. {
            return;
        }
        let theme = ctx.theme;
        let (text, color) = match self {
            Self::Progress(value) => {
                let h = rect.h.min(4.);
                let track = Rect::new(rect.x, rect.y + (rect.h - h) / 2., rect.w, h);
                frame.rect_clipped(track, theme.divider, h / 2., clip);
                frame.rect_clipped(
                    Rect::new(track.x, track.y, track.w * value.clamp(0., 1.), h),
                    theme.accent,
                    h / 2.,
                    clip,
                );
                return;
            }
            Self::Empty(msg) => (msg, theme.text_muted),
            Self::Error(msg) => (msg, theme.error),
        };
        let size = ctx.font_small;
        let label = truncate_end(text, rect.w, |s| frame.measure(FontKind::Ui, size, s));
        frame.text(
            FontKind::Ui,
            size,
            rect.x,
            ctx.basis.baseline(rect, size),
            &label,
            color,
            clip,
        );
    }
}
