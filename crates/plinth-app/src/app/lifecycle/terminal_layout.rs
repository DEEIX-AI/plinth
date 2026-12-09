//! 终端面板在窗口中的停靠、全屏填充与过渡动画布局。

use super::*;

impl App {
    /// 终端面板开着时从编辑区卡片下面切出一张卡片：编辑区变矮，两张卡片之间留间距，间距里
    /// 可以上下拖动改面板高度。
    ///
    /// 放在右边时（`terminal.position`）从编辑区右边切出整个一栏，间距里左右拖动改面板宽度；
    /// 窗口放不下最小尺寸时面板不显示。动画里面板只露出一部分，这时间距不能拖。最大化时两种
    /// 位置相同：面板铺满编辑区一栏（连同顶栏那一行），编辑区不占地方，见
    /// [`Self::place_full_terminal`]。
    pub(super) fn place_terminal(&mut self) {
        let (shown, right) = self.terminal_shown();
        let full = self.terminal_fill();
        let l = &mut self.layout;
        l.terminal = Rect::default();
        l.terminal_divider = Rect::default();
        l.column = Rect::default();
        if shown <= 0.0 {
            self.terminal.drawn_right = right;
            return;
        }
        // 编辑区一栏：顶栏那一行连同下面的编辑区。
        let column = Rect::new(
            l.top_bar.x,
            l.top_bar.y,
            l.top_bar.w,
            l.editor.bottom() - l.top_bar.y,
        );
        l.column = column;
        if full >= 1.0 {
            self.terminal.drawn_right = right;
            self.place_full_terminal(column, shown, right);
            return;
        }
        let fits_right =
            column.w - terminal::EDITOR_MIN_WIDTH - TERMINAL_GAP >= terminal::MIN_WIDTH;
        let fits_bottom = l.editor.h - terminal::EDITOR_MIN - TERMINAL_GAP >= terminal::MIN_HEIGHT;
        let drawn_right = match (right, fits_right, fits_bottom) {
            (true, true, _) | (false, true, false) => true,
            (true, false, true) | (false, _, true) => false,
            _ => {
                self.terminal.drawn_right = right;
                self.place_full_terminal(column, shown, right);
                return;
            }
        };
        self.terminal.drawn_right = drawn_right;
        if drawn_right {
            let l = &mut self.layout;
            let room = l.editor.w - terminal::EDITOR_MIN_WIDTH - TERMINAL_GAP;
            let w = match self.terminal.width {
                w if w > 0.0 => w,
                _ => terminal::DEFAULT_WIDTH,
            };
            let w = w.clamp(terminal::MIN_WIDTH, room);
            let shrink = ((w + TERMINAL_GAP) * shown).round();
            for rect in [&mut l.top_bar, &mut l.tabs, &mut l.editor, &mut l.text] {
                rect.w = (rect.w - shrink).max(0.0);
            }
            // 查找条贴着编辑区右边；⌘P 面板在编辑区里居中，放不下时变窄。
            l.search.x -= shrink;
            if l.picker.w > 0.0 {
                l.picker.w = l.picker.w.min(l.editor.w - 48.0).max(0.0);
                l.picker.x = (l.editor.x + (l.editor.w - l.picker.w) / 2.0).round();
            }
            let top = l.top_bar.y;
            let h = l.editor.bottom() - top;
            l.terminal = Rect::new(l.editor.right() + TERMINAL_GAP, top, w, h);
            if shown >= 1.0 {
                l.terminal_divider = Rect::new(l.editor.right() - 2.5, top, 6.0, h);
            }
        } else {
            let l = &mut self.layout;
            let room = l.editor.h - terminal::EDITOR_MIN - TERMINAL_GAP;
            let h = match self.terminal.height {
                h if h > 0.0 => h,
                _ => terminal::DEFAULT_HEIGHT,
            };
            let h = h.clamp(terminal::MIN_HEIGHT, room);
            let shrink = ((h + TERMINAL_GAP) * shown).round();
            for rect in [&mut l.editor, &mut l.gutter, &mut l.text] {
                rect.h = (rect.h - shrink).max(0.0);
            }
            l.terminal = Rect::new(l.editor.x, l.editor.bottom() + TERMINAL_GAP, l.editor.w, h);
            if shown >= 1.0 {
                l.terminal_divider =
                    Rect::new(l.editor.x, l.editor.bottom() - 2.5, l.editor.w, 6.0);
            }
        }
        let l = &mut self.layout;
        // 最大化、还原途中：编辑区按平常的大小排好不动，面板在平常的位置和整栏之间伸缩，
        // 盖在编辑区上面；途中分隔条不能拖。
        if full > 0.0 {
            let from = l.terminal;
            let mix = |a: f32, b: f32| (a + (b - a) * full).round();
            l.terminal = Rect::new(
                mix(from.x, column.x),
                mix(from.y, column.y),
                mix(from.w, column.w),
                mix(from.h, column.h),
            );
            l.terminal_divider = Rect::default();
        }
    }

    /// 最大化的面板：铺满编辑区一栏 `column`，编辑区、标签栏都不占地方；⌘P 面板仍在这一栏
    /// 中间，浮在面板上。
    ///
    /// 打开、收起的动画里面板整个从窗口边上滑进滑出（下面的滑到状态栏后面，右边的滑出窗口），
    /// 这时编辑区照常显示在它后面。
    fn place_full_terminal(&mut self, column: Rect, shown: f32, right: bool) {
        let l = &mut self.layout;
        let slide = 1.0 - shown;
        l.terminal = if right {
            let dx = ((column.w + TERMINAL_GAP) * slide).round();
            Rect::new(column.x + dx, column.y, column.w, column.h)
        } else {
            let dy = ((column.h + TERMINAL_GAP) * slide).round();
            Rect::new(column.x, column.y + dy, column.w, column.h)
        };
        if shown < 1.0 {
            return;
        }
        for rect in [
            &mut l.top_bar,
            &mut l.tabs,
            &mut l.editor,
            &mut l.gutter,
            &mut l.text,
        ] {
            rect.w = 0.0;
        }
        l.search = Rect::default();
    }

    /// 终端面板铺满编辑区一栏的程度：0 是平常的大小，1 是铺满；最大化、还原时随时钟过渡。
    pub(crate) fn terminal_fill(&self) -> f32 {
        match self.terminal.grow {
            Some(clock) if self.terminal.maximized => clock.progress(),
            Some(clock) => 1.0 - clock.progress(),
            None if self.terminal.maximized => 1.0,
            None => 0.0,
        }
    }
}
