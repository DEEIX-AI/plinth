//! 各视图共用的基础控件、卡片、列表状态与滚动条绘制原语。

use super::*;
pub(in crate::view) use crate::ui::widgets::ButtonKind as ButtonRole;

/// 卡片阴影超出卡片矩形的范围（逻辑像素）。
///
/// 由阴影参数决定：模糊半径 16、向下偏移 4、细边框 1 像素，合计 24。
pub(in crate::view) const CARD_SHADOW: f32 = 24.0;

/// Visual state for [`field_box`].
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::view) struct FieldBoxState {
    pub(in crate::view) focused: bool,
    pub(in crate::view) error: bool,
}

impl FieldBoxState {
    pub(in crate::view) const fn focused(focused: bool) -> Self {
        Self {
            focused,
            error: false,
        }
    }
}

/// Visual state for [`row_color`].
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::view) struct RowState {
    pub(in crate::view) selected: bool,
    pub(in crate::view) focused: bool,
    pub(in crate::view) hovered: bool,
}

/// Interaction state for [`draw_button`], [`draw_toggle`], and [`draw_toolbar_button`].
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::view) struct ButtonState {
    pub(in crate::view) hovered: bool,
    pub(in crate::view) active: bool,
}

impl ButtonState {
    pub(in crate::view) const fn hover(hovered: bool) -> Self {
        Self {
            hovered,
            active: false,
        }
    }
}

/// 绘制输入框的外框：平时没有边框，只在底色 `base` 上铺一层略深的中性色。
///
/// 有焦点时改为编辑区底色并加一圈强调色外环，出错时外环为错误色。侧栏的搜索框、提交信息框和
/// 日志标签的筛选框共用该函数。输入框不加边框：接近白色的侧栏上叠加多个浅色边框时层次混乱，
/// 只保留一层底色时层次更清楚。
///
/// 外环宽度为整数个物理像素（缩放倍数四舍五入，至少为 1）：输入框四边先对齐到物理像素，再向外
/// 扩出外环。缩放倍数不是整数（系统缩放 125%、界面缩放 110% 等）时，若按逻辑像素外扩 1，四边
/// 各自取整后宽度在 0 到 2 个物理像素之间，宽度不一致。
pub(in crate::view) fn field_box(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    base: Color,
    state: FieldBoxState,
) {
    let FieldBoxState { focused, error } = state;
    let p = &app.palette;
    let ring = if error {
        Some(p.error)
    } else if focused {
        Some(p.accent)
    } else {
        None
    };
    match ring {
        Some(color) => {
            let scale = frame.scale();
            let snap = |v: f32| (v * scale).round() / scale;
            let (x, y) = (snap(rect.x), snap(rect.y));
            let inner = Rect::new(x, y, snap(rect.right()) - x, snap(rect.bottom()) - y);
            let ring = scale.round().max(1.0) / scale;
            frame.rounded(inner.inset(-ring, -ring), color, RADIUS_ROW + ring);
            frame.rounded(inner, p.editor_bg, RADIUS_ROW);
        }
        None => frame.rounded(rect, workspace::over(base, p.hover_fill()), RADIUS_ROW),
    }
}

/// 侧栏中空列表说明的居中范围（逻辑像素）：顶栏以下的整个侧栏。
pub(in crate::view) fn sidebar_span(app: &App) -> Rect {
    let s = app.layout.sidebar;
    Rect::new(s.x, TOP_BAR_END, s.w, (s.bottom() - TOP_BAR_END).max(0.0))
}

/// 绘制列表为空时（没有结果、没有更改、尚无提交）的说明文字。
///
/// 标题一行使用正文字号和次要色，下方可附一行淡色小字作补充，放不下时按宽度折行。整块在
/// `span`（纵向范围）内上下居中，中线位于 `span` 高度的 45% 处，列表很矮时顶部至少留
/// 16 逻辑像素。
///
/// 居中参照 `span` 而非各自的列表：各视图的列表起始高度不同，按列表居中会使切换视图时说明
/// 文字上下跳动。返回最后一行的下沿，供调用方在说明下方继续排列按钮。
/// 居中说明文字的均衡折行（避免行尾出现 1–2 字孤字，优先在标点与空格处断开）。
pub(in crate::view) fn wrap_balanced_text(
    text: &str,
    room: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<&str> {
    fn trim_range(text: &str, mut start: usize, mut end: usize) -> (usize, usize) {
        while start < end && text[start..end].starts_with(' ') {
            start += 1;
        }
        while end > start && text[start..end].ends_with(' ') {
            end -= 1;
        }
        (start, end)
    }

    if text.is_empty() {
        return Vec::new();
    }
    if !room.is_finite() || room <= 0.0 {
        return vec![text];
    }
    let total_w = measure(text);
    if !total_w.is_finite() || total_w <= room {
        return vec![text];
    }
    let line_count = (total_w / room).ceil().clamp(2.0, text.len().max(2) as f32) as usize;
    let target = (total_w / line_count as f32).min(room);
    let is_break = |c: char| matches!(c, '；' | '。' | '，' | '、' | ' ' | ';' | ',');

    let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(line_count);
    let mut start = 0usize;
    let mut cur_w = 0.0f32;
    let mut last_punct: Option<usize> = None;

    for (i, c) in text.char_indices() {
        let cw = measure(c.encode_utf8(&mut [0; 4]));
        if cur_w + cw > room && i > start {
            let cut = last_punct
                .filter(|&p| p > start && measure(&text[start..p]) >= target * 0.65)
                .unwrap_or(i);
            let trimmed = trim_range(text, start, cut);
            if trimmed.0 < trimmed.1 {
                ranges.push(trimmed);
            }
            start = cut;
            while start < text.len() && text[start..].starts_with(' ') {
                start += 1;
            }
            cur_w = measure(&text[start..i]) + cw;
            last_punct = None;
        } else {
            cur_w += cw;
        }
        if is_break(c) {
            last_punct = Some(i + c.len_utf8());
        }
    }
    if start < text.len() {
        let trimmed = trim_range(text, start, text.len());
        if trimmed.0 < trimmed.1 {
            ranges.push(trimmed);
        }
    }

    // 若末行仅剩 1–2 个字符，则从倒数第二行匀出一个字符（避免孤字，且不超过 room）。
    while ranges.len() >= 2 {
        let n = ranges.len();
        let (ps, pe) = ranges[n - 2];
        let (ls, le) = ranges[n - 1];
        let last_len = text[ls..le].chars().count();
        let prev_len = text[ps..pe].chars().count();
        if last_len > 2 || prev_len <= 4 {
            break;
        }
        let Some((shift, _)) = text[ps..pe].char_indices().rev().find(|(_, c)| *c != ' ') else {
            break;
        };
        let split_at = ps + shift;
        let (_, new_pe) = trim_range(text, ps, split_at);
        let (new_ls, _) = trim_range(text, split_at, le);
        if new_pe <= ps
            || text[new_ls..le].chars().count() <= last_len
            || measure(&text[new_ls..le]) > room
        {
            break;
        }
        ranges[n - 2] = (ps, new_pe);
        ranges[n - 1] = (new_ls, le);
    }

    ranges
        .into_iter()
        .filter(|&(s, e)| s < e)
        .map(|(s, e)| &text[s..e])
        .collect()
}

pub(in crate::view) fn draw_empty_state(
    app: &App,
    frame: &mut Frame<'_>,
    (area, span): (Rect, Rect),
    title: &str,
    detail: Option<&str>,
) -> f32 {
    const TITLE_H: f32 = 22.0;
    const TITLE_DETAIL_GAP: f32 = 8.0;
    const DETAIL_ROW: f32 = 19.0;
    let p = &app.palette;
    let room = (area.w - 32.0).max(40.0);
    let title_size = (app.fonts.ui + 1.0).round();
    let title_faux = Faux {
        bold: false,
        italic: false,
        weight: Some(500),
    };
    let detail_size = app.fonts.ui_small;
    let detail_lines: Vec<&str> = detail.map_or_else(Vec::new, |d| {
        wrap_balanced_text(d, room, |s| frame.measure(FontKind::Ui, detail_size, s))
    });
    let detail_h = if detail_lines.is_empty() {
        0.0
    } else {
        TITLE_DETAIL_GAP + detail_lines.len() as f32 * DETAIL_ROW
    };
    let block = TITLE_H + detail_h;
    let top = (span.y + span.h * 0.45 - block / 2.0).max(area.y + 16.0);

    let tw = frame.measure_faux(FontKind::Ui, title_faux, title_size, title);
    let tx = area.x + ((area.w - tw) / 2.0).max(16.0);
    let title_row = Rect::new(area.x, top, area.w, TITLE_H);
    let baseline = ui_baseline(app, title_row, title_size);
    frame.text_faux(
        FontKind::Ui,
        title_faux,
        title_size,
        tx,
        baseline,
        title,
        p.cpui_theme().title_color(),
        area,
    );

    let mut y = top + TITLE_H + TITLE_DETAIL_GAP;
    for line in detail_lines {
        let row = Rect::new(area.x, y, area.w, DETAIL_ROW);
        let w = frame.measure(FontKind::Ui, detail_size, line);
        let x = area.x + ((area.w - w) / 2.0).max(16.0);
        label(frame, app, detail_size, (x, row), line, p.text_muted, area);
        y += DETAIL_ROW;
    }
    top + block
}

/// 返回列表行（文件树、搜索结果）的底色；不需要底色时返回 `None`。
///
/// 选中的行在有焦点时用强调的选中色，没有焦点时用不透明度减半的选中色，以便与悬停时的浅灰
/// 区分。未选中但悬停的行用浅色，其余行没有底色。
pub(in crate::view) fn row_color(p: &Palette, state: RowState) -> Option<Color> {
    let RowState {
        selected,
        focused,
        hovered,
    } = state;
    match (selected, hovered) {
        (true, _) if focused => Some(p.sidebar_selected_focused()),
        (true, _) => Some(p.sidebar_selected()),
        (false, true) => Some(p.hover_fill()),
        (false, false) => None,
    }
}

/// 按逻辑中心绘制。内置图形沿用既有笔画位置，位图起点对齐设备像素。
fn draw_resolved_icon(frame: &mut Frame<'_>, (cx, cy): (f32, f32), icon: FileIcon, clip: Rect) {
    match icon {
        FileIcon::Bitmap(icon) => {
            let scale = frame.scale();
            let origin = |center: f32| ((center - 8.0) * scale).round() / scale;
            let rect = Rect::new(origin(cx), origin(cy), 16.0, 16.0);
            frame.pixels_scaled(rect, icon.width, icon.height, &icon.rgba, clip);
        }
        FileIcon::Folder { expanded, color } => {
            icons::folder(
                frame,
                (cx - icons::FOLDER_WIDTH * 0.5, (cy - 6.0).round()),
                expanded,
                color,
                clip,
            );
        }
        FileIcon::Glyph(glyph, color) => {
            icons::file(
                frame,
                (cx - icons::FILE_WIDTH * 0.5, cy - 7.5),
                glyph,
                color,
                clip,
            );
        }
    }
}

/// 文件树中的文件与目录共用图标列，折叠箭头的点击区域保持不变。
pub(in crate::view) fn draw_tree_icon(
    frame: &mut Frame<'_>,
    app: &App,
    (x, cy): (f32, f32),
    target: IconTarget<'_>,
    clip: Rect,
) {
    draw_resolved_icon(
        frame,
        (x + icons::FOLDER_WIDTH * 0.5, cy),
        app.file_icons().resolve(target),
        clip,
    );
}

/// 目录列表默认使用收起状态，展开的文件树条目由调用处传入状态。
pub(in crate::view) fn draw_folder_icon(
    frame: &mut Frame<'_>,
    app: &App,
    at: (f32, f32),
    name: &str,
    clip: Rect,
) {
    draw_tree_icon(
        frame,
        app,
        at,
        IconTarget::Folder {
            name,
            expanded: false,
        },
        clip,
    );
}

/// 绘制文件图标，垂直中心在 cy，返回图标右边缘的 x 坐标。
pub(in crate::view) fn draw_file_icon(
    frame: &mut Frame<'_>,
    app: &App,
    (x, cy): (f32, f32),
    file_name: &str,
    clip: Rect,
) -> f32 {
    let icon = app.file_icons().resolve(IconTarget::File(file_name));
    draw_resolved_icon(frame, (x + icons::FILE_WIDTH * 0.5, cy), icon, clip);
    x + icons::FILE_WIDTH
}

pub(in crate::view) fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 按下优先于悬停，与声明式图标按钮使用同一组状态。
pub(in crate::view) fn draw_button(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    clip: Rect,
    state: ButtonState,
) {
    let ButtonState {
        hovered,
        active: on,
    } = state;
    if on || hovered {
        let pair = p.controls().ghost.resolve(true, hovered, on);
        frame.rect_clipped(rect, pair.background, RADIUS_ROW, clip);
    }
}

/// 使用 `plinth-cpui` [`plinth_cpui::widgets::IconButton::close`] 绘制统一关闭按钮（零 `hovered` 参数）。
pub(in crate::view) fn draw_cpui_close_button(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    icon_size: f32,
    clip: Rect,
    input: plinth_cpui::FrameInput<'_, ()>,
) {
    use plinth_cpui::Widget as _;
    use plinth_cpui::widgets::IconButton;

    let clipped = rect.intersect(clip);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return;
    }
    let theme = app.palette.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let node = IconButton::close(())
        .button_size(rect.w.min(rect.h))
        .icon_size(icon_size)
        .build(ctx)
        .w(rect.w)
        .h(rect.h);
    frame.within(clip, |frame| {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "hit testing still handled by caller-recorded rects; pending HitMap migration"
        )]
        let _ = plinth_cpui::render_with_input(frame, ctx.basis, rect, node, input);
    });
}

/// 绘制选项开关（`Aa`、`ab`、`.*`）的底色：打开时用淡强调色，悬停时再叠加一层浅色。
pub(in crate::view) fn draw_toggle(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    clip: Rect,
    state: ButtonState,
) {
    let ButtonState {
        hovered,
        active: on,
    } = state;
    if on {
        frame.rect_clipped(rect, p.selected, RADIUS_ROW, clip);
    }
    draw_button(frame, p, rect, clip, ButtonState::hover(hovered));
}

/// 按统一的 [`ShadowSpec`] 绘制单层阴影。
pub(in crate::view) fn paint_shadow(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: f32,
    spec: ShadowSpec,
    covered: Option<plinth_render::Covered>,
) {
    frame.shadow(rect, radius, spec.blur, spec.offset_y, spec.color, covered);
}

/// 按海拔层级 [`ShadowLevel`] 绘制单层阴影。
pub(in crate::view) fn draw_shadow(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
    level: ShadowLevel,
    covered: Option<plinth_render::Covered>,
) {
    paint_shadow(frame, rect, radius, p.shadow_spec(level), covered);
}

/// 覆在正文上的查找条和选区工具栏只留一层浅阴影，和菜单、弹窗区分。
pub(in crate::view) fn draw_text_toolbar(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
) {
    let covered = frame.covered(rect, radius);
    draw_shadow(frame, p, rect, radius, ShadowLevel::Subtle, Some(covered));
    frame.rounded(rect, p.toolbar_bg(false), radius);
}

/// 悬停只加深底色，已选中时保留强调色。
pub(in crate::view) fn draw_toolbar_button(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    clip: Rect,
    state: ButtonState,
) {
    let ButtonState {
        hovered,
        active: on,
    } = state;
    if on || hovered {
        let mut bg = p.toolbar_bg(hovered);
        if on {
            bg = p.accent.mix(bg, 0.14 * p.accent.a);
        }
        frame.rect_clipped(rect, bg, RADIUS_ROW, clip);
    }
}

/// 绘制浮动卡片：柔和阴影、细边框和圆角底色。
///
/// `background` 必须不透明：卡片覆盖的区域不绘制阴影和边框，二者只显示在卡片外侧。
///
/// # Panics
///
/// 调试构建中 `background` 的不透明度小于 1 时触发断言。
pub(in crate::view) fn draw_card(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
    background: Color,
) {
    debug_assert!(background.a >= 1.0, "卡片的底色要不透明");
    draw_card_frame(frame, p, rect, radius);
    frame.rounded(rect, background, radius);
}

/// 绘制卡片外侧的阴影与细边框（`rect` 内部不绘制）；细边框画在一圈卡片底色上，不透出下方的
/// 内容。
pub(in crate::view) fn draw_card_frame(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
) {
    draw_floating_frame(frame, p, rect, radius, p.shadow_spec(ShadowLevel::Dialog));
}

fn draw_floating_frame(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
    shadow: ShadowSpec,
) {
    let covered = frame.covered(rect, radius);
    paint_shadow(frame, rect, radius, shadow, Some(covered));
    let edge = rect.inset(-1.0, -1.0);
    frame.rect_except(edge, p.popup_bg, radius + 1.0, covered);
    frame.rect_except(edge, p.popup_border, radius + 1.0, covered);
}

pub(in crate::view) fn draw_quick_open_frame(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
) {
    draw_floating_frame(
        frame,
        p,
        rect,
        radius,
        p.shadow_spec(ShadowLevel::QuickOpen),
    );
}

/// 把存下的卡片快照 `shot`（原位于 `rect`）作为一个图层叠加绘制。
///
/// 整张快照按 `fade` 调整不透明度、以中心缩放 `scale`，阴影和细边绘制在缩放后的位置上，与
/// 快照一同淡入淡出。设置浮层、`⌘P` 面板、输入条的出现和消失都用这种方式：逐个图形分别
/// 叠加不透明度时，半透明卡片会透出下层内容和自身边框，边缘模糊。
pub(in crate::view) fn blend_card(
    frame: &mut Frame<'_>,
    p: &Palette,
    (rect, shot): (Rect, &plinth_render::Snapshot),
    card: Card,
    (fade, scale): (f32, f32),
) {
    let radius = card.radius(p);
    let shown = Rect::new(
        rect.x + rect.w * (1.0 - scale) / 2.0,
        rect.y + rect.h * (1.0 - scale) / 2.0,
        rect.w * scale,
        rect.h * scale,
    );
    frame.with_opacity(fade, |frame| {
        if card == Card::QuickOpen {
            draw_quick_open_frame(frame, p, shown, radius * scale);
        } else {
            draw_card_frame(frame, p, shown, radius * scale);
        }
    });
    frame.blend_snapshot(shot, radius, fade, scale);
}

/// 绘制一张带出现、消失动画的浮层卡片（`⌘P` 面板、输入条）。
///
/// `draw` 绘制卡片内容，卡片位于 `rect`。淡入期间先绘制并保存卡片快照，再恢复卡片下方
/// （含阴影范围）的画面，之后整张淡入并放大；其余时间每帧也保存一份快照，关闭后由
/// [`draw_card_ghost`] 用最后一份快照淡出。
pub(in crate::view) fn draw_moving_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Card,
    rect: Rect,
    draw: impl FnOnce(&mut App, &mut Frame<'_>),
) {
    let card = if card == Card::Picker && app.product_search_dialog() {
        Card::QuickOpen
    } else {
        card
    };
    // 两份快照复用上一帧的缓冲区：面板打开期间每帧都要保存快照，若每帧新分配数 MB，
    // macOS 的分配器会保留已释放的大块内存，物理内存占用增加数十 MB。
    let fx = app.card_fx(card);
    let mut shot = crate::app::animation::CardSnapshot {
        rect,
        card,
        pixels: fx.shot.take().map(|last| last.pixels).unwrap_or_default(),
    };
    let opening = match fx.motion {
        Some((true, clock)) => {
            let mut base = fx.base.take().unwrap_or_default();
            frame.snapshot_into(rect.inset(-CARD_SHADOW, -CARD_SHADOW), &mut base);
            Some((clock, base))
        }
        _ => None,
    };
    draw(app, frame);
    frame.snapshot_into(rect, &mut shot.pixels);
    if let Some((clock, base)) = opening {
        frame.restore_tinted(&base, Color::hex(0).alpha(0.0));
        blend_card(
            frame,
            &app.palette,
            (rect, &shot.pixels),
            card,
            dialog_curve(true, clock),
        );
        app.card_fx(card).base = Some(base);
    }
    app.card_fx(card).shot = Some(shot);
}

/// 在关闭后的淡出期间绘制卡片，使用最后一帧保存的快照。
///
/// 窗口尺寸或缩放倍数变化后快照与当前画面不再对应，此时不绘制。
pub(in crate::view) fn draw_card_ghost(app: &App, frame: &mut Frame<'_>, card: Card) {
    let p = &app.palette;
    let scale = frame.scale();
    if let Some((clock, shot)) = app.card_fx_ref(card).closing()
        && shot.pixels.covers(shot.rect, scale)
    {
        let curve = dialog_curve(false, clock);
        blend_card(frame, p, (shot.rect, &shot.pixels), shot.card, curve);
    }
}

fn scroll_veil(frame: &mut Frame<'_>, area: Rect, bg: Color, distance: f32, top: bool) {
    if distance <= 0.0 || area.h < SCROLL_VEIL * 2.0 {
        return;
    }
    let strength = (distance / SCROLL_VEIL).min(1.0);
    for i in 0..SCROLL_VEIL as usize {
        let n = i as f32;
        let y = if top {
            area.y + n
        } else {
            area.bottom() - n - 1.0
        };
        let opacity = 1.0 - (n + 0.5) / SCROLL_VEIL;
        frame.fade_rect_to(
            Rect::new(area.x, y, area.w, 1.0),
            bg,
            strength * opacity * opacity,
        );
    }
}

/// 只淡出滚动内容。固定目录、拖拽浮卡和滚动条在这之后绘制。
pub(in crate::view) fn draw_sidebar_scroll_edges(
    app: &App,
    frame: &mut Frame<'_>,
    view: crate::ui::ScrollViewport,
) {
    let metrics = view.metrics();
    if !app.writing_workspace() || !metrics.can_scroll() {
        return;
    }
    let bg = if sidebar_backdrop_translucent(app) {
        sidebar_vibrancy_tint(app)
    } else if app.sidebar_card().is_some() {
        app.palette.sidebar_bg.alpha(1.0)
    } else if !app.panels.sidebar.peek && app.theme_variant().backdrop.is_some() {
        // 窗口渐变没有统一的底色，保留原有渐变。
        return;
    } else {
        workspace_sidebar_bg(app).alpha(1.0)
    };
    let track = view.clip();
    let remaining = metrics.max_offset() - metrics.offset;
    scroll_veil(frame, track, bg, metrics.offset, true);
    scroll_veil(frame, track, bg, remaining, false);
}

/// 滑块变细时保留靠外的一边，交互仍使用完整的轨道和抓取距离。
fn sidebar_thumb(frame: &mut Frame<'_>, p: &Palette, track: Rect, thumb: Rect, look: ThumbLook) {
    if look.opacity <= 0.0 {
        return;
    }
    let right = thumb.right() - 2.0;
    let base_w = p.scrollbar_width.unwrap_or(thumb.w);
    let width = if p.scrollbar_width.is_some() {
        base_w
    } else {
        3.0 + (thumb.w - 3.0) * look.heat
    };
    let radius = p.scrollbar_radius.unwrap_or(width * 0.5);
    let track_w = base_w + 2.0;
    if look.heat > 0.0 {
        let rail = Rect::new(
            right - track_w + 1.0,
            track.y + SCROLLBAR_END,
            track_w,
            (track.h - 2.0 * SCROLLBAR_END).max(0.0),
        );
        frame.rounded(
            rail,
            p.text.alpha(0.055 * look.opacity * look.heat),
            p.scrollbar_radius.unwrap_or(track_w * 0.5),
        );
    }
    frame.rounded(
        Rect::new(right - width, thumb.y, width, thumb.h),
        look.color(p.scrollbar, p.scrollbar_active),
        radius,
    );
}

/// 只让内容参与越界位移，滑块和上下边缘遮罩始终按合法滚动位置绘制。
pub(in crate::view) fn draw_viewport_scrollbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: ScrollArea,
    owner: u64,
    view: crate::ui::ScrollViewport,
) {
    let metrics = view.metrics();
    draw_scrollbar(
        app,
        frame,
        area,
        owner,
        view.clip(),
        metrics.offset,
        metrics.content,
    );
}

/// 绘制区域 `area` 的竖直滚动条，返回本帧滑块的显示状态。
///
/// 滚动条平时隐藏，按 [`App::scrollbar_look`] 淡入、淡出和变色，`owner` 的含义见该方法。
/// 内容高度不超过 `track` 时没有滑块，不绘制。
pub(in crate::view) fn draw_scrollbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: ScrollArea,
    owner: u64,
    track: Rect,
    scroll: f32,
    content: f32,
) -> ThumbLook {
    let thumb = scrollbar_thumb(track, scroll, content);
    let look = app.scrollbar_look(area, owner, scroll, thumb.map(|_| track));

    if let Some(thumb) = thumb {
        if app.writing_workspace() && matches!(area, ScrollArea::Markdown | ScrollArea::Editor) {
            scroll_veil(frame, track, app.palette.editor_bg.alpha(1.0), scroll, true);
        }
        if matches!(
            area,
            ScrollArea::Tree | ScrollArea::Panel | ScrollArea::Outline
        ) {
            sidebar_thumb(frame, &app.palette, track, thumb, look);
        } else {
            draw_thumb(frame, &app.palette, thumb, look);
        }
    }
    look
}

/// 根据悬停/拖动热度 `heat`（`0.0..=1.0`）计算滑块从外侧固定边缘向内加宽后的矩形。
pub(crate) fn active_thumb_rect(thumb: Rect, heat: f32) -> Rect {
    let grow = (SCROLLBAR_THUMB_ACTIVE - SCROLLBAR_THUMB) * heat.clamp(0.0, 1.0);
    if thumb.w <= thumb.h {
        Rect::new(thumb.x - grow, thumb.y, thumb.w + grow, thumb.h)
    } else {
        Rect::new(thumb.x, thumb.y - grow, thumb.w, thumb.h + grow)
    }
}

/// 绘制滚动条的滑块：平时宽 6 逻辑像素（`SCROLLBAR_THUMB`），悬停或拖动时随 `look.heat`
/// 从外侧固定边缘向内平滑加宽至 `SCROLLBAR_THUMB_ACTIVE`（9 逻辑像素），仍在 `SCROLLBAR_HIT` 热区内。
pub(in crate::view) fn draw_thumb(
    frame: &mut Frame<'_>,
    p: &Palette,
    thumb: Rect,
    look: ThumbLook,
) {
    if look.opacity <= 0.0 {
        return;
    }
    let heat = look.heat.clamp(0.0, 1.0);
    let base = if let Some(w) = p.scrollbar_width {
        if thumb.w <= thumb.h && (w - thumb.w).abs() > 0.05 {
            Rect::new(thumb.right() - w, thumb.y, w, thumb.h)
        } else if thumb.h < thumb.w && (w - thumb.h).abs() > 0.05 {
            Rect::new(thumb.x, thumb.bottom() - w, thumb.w, w)
        } else {
            thumb
        }
    } else {
        thumb
    };
    let thumb = active_thumb_rect(base, heat);
    let radius = p.scrollbar_radius.unwrap_or(thumb.w.min(thumb.h) * 0.5);
    frame.rounded(thumb, look.color(p.scrollbar, p.scrollbar_active), radius);
}

/// 拖拽让位期间占位灰槽的填充色。
pub(in crate::view) fn drag_slot_fill(p: &Palette) -> Color {
    p.text_muted.alpha(if p.dark { 0.13 } else { 0.08 })
}

/// 拖拽浮卡的背景色。
pub(in crate::view) fn drag_card_bg(p: &Palette) -> Color {
    if p.dark { p.popup_bg } else { p.editor_bg }
}

/// 拖拽浮卡的细描边颜色。
pub(in crate::view) fn drag_card_border(p: &Palette) -> Color {
    p.text_muted.alpha(if p.dark { 0.28 } else { 0.16 })
}

/// 拖拽浮卡的柔和投影颜色。
pub(in crate::view) fn drag_card_shadow(p: &Palette) -> Color {
    Color::hex(0x000000).alpha(if p.dark { 0.38 } else { 0.13 })
}

/// 绘制统一风格的抬起浮卡（阴影 + 背景 + 1px 描边）。
pub(in crate::view) fn draw_elevated_drag_card(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    radius: f32,
    blur: f32,
    offset_y: f32,
    clip: Rect,
) {
    let covered = frame.covered(rect, radius);
    frame.shadow(
        rect,
        radius,
        blur,
        offset_y,
        drag_card_shadow(p),
        Some(covered),
    );
    frame.rect_clipped(rect, drag_card_bg(p), radius, clip);
    frame.stroke(
        &icons::rounded_outline(
            rect.x + 0.5,
            rect.y + 0.5,
            (rect.w - 1.0).max(0.0),
            (rect.h - 1.0).max(0.0),
            (radius - 0.5).max(1.0),
        ),
        1.0,
        drag_card_border(p),
        clip,
    );
}

#[cfg(test)]
mod tests {
    use super::wrap_balanced_text;

    fn mono(s: &str) -> f32 {
        s.chars().count() as f32 * 10.0
    }

    #[test]
    fn wrap_balanced_text_handles_non_positive_and_non_finite_room() {
        assert!(wrap_balanced_text("", 100.0, mono).is_empty());
        assert_eq!(wrap_balanced_text("hello", 0.0, mono), vec!["hello"]);
        assert_eq!(wrap_balanced_text("hello", -10.0, mono), vec!["hello"]);
        assert_eq!(wrap_balanced_text("hello", f32::NAN, mono), vec!["hello"]);
        assert_eq!(
            wrap_balanced_text("hello", f32::INFINITY, mono),
            vec!["hello"]
        );
    }

    #[test]
    fn wrap_balanced_text_avoids_single_char_runt_without_leading_spaces() {
        let zh = "打开左侧文件夹开始编写文档吧";
        let zh_lines = wrap_balanced_text(zh, 130.0, mono);
        assert!(zh_lines.len() >= 2);
        assert!(zh_lines.last().unwrap().chars().count() >= 3);
        for line in &zh_lines {
            assert_eq!(*line, line.trim());
            assert!(mono(line) <= 130.0);
        }

        let en = "Open a folder on the left to start editing x";
        let en_lines = wrap_balanced_text(en, 230.0, mono);
        assert!(en_lines.len() >= 2);
        for line in &en_lines {
            assert_eq!(*line, line.trim());
            assert!(mono(line) <= 230.0);
        }
    }
}

#[cfg(test)]
mod scrollbar_thumb_tests {
    use super::*;

    #[test]
    fn active_thumb_rect_widens_inward_with_fixed_outer_edge() {
        let vertical = Rect::new(100.0, 20.0, SCROLLBAR_THUMB, 80.0);
        let v_rest = active_thumb_rect(vertical, 0.0);
        let v_mid = active_thumb_rect(vertical, 0.5);
        let v_full = active_thumb_rect(vertical, 1.0);
        assert!((v_rest.w - 6.0).abs() < 1e-5);
        assert!((v_mid.w - 7.5).abs() < 1e-5);
        assert!((v_full.w - 9.0).abs() < 1e-5);
        assert!((v_rest.right() - vertical.right()).abs() < 1e-5);
        assert!((v_mid.right() - vertical.right()).abs() < 1e-5);
        assert!((v_full.right() - vertical.right()).abs() < 1e-5);
        assert!((v_full.x - 97.0).abs() < 1e-5);

        let horizontal = Rect::new(10.0, 200.0, 90.0, SCROLLBAR_THUMB);
        let h_rest = active_thumb_rect(horizontal, 0.0);
        let h_full = active_thumb_rect(horizontal, 1.0);
        assert!((h_rest.h - 6.0).abs() < 1e-5);
        assert!((h_full.h - 9.0).abs() < 1e-5);
        assert!((h_rest.bottom() - horizontal.bottom()).abs() < 1e-5);
        assert!((h_full.bottom() - horizontal.bottom()).abs() < 1e-5);
        assert!((h_full.y - 197.0).abs() < 1e-5);
    }
}
