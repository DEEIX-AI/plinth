//! 表单对话框的几何：窗口正中一张卡片，左边一列右对齐的名称，右边是只读信息与输入框；
//! 卡片底部右对齐「取消」「确认」两个按钮。

use super::*;

/// 对话框的宽度（逻辑像素）。
const QUESTION_W: f32 = 520.0;
/// 对话框的名称列宽度（逻辑像素）。
const QUESTION_LABEL_W: f32 = 76.0;

/// 对话框里可以点的部件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogPart {
    /// 右上角的关闭按钮。
    Close,
    /// 「取消」。
    Cancel,
    /// 主按钮。
    Confirm,
    /// 第一个输入框。
    Branch,
    /// 第二个输入框。
    Second,
    /// 第三个输入框。
    Third,
}

/// 表单对话框的整套几何；绘制、悬停和点击都从这里取位置。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DialogLayout {
    /// 卡片。
    pub card: Rect,
    /// 只读信息行。
    pub values: Vec<Rect>,
    /// 第一个输入框。
    pub branch: Rect,
    /// 第二个输入框。
    pub second: Rect,
    /// 第三个输入框。
    pub third: Rect,
    /// 顶部的标题行。
    pub header: Rect,
    /// 关闭按钮。
    pub close: Rect,
    /// 每行左边的名称。
    pub labels: Vec<Rect>,
    /// 「取消」。
    pub cancel: Rect,
    /// 主按钮。
    pub confirm: Rect,
    /// Wrapped text for a read-only dialog.
    pub(crate) body_lines: Vec<String>,
}

impl DialogLayout {
    /// 计算表单对话框的几何：`values` 是只读信息的行数，`inputs` 是输入框的个数（最多 3 个）。
    pub fn question(window: Rect, values: usize, inputs: usize) -> Self {
        Self::form(window, values, inputs, 0.)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn reading(
        window: Rect,
        text: &str,
        extra: f32,
        mut measure: impl FnMut(&str) -> f32,
    ) -> Self {
        let width = (QUESTION_W.min(window.w - 2. * SETTINGS_MARGIN) - 2. * SETTINGS_PAD).max(1.);
        let body_lines: Vec<_> = text
            .lines()
            .flat_map(|line| wrap_text(line, width, &mut measure))
            .map(str::to_owned)
            .collect();
        let room = (window.h - SETTINGS_HEADER - SETTINGS_PAD - SETTINGS_CONTROL_H - 32.).max(0.);
        let height = (extra + body_lines.len() as f32 * SETTINGS_DESC_LINE).min(room);
        let mut layout = Self::form(window, 0, 0, height);
        layout.body_lines = body_lines;
        layout
    }

    fn form(window: Rect, values: usize, inputs: usize, body_height: f32) -> Self {
        let w = QUESTION_W.min(window.w - SETTINGS_MARGIN * 2.0).max(0.0);
        let inner = (w - SETTINGS_PAD * 2.0).max(0.0);
        let x = SETTINGS_PAD;
        let cx = x + QUESTION_LABEL_W + DIALOG_LABEL_GAP;
        let cw = (inner - QUESTION_LABEL_W - DIALOG_LABEL_GAP).max(0.0);
        let header = Rect::new(0.0, 0.0, w, SETTINGS_HEADER);
        let close = Rect::new(
            w - 12.0 - BUTTON,
            (SETTINGS_HEADER - BUTTON) / 2.0,
            BUTTON,
            BUTTON,
        );
        let mut y = header.bottom() + 4.0 + body_height;
        let mut labels = Vec::new();
        let mut row = |y: &mut f32| {
            labels.push(Rect::new(x, *y, QUESTION_LABEL_W, DIALOG_FIELD_H));
            let control = Rect::new(cx, *y, cw, DIALOG_FIELD_H);
            *y += DIALOG_FIELD_H + DIALOG_GAP;
            control
        };
        let rows: Vec<Rect> = (0..values).map(|_| row(&mut y)).collect();
        let fields: Vec<Rect> = (0..inputs).map(|_| row(&mut y)).collect();
        y += 6.0;
        let confirm = Rect::new(
            x + inner - DIALOG_BUTTON_W,
            y,
            DIALOG_BUTTON_W,
            SETTINGS_CONTROL_H,
        );
        let cancel = Rect::new(
            confirm.x - 8.0 - DIALOG_BUTTON_W,
            y,
            DIALOG_BUTTON_W,
            SETTINGS_CONTROL_H,
        );
        let h = confirm.bottom() + SETTINGS_PAD;
        let room = (window.h - h).max(0.0);
        let (dx, dy) = (
            (window.x + (window.w - w) / 2.0).round(),
            (window.y + room * 0.42).round(),
        );
        let at = |r: Rect| Rect::new(r.x + dx, r.y + dy, r.w, r.h);
        let field = |i: usize| fields.get(i).map_or(Rect::default(), |&r| at(r));
        DialogLayout {
            card: at(Rect::new(0.0, 0.0, w, h)),
            values: rows.iter().map(|&r| at(r)).collect(),
            second: field(1),
            third: field(2),
            header: at(header),
            close: at(close),
            labels: labels.into_iter().map(at).collect(),
            branch: field(0),
            cancel: at(cancel),
            confirm: at(confirm),
            body_lines: Vec::new(),
        }
    }

    /// 返回 `(x, y)` 处可点击的部件；落在部件之外时返回 `None`。
    pub fn part_at(&self, x: f32, y: f32) -> Option<DialogPart> {
        let parts = [
            (self.close, DialogPart::Close),
            (self.cancel, DialogPart::Cancel),
            (self.confirm, DialogPart::Confirm),
            (self.branch, DialogPart::Branch),
            (self.second, DialogPart::Second),
            (self.third, DialogPart::Third),
        ];
        parts
            .into_iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, part)| part)
    }
}
