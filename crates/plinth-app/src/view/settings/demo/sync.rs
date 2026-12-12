//! 「同步」设置页的脚本化交互演示微组件：当前工作区托管状态 + 双端冲突解决演示。

use plinth_config::SyncConflictPolicy;
use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use super::cycle_opacity;
use crate::layout::DEMO_CYCLE_MS;

/// 「冲突处理与工作区状态」演示横幅的纯采样状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SyncDemoState {
    pub policy: SyncConflictPolicy,
    pub system_managed: bool,
    pub progress: f32,
    pub opacity: f32,
}

/// 按时间 `t_ms`、冲突策略与云盘托管状态采样一帧演示状态。
pub(crate) fn sample_sync_demo(
    t_ms: u64,
    policy: SyncConflictPolicy,
    system_managed: bool,
) -> SyncDemoState {
    let t = t_ms % DEMO_CYCLE_MS;
    let opacity = cycle_opacity(t);
    let progress = if t < 550 {
        0.0
    } else if t < 1750 {
        ((t - 550) as f32 / 1200.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    SyncDemoState {
        policy,
        system_managed,
        progress,
        opacity,
    }
}

/// 绘制「冲突处理与工作区状态」双半卡实时演示微组件。
pub(super) fn draw_sync_conflict(
    app: &App,
    frame: &mut Frame<'_>,
    t_ms: u64,
    rect: Rect,
    clip: Rect,
) {
    let p = &app.palette;
    let active_provider = app.editor.root().map(crate::system::detect_sync_provider);
    let system_managed = active_provider.is_some_and(|prov| prov.is_system_managed());
    let state = sample_sync_demo(t_ms, app.sync_conflict_policy(), system_managed);

    let total_w = 324.0_f32.min((rect.w - 32.0).max(200.0));
    let gap = 10.0;
    let half_w = ((total_w - gap) / 2.0).floor();
    let card_h = 84.0;
    let start_x = (rect.x + (rect.w - (half_w * 2.0 + gap)) / 2.0).round();
    let top_y = (rect.y + (rect.h - card_h) / 2.0).round();
    let left_card = Rect::new(start_x, top_y, half_w, card_h);
    let right_card = Rect::new(start_x + half_w + gap, top_y, half_w, card_h);

    for card in [left_card, right_card] {
        frame.rect_clipped(card, super::super::widgets::canvas_bg(p), 8.0, clip);
        let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, 8.0);
        frame.stroke(&outline, 1.0, super::super::widgets::card_border(p), clip);
    }

    let small = (app.fonts.ui_small - 0.5).max(9.5);
    let left_clip = left_card.inset(2.0, 2.0).intersect(clip);
    let right_clip = right_card.inset(2.0, 2.0).intersect(clip);

    frame.with_opacity(state.opacity, |frame| {
        // 左半卡：当前工作区真实云盘托管状态 + 常用目录数
        let ws_name = app
            .editor
            .root()
            .map(plinth_editor::display_name)
            .unwrap_or_else(|| t!("settings-sync-demo-no-workspace").into());
        frame.text(
            FontKind::Ui,
            small,
            left_card.x + 10.0,
            left_card.y + 22.0,
            &ws_name,
            p.text,
            left_clip,
        );

        let provider_label =
            active_provider.map_or_else(|| t!("settings-sync-provider-local"), |prov| prov.label());
        let pill_w =
            (frame.measure(FontKind::Ui, small, provider_label) + 14.0).min(left_card.w - 20.0);
        let provider_pill = Rect::new(left_card.x + 10.0, left_card.y + 32.0, pill_w, 20.0);
        let (pill_bg, pill_fg) = if state.system_managed {
            (p.accent.alpha(0.14), p.accent)
        } else {
            (p.editor_bg, p.text_muted)
        };
        frame.rect_clipped(provider_pill, pill_bg, 5.0, left_clip);
        frame.text(
            FontKind::Ui,
            small,
            provider_pill.x + 7.0,
            provider_pill.y + 13.5,
            provider_label,
            pill_fg,
            left_clip,
        );

        #[cfg(not(target_arch = "wasm32"))]
        let folder_count = app.sync_folder_items().len();
        #[cfg(target_arch = "wasm32")]
        let folder_count = 0usize;
        let folders_line = t!("settings-sync-demo-folders", count = folder_count);
        frame.text(
            FontKind::Ui,
            small,
            left_card.x + 10.0,
            left_card.bottom() - 10.0,
            &folders_line,
            p.text_muted,
            left_clip,
        );

        // 右半卡：双端冲突策略动画（自动三方合并 vs 每次询问）
        frame.text(
            FontKind::Mono,
            small,
            right_card.x + 10.0,
            right_card.y + 22.0,
            "Mac ↔ Cloud",
            p.text_muted,
            right_clip,
        );

        let result_box = Rect::new(
            right_card.x + 10.0,
            right_card.y + 32.0,
            right_card.w - 20.0,
            22.0,
        );
        let merged_ready = state.progress >= 0.45;
        let (badge_text, badge_bg, badge_fg) = match state.policy {
            SyncConflictPolicy::AutoMerge => {
                if merged_ready {
                    (
                        t!("settings-sync-demo-merged"),
                        p.accent.alpha(0.14 + 0.06 * state.progress),
                        p.accent,
                    )
                } else {
                    (t!("settings-sync-conflict-auto-short"), p.editor_bg, p.text)
                }
            }
            SyncConflictPolicy::AlwaysAsk => {
                if merged_ready {
                    (
                        t!("settings-sync-demo-choose"),
                        p.accent.alpha(0.12),
                        p.accent,
                    )
                } else {
                    (t!("settings-sync-conflict-ask-short"), p.editor_bg, p.text)
                }
            }
        };
        frame.rect_clipped(result_box, badge_bg, 5.0, right_clip);
        frame.text(
            FontKind::Ui,
            small,
            result_box.x + 7.0,
            result_box.y + 14.5,
            badge_text,
            badge_fg,
            right_clip,
        );

        let policy_short = match state.policy {
            SyncConflictPolicy::AutoMerge => t!("settings-sync-conflict-auto-short"),
            SyncConflictPolicy::AlwaysAsk => t!("settings-sync-conflict-ask-short"),
        };
        frame.text(
            FontKind::Ui,
            small,
            right_card.x + 10.0,
            right_card.bottom() - 10.0,
            policy_short,
            p.accent,
            right_clip,
        );
    });
}
