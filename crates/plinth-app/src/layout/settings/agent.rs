//! 设置中的「连接 Agent」页几何计算：卡片布局、换行文本块与可点击区域。

use plinth_i18n::t;
use plinth_render::{FontKind, Rect};

use super::{
    LINK_ICON_W, SETTINGS_BOTTOM, SETTINGS_CONTROL_H, SETTINGS_DESC_LINE, SETTINGS_INSET,
    SETTINGS_PAD, SETTINGS_SWITCH_H, SETTINGS_SWITCH_W, Setting, SettingsPart, wrap_text,
};
use crate::app::App;

pub(crate) const CARD_GAP: f32 = 16.0;
pub(crate) const CARD_PAD_X: f32 = 20.0;
pub(crate) const CARD_PAD_Y: f32 = 16.0;
pub(crate) const SNIPPET_RADIUS: f32 = 8.0;
pub(crate) const SNIPPET_PAD_X: f32 = 14.0;
pub(crate) const SNIPPET_PAD_Y: f32 = 10.0;
pub(crate) const SNIPPET_LINE_H: f32 = 19.0;
pub(crate) const COPY_BTN: f32 = 26.0;
const COPY_SLOT_W: f32 = 34.0;
const PILL_H: f32 = 20.0;
const ACTION_BTN_H: f32 = SETTINGS_CONTROL_H;
pub(crate) const TOGGLE_ROW_H: f32 = 40.0;

pub(crate) const SKILL_COMMAND: &str = "npx skills add DEEIX-AI/plinth";
pub(crate) const AGENT_PROMPT: &str = "Install the Plinth skill and CLI by following https://github.com/DEEIX-AI/plinth/blob/main/docs/AGENT_INSTALL.md";
pub(crate) const CLI_EXAMPLES_TEXT: &str = "plinth-cli open notes/draft.md --heading \"Summary\"\nplinth-cli props notes/draft.md --set status=published\nplinth-cli mv notes/Old.md archive/New.md\nplinth-cli history blame notes/draft.md";
const CLI_EXAMPLES: [&str; 4] = [
    "plinth-cli open notes/draft.md --heading \"Summary\"",
    "plinth-cli props notes/draft.md --set status=published",
    "plinth-cli mv notes/Old.md archive/New.md",
    "plinth-cli history blame notes/draft.md",
];
pub(crate) const CONFIG_EXAMPLES_TEXT: &str = "plinth-cli config schema --query indent\nplinth-cli config set markdown.firstLineIndent 4\nplinth-cli config path";
const CONFIG_EXAMPLES: [&str; 3] = [
    "plinth-cli config schema --query indent",
    "plinth-cli config set markdown.firstLineIndent 4",
    "plinth-cli config path",
];
pub(crate) const HOOK_COMMAND: &str = "plinth-cli attr hook --harness claude --event pre\nplinth-cli attr hook --harness claude --event post";
const HOOK_COMMANDS: [&str; 2] = [
    "plinth-cli attr hook --harness claude --event pre",
    "plinth-cli attr hook --harness claude --event post",
];
const ATTR_PREVIEW_AI_BADGE: &str = "claude-code · claude-sonnet-4-5";
const ATTR_PREVIEW_HEADER_H: f32 = 30.0;
const ATTR_PREVIEW_ROW_PAD_Y: f32 = 8.0;

/// AI 归属卡片顶部的效果实时演示区几何（对比人类/AI 段落渲染与开关状态提示）。
pub(crate) struct AttributionPreviewGeom {
    pub(crate) rect: Rect,
    pub(crate) header_sep_y: f32,
    pub(crate) file_name: &'static str,
    pub(crate) file_rect: Rect,
    pub(crate) status_label: &'static str,
    pub(crate) status_rect: Rect,
    pub(crate) status_tone: ProbeBadgeTone,
    pub(crate) human_lines: Vec<String>,
    pub(crate) human_top: f32,
    pub(crate) human_badge: (&'static str, Rect),
    pub(crate) ai_lines: Vec<String>,
    pub(crate) ai_top: f32,
    pub(crate) ai_badge: (&'static str, Rect),
    pub(crate) dim_ai: bool,
    pub(crate) foot_sep_y: f32,
    pub(crate) foot_lines: Vec<String>,
    pub(crate) foot_top: f32,
}

pub(crate) struct SnippetBox {
    pub(crate) rect: Rect,
    pub(crate) copy_btn: Rect,
    pub(crate) lines: Vec<String>,
    pub(crate) font: FontKind,
    pub(crate) setting: Setting,
}

pub(crate) struct ToggleItem {
    pub(crate) row: Rect,
    pub(crate) track: Rect,
    pub(crate) setting: Setting,
    pub(crate) label: &'static str,
}

pub(crate) struct HeaderAction {
    pub(crate) rect: Rect,
    pub(crate) label: &'static str,
    pub(crate) part: Option<SettingsPart>,
    pub(crate) installed_badge: bool,
    pub(crate) is_link: bool,
}

pub(crate) struct CardGeom {
    pub(crate) rect: Rect,
    pub(crate) title: &'static str,
    pub(crate) badge: Option<(&'static str, Rect)>,
    pub(crate) action: Option<HeaderAction>,
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
    pub(crate) toggles: Vec<ToggleItem>,
    pub(crate) toggle_group: Option<Rect>,
    pub(crate) preview: Option<AttributionPreviewGeom>,
    pub(crate) snippet: SnippetBox,
}

pub(crate) struct BetaBanner {
    pub(crate) rect: Rect,
    pub(crate) title: &'static str,
    pub(crate) badge: (&'static str, Rect),
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProbeBadgeTone {
    Ready,
    Detected,
    NotFound,
}

pub(crate) struct ProbeRow {
    pub(crate) row: Rect,
    pub(crate) name: &'static str,
    pub(crate) badge_label: &'static str,
    pub(crate) badge_rect: Rect,
    pub(crate) tone: ProbeBadgeTone,
}

pub(crate) struct EnvCardGeom {
    pub(crate) rect: Rect,
    pub(crate) title: &'static str,
    pub(crate) action: HeaderAction,
    pub(crate) desc_lines: Vec<String>,
    pub(crate) desc_top: f32,
    pub(crate) list_rect: Rect,
    pub(crate) rows: Vec<ProbeRow>,
}

/// 「连接 Agent」页的完整几何，供绘制、滚动范围与鼠标点击共用。
pub(crate) struct AgentLayout {
    pub(crate) banner: BetaBanner,
    pub(crate) env_card: EnvCardGeom,
    pub(crate) cards: Vec<CardGeom>,
    pub(crate) content_h: f32,
    pub(crate) body: Rect,
    pub(crate) parts: Vec<(Rect, SettingsPart)>,
}

impl AgentLayout {
    /// 返回正文的最大滚动量（逻辑像素）。
    pub(crate) fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.0)
    }

    /// 返回窗口坐标 `(x, y)` 处的可交互部件。
    pub(crate) fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if !self.body.contains(x, y) {
            return None;
        }
        self.parts
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|&(_, part)| part)
    }
}

/// 用给定测量函数计算「连接 Agent」页的几何。
pub(crate) fn compute(
    app: &App,
    body: Rect,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> AgentLayout {
    let x = body.x + SETTINGS_PAD;
    let card_w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
    let inner_w = (card_w - CARD_PAD_X * 2.0).max(0.0);
    let ui_size = app.fonts.ui;
    let small_size = app.fonts.ui_small;

    let scroll = crate::layout::drawn_scroll(app.settings.scroll).max(0.0);
    let start_y = body.y + 4.0 - scroll;

    let cli_installed = crate::shell_command::agent_cli_installed();
    let cli_bundled = crate::shell_command::bundled_agent_cli().is_some();

    let mut y = start_y;
    let mut cards = Vec::with_capacity(4);
    let mut parts = Vec::new();

    // 0. Beta 提示横幅
    let banner_title = t!("settings-page-agent");
    let badge_text = t!("settings-badge-beta");
    let title_w = measure(FontKind::Ui, ui_size, banner_title);
    let badge_w = measure(FontKind::Ui, small_size, badge_text) + 14.0;
    let badge_rect = Rect::new(
        x + CARD_PAD_X + title_w + 8.0,
        y + CARD_PAD_Y + 1.0,
        badge_w,
        18.0,
    );
    let desc_top = y + CARD_PAD_Y + 26.0;
    let desc_lines: Vec<String> = wrap_text(t!("settings-agent-beta-notice"), inner_w, |s| {
        measure(FontKind::Ui, small_size, s)
    })
    .into_iter()
    .map(str::to_owned)
    .collect();
    let desc_h = (desc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
    let banner_h = (desc_top + desc_h - y) + CARD_PAD_Y;
    let banner = BetaBanner {
        rect: Rect::new(x, y, card_w, banner_h),
        title: banner_title,
        badge: (badge_text, badge_rect),
        desc_lines,
        desc_top,
    };
    y = banner.rect.bottom() + CARD_GAP;

    // 1. 本机 CLI Agent 与 Skill 探测状态卡片
    let env_card = build_env_card(app, Rect::new(x, y, card_w, 0.0), measure);
    if let Some(part) = env_card.action.part {
        parts.push((env_card.action.rect, part));
    }
    y = env_card.rect.bottom() + CARD_GAP;

    // 2. 安装 Skill（推荐）
    let skill_card = build_snippet_card(
        CardBuildArgs {
            x,
            y,
            card_w,
            inner_w,
            ui_size,
            small_size,
            title: t!("settings-agent-card-skill-title"),
            badge: Some(t!("settings-agent-card-recommended")),
            header_link: None,
            header_button: None,
            desc: t!("settings-agent-card-skill-desc"),
            snippet_lines: &[SKILL_COMMAND],
            snippet_font: FontKind::Mono,
            setting: Setting::AgentInstallSkill,
        },
        measure,
    );
    collect_card_parts(&skill_card, &mut parts);
    y = skill_card.rect.bottom() + CARD_GAP;
    cards.push(skill_card);

    // 2. 让 Agent 自己配置
    let prompt_card = build_snippet_card(
        CardBuildArgs {
            x,
            y,
            card_w,
            inner_w,
            ui_size,
            small_size,
            title: t!("settings-agent-card-prompt-title"),
            badge: None,
            header_link: Some((
                t!("settings-agent-card-guide-link"),
                Setting::AgentInstallGuide,
            )),
            header_button: None,
            desc: t!("settings-agent-card-prompt-desc"),
            snippet_lines: &[AGENT_PROMPT],
            snippet_font: FontKind::Ui,
            setting: Setting::AgentSetupPrompt,
        },
        measure,
    );
    collect_card_parts(&prompt_card, &mut parts);
    y = prompt_card.rect.bottom() + CARD_GAP;
    cards.push(prompt_card);

    // 3. CLI (`plinth-cli`)
    let cli_action = if cli_installed {
        Some((t!("settings-agent-card-cli-done"), None, true))
    } else if cli_bundled {
        Some((
            t!("settings-agent-card-cli-install"),
            Some(SettingsPart::Action(Setting::AgentInstallCli)),
            false,
        ))
    } else {
        None
    };
    let cli_card = build_snippet_card(
        CardBuildArgs {
            x,
            y,
            card_w,
            inner_w,
            ui_size,
            small_size,
            title: t!("settings-agent-card-cli-title"),
            badge: None,
            header_link: None,
            header_button: cli_action,
            desc: t!("settings-agent-card-cli-desc"),
            snippet_lines: &CLI_EXAMPLES,
            snippet_font: FontKind::Mono,
            setting: Setting::AgentCliExamples,
        },
        measure,
    );
    collect_card_parts(&cli_card, &mut parts);
    y = cli_card.rect.bottom() + CARD_GAP;
    cards.push(cli_card);

    // 4. 让 Agent 查改 Plinth 设置（Schema + 热重载）
    let config_card = build_snippet_card(
        CardBuildArgs {
            x,
            y,
            card_w,
            inner_w,
            ui_size,
            small_size,
            title: t!("settings-agent-card-config-title"),
            badge: None,
            header_link: None,
            header_button: None,
            desc: t!("settings-agent-card-config-desc"),
            snippet_lines: &CONFIG_EXAMPLES,
            snippet_font: FontKind::Mono,
            setting: Setting::AgentConfigPrompt,
        },
        measure,
    );
    collect_card_parts(&config_card, &mut parts);
    y = config_card.rect.bottom() + CARD_GAP;
    cards.push(config_card);

    // 5. AI 内容归属与工作区历史（含效果演示）
    let attr_card = build_attribution_card(app, Rect::new(x, y, card_w, 0.0), measure);
    collect_card_parts(&attr_card, &mut parts);
    y = attr_card.rect.bottom();
    cards.push(attr_card);

    let content_h = (y - start_y) + 4.0 + SETTINGS_BOTTOM;
    AgentLayout {
        banner,
        env_card,
        cards,
        content_h,
        body,
        parts,
    }
}

fn build_env_card(
    app: &App,
    card: Rect,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> EnvCardGeom {
    use crate::app::settings::agent_probe::AgentToolState;

    let (x, y, card_w) = (card.x, card.y, card.w);
    let inner_w = (card_w - CARD_PAD_X * 2.0).max(0.0);
    let small_size = app.fonts.ui_small;
    let title = t!("settings-agent-card-env-title");
    let btn_label = t!("settings-agent-rescan-btn");
    let btn_w = measure(FontKind::Ui, small_size, btn_label) + 20.0;
    let header_y = y + CARD_PAD_Y;
    let header_h = 22.0_f32.max(ACTION_BTN_H);
    let action_rect = Rect::new(
        x + card_w - CARD_PAD_X - btn_w,
        header_y + (header_h - ACTION_BTN_H) / 2.0,
        btn_w,
        ACTION_BTN_H,
    );
    let action = HeaderAction {
        rect: action_rect,
        label: btn_label,
        part: Some(SettingsPart::Action(Setting::AgentRescan)),
        installed_badge: false,
        is_link: false,
    };

    let desc_top = header_y + header_h + 6.0;
    let desc_lines: Vec<String> = wrap_text(t!("settings-agent-card-env-desc"), inner_w, |s| {
        measure(FontKind::Ui, small_size, s)
    })
    .into_iter()
    .map(str::to_owned)
    .collect();
    let desc_h = (desc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
    let list_top = desc_top + desc_h + 12.0;
    let list_x = x + CARD_PAD_X;

    let probe = &app.settings.agent_probe;
    let status_ready = |state: AgentToolState| match state {
        AgentToolState::Ready => (t!("settings-agent-status-ready"), ProbeBadgeTone::Ready),
        AgentToolState::Detected | AgentToolState::NotFound => (
            t!("settings-agent-status-not-found"),
            ProbeBadgeTone::NotFound,
        ),
    };
    let status_agent = |state: AgentToolState| match state {
        AgentToolState::Ready => (t!("settings-agent-status-hooked"), ProbeBadgeTone::Ready),
        AgentToolState::Detected => (
            t!("settings-agent-status-detected"),
            ProbeBadgeTone::Detected,
        ),
        AgentToolState::NotFound => (
            t!("settings-agent-status-not-found"),
            ProbeBadgeTone::NotFound,
        ),
    };

    let items = [
        (
            t!("settings-agent-tool-cli"),
            status_ready(probe.plinth_cli),
        ),
        (
            t!("settings-agent-tool-skill"),
            status_ready(probe.plinth_skill),
        ),
        (
            t!("settings-agent-tool-claude"),
            status_agent(probe.claude_code),
        ),
        (t!("settings-agent-tool-codex"), status_agent(probe.codex)),
        (t!("settings-agent-tool-cursor"), status_agent(probe.cursor)),
    ];

    let mut rows = Vec::with_capacity(items.len());
    for (idx, (name, (badge_label, tone))) in items.into_iter().enumerate() {
        let row_y = list_top + idx as f32 * TOGGLE_ROW_H;
        let row = Rect::new(list_x, row_y, inner_w, TOGGLE_ROW_H);
        let badge_w = measure(FontKind::Ui, small_size, badge_label) + 14.0;
        let badge_rect = Rect::new(
            row.right() - SETTINGS_INSET - badge_w,
            row.y + (TOGGLE_ROW_H - PILL_H) / 2.0,
            badge_w,
            PILL_H,
        );
        rows.push(ProbeRow {
            row,
            name,
            badge_label,
            badge_rect,
            tone,
        });
    }

    let list_rect = Rect::new(list_x, list_top, inner_w, TOGGLE_ROW_H * rows.len() as f32);
    let card_h = (list_rect.bottom() - y) + CARD_PAD_Y;

    EnvCardGeom {
        rect: Rect::new(x, y, card_w, card_h),
        title,
        action,
        desc_lines,
        desc_top,
        list_rect,
        rows,
    }
}

struct CardBuildArgs<'a> {
    x: f32,
    y: f32,
    card_w: f32,
    inner_w: f32,
    ui_size: f32,
    small_size: f32,
    title: &'static str,
    badge: Option<&'static str>,
    header_link: Option<(&'static str, Setting)>,
    header_button: Option<(&'static str, Option<SettingsPart>, bool)>,
    desc: &'static str,
    snippet_lines: &'a [&'static str],
    snippet_font: FontKind,
    setting: Setting,
}

fn build_header(
    args: &CardBuildArgs<'_>,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> (Option<(&'static str, Rect)>, Option<HeaderAction>, f32) {
    let header_y = args.y + CARD_PAD_Y;
    let title_w = measure(FontKind::Ui, args.ui_size, args.title);
    let mut header_h: f32 = 22.0;

    let badge = args.badge.map(|label| {
        let pill_w = measure(FontKind::Ui, args.small_size, label) + 16.0;
        let rect = Rect::new(
            args.x + CARD_PAD_X + title_w + 10.0,
            header_y + (header_h - PILL_H) / 2.0,
            pill_w,
            PILL_H,
        );
        (label, rect)
    });

    let action = if let Some((label, link_setting)) = args.header_link {
        let w = measure(FontKind::Ui, args.small_size, label) + LINK_ICON_W + 12.0;
        header_h = header_h.max(ACTION_BTN_H);
        let rect = Rect::new(
            args.x + args.card_w - CARD_PAD_X - w,
            header_y + (header_h - ACTION_BTN_H) / 2.0,
            w,
            ACTION_BTN_H,
        );
        Some(HeaderAction {
            rect,
            label,
            part: Some(SettingsPart::Link(link_setting)),
            installed_badge: false,
            is_link: true,
        })
    } else if let Some((label, part, installed)) = args.header_button {
        let w = measure(FontKind::Ui, args.small_size, label) + 20.0;
        header_h = header_h.max(ACTION_BTN_H);
        let rect = Rect::new(
            args.x + args.card_w - CARD_PAD_X - w,
            header_y + (header_h - ACTION_BTN_H) / 2.0,
            w,
            ACTION_BTN_H,
        );
        Some(HeaderAction {
            rect,
            label,
            part,
            installed_badge: installed,
            is_link: false,
        })
    } else {
        None
    };

    (badge, action, header_y + header_h)
}

fn build_snippet_box(
    (x, top, inner_w): (f32, f32, f32),
    small_size: f32,
    raw_lines: &[&str],
    font: FontKind,
    setting: Setting,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> SnippetBox {
    let text_room = (inner_w - SNIPPET_PAD_X - 8.0 - COPY_SLOT_W).max(40.0);
    let mut wrapped = Vec::new();
    for &raw in raw_lines {
        let lines = wrap_text(raw, text_room, |s| measure(font, small_size, s));
        if lines.is_empty() {
            wrapped.push(String::new());
        } else {
            for line in lines {
                wrapped.push(line.to_owned());
            }
        }
    }
    let text_h = (wrapped.len().max(1) as f32) * SNIPPET_LINE_H;
    let box_h = (text_h + SNIPPET_PAD_Y * 2.0).max(COPY_BTN + 12.0);
    let rect = Rect::new(x + CARD_PAD_X, top, inner_w, box_h);
    let copy_btn = Rect::new(
        rect.right() - 8.0 - COPY_BTN,
        rect.y + ((SNIPPET_LINE_H + SNIPPET_PAD_Y * 2.0 - COPY_BTN) / 2.0).max(6.0),
        COPY_BTN,
        COPY_BTN,
    );
    SnippetBox {
        rect,
        copy_btn,
        lines: wrapped,
        font,
        setting,
    }
}

fn build_snippet_card(
    args: CardBuildArgs<'_>,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> CardGeom {
    let (badge, action, header_bottom) = build_header(&args, measure);
    let desc_top = header_bottom + 6.0;
    let desc_lines: Vec<String> = wrap_text(args.desc, args.inner_w, |s| {
        measure(FontKind::Ui, args.small_size, s)
    })
    .into_iter()
    .map(str::to_owned)
    .collect();
    let desc_h = (desc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
    let snippet_top = desc_top + desc_h + 12.0;
    let snippet = build_snippet_box(
        (args.x, snippet_top, args.inner_w),
        args.small_size,
        args.snippet_lines,
        args.snippet_font,
        args.setting,
        measure,
    );
    let card_h = (snippet.rect.bottom() - args.y) + CARD_PAD_Y;

    CardGeom {
        rect: Rect::new(args.x, args.y, args.card_w, card_h),
        title: args.title,
        badge,
        action,
        desc_lines,
        desc_top,
        toggles: Vec::new(),
        toggle_group: None,
        preview: None,
        snippet,
    }
}

fn build_attribution_preview(
    app: &App,
    (x, top, w): (f32, f32, f32),
    small_size: f32,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> AttributionPreviewGeom {
    let enabled = app.switch_on(Setting::AttributionEnabled);
    let show_highlights = app.switch_on(Setting::AttributionShowHighlights);
    // 默认关闭状态下预览直接展示开启淡化后的视觉效果，方便用户决定是否手动开启。
    let dim_ai = !enabled || show_highlights;
    let (status_label, status_tone, foot_key) = if !enabled {
        (
            t!("settings-agent-attr-preview-status-off"),
            ProbeBadgeTone::NotFound,
            t!("settings-agent-attr-preview-foot-off"),
        )
    } else if show_highlights {
        (
            t!("settings-agent-attr-preview-status-dim"),
            ProbeBadgeTone::Ready,
            t!("settings-agent-attr-preview-foot-dim"),
        )
    } else {
        (
            t!("settings-agent-attr-preview-status-track"),
            ProbeBadgeTone::Detected,
            t!("settings-agent-attr-preview-foot-track"),
        )
    };

    let pad_x = SNIPPET_PAD_X;
    let file_name = t!("settings-agent-attr-preview-file");
    let file_w = measure(FontKind::Mono, small_size, file_name);
    let file_rect = Rect::new(x + pad_x, top, file_w, ATTR_PREVIEW_HEADER_H);
    let status_w = measure(FontKind::Ui, small_size, status_label) + 14.0;
    let status_rect = Rect::new(
        x + w - pad_x - status_w,
        top + (ATTR_PREVIEW_HEADER_H - PILL_H) / 2.0,
        status_w,
        PILL_H,
    );
    let header_sep_y = top + ATTR_PREVIEW_HEADER_H;

    let human_label = t!("settings-agent-attr-preview-human-label");
    let human_badge_w = measure(FontKind::Ui, small_size, human_label) + 14.0;
    let ai_badge_w = measure(FontKind::Mono, small_size, ATTR_PREVIEW_AI_BADGE) + 14.0;
    let badge_col_w = human_badge_w.max(ai_badge_w);
    let text_room = (w - pad_x * 2.0 - badge_col_w - 10.0).max(80.0);

    let human_lines: Vec<String> = wrap_text(
        t!("settings-agent-attr-preview-human-sample"),
        text_room,
        |s| measure(FontKind::Ui, small_size, s),
    )
    .into_iter()
    .map(str::to_owned)
    .collect();
    let human_top = header_sep_y + ATTR_PREVIEW_ROW_PAD_Y;
    let human_h = ((human_lines.len().max(1) as f32) * SNIPPET_LINE_H).max(PILL_H);
    let human_badge = (
        human_label,
        Rect::new(
            x + w - pad_x - human_badge_w,
            human_top + (SNIPPET_LINE_H - PILL_H) / 2.0,
            human_badge_w,
            PILL_H,
        ),
    );

    let ai_lines: Vec<String> = wrap_text(
        t!("settings-agent-attr-preview-ai-sample"),
        text_room,
        |s| measure(FontKind::Ui, small_size, s),
    )
    .into_iter()
    .map(str::to_owned)
    .collect();
    let ai_top = human_top + human_h + 6.0;
    let ai_h = ((ai_lines.len().max(1) as f32) * SNIPPET_LINE_H).max(PILL_H);
    let ai_badge = (
        ATTR_PREVIEW_AI_BADGE,
        Rect::new(
            x + w - pad_x - ai_badge_w,
            ai_top + (SNIPPET_LINE_H - PILL_H) / 2.0,
            ai_badge_w,
            PILL_H,
        ),
    );

    let foot_sep_y = ai_top + ai_h + ATTR_PREVIEW_ROW_PAD_Y;
    let foot_lines: Vec<String> = wrap_text(foot_key, (w - pad_x * 2.0).max(80.0), |s| {
        measure(FontKind::Ui, small_size, s)
    })
    .into_iter()
    .map(str::to_owned)
    .collect();
    let foot_top = foot_sep_y + 7.0;
    let foot_h = (foot_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;
    let rect = Rect::new(x, top, w, (foot_top + foot_h + 8.0) - top);

    AttributionPreviewGeom {
        rect,
        header_sep_y,
        file_name,
        file_rect,
        status_label,
        status_rect,
        status_tone,
        human_lines,
        human_top,
        human_badge,
        ai_lines,
        ai_top,
        ai_badge,
        dim_ai,
        foot_sep_y,
        foot_lines,
        foot_top,
    }
}

fn build_attribution_card(
    app: &App,
    card: Rect,
    measure: &mut dyn FnMut(FontKind, f32, &str) -> f32,
) -> CardGeom {
    let (x, y, card_w) = (card.x, card.y, card.w);
    let inner_w = (card_w - CARD_PAD_X * 2.0).max(0.0);
    let (ui_size, small_size) = (app.fonts.ui, app.fonts.ui_small);
    let header_args = CardBuildArgs {
        x,
        y,
        card_w,
        inner_w,
        ui_size,
        small_size,
        title: t!("settings-agent-card-attr-title"),
        badge: None,
        header_link: None,
        header_button: None,
        desc: t!("settings-agent-card-attr-desc"),
        snippet_lines: &HOOK_COMMANDS,
        snippet_font: FontKind::Mono,
        setting: Setting::AgentHookCommand,
    };
    let (badge, action, header_bottom) = build_header(&header_args, measure);
    let desc_top = header_bottom + 6.0;
    let mut desc_lines: Vec<String> = wrap_text(header_args.desc, inner_w, |s| {
        measure(FontKind::Ui, small_size, s)
    })
    .into_iter()
    .map(str::to_owned)
    .collect();
    for (setting, value) in [
        (Setting::AttributionEnabled, app.attribution.project_enabled),
        (
            Setting::AttributionShowHighlights,
            app.attribution.project_show_highlights,
        ),
    ] {
        if let Some(value) = value {
            let state = if value {
                t!("settings-agent-override-on")
            } else {
                t!("settings-agent-override-off")
            };
            let text = t!(
                "settings-agent-workspace-override",
                setting = setting.label(),
                state = state
            );
            let lines = wrap_text(&text, inner_w, |s| measure(FontKind::Ui, small_size, s));
            desc_lines.extend(lines.into_iter().map(str::to_owned));
        }
    }
    let desc_h = (desc_lines.len().max(1) as f32) * SETTINGS_DESC_LINE;

    let group_x = x + CARD_PAD_X;
    let preview_top = desc_top + desc_h + 12.0;
    let preview =
        build_attribution_preview(app, (group_x, preview_top, inner_w), small_size, measure);
    let group_top = preview.rect.bottom() + 12.0;
    let mut toggles = Vec::with_capacity(2);
    for (idx, (setting, label)) in [
        (
            Setting::AttributionEnabled,
            t!("settings-attribution-enabled"),
        ),
        (
            Setting::AttributionShowHighlights,
            t!("settings-attribution-highlights"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let row_y = group_top + idx as f32 * TOGGLE_ROW_H;
        let row = Rect::new(group_x, row_y, inner_w, TOGGLE_ROW_H);
        let track = Rect::new(
            row.right() - SETTINGS_INSET - SETTINGS_SWITCH_W,
            row.y + (TOGGLE_ROW_H - SETTINGS_SWITCH_H) / 2.0,
            SETTINGS_SWITCH_W,
            SETTINGS_SWITCH_H,
        );
        toggles.push(ToggleItem {
            row,
            track,
            setting,
            label,
        });
    }
    let toggle_group = Rect::new(group_x, group_top, inner_w, TOGGLE_ROW_H * 2.0);
    let snippet_top = toggle_group.bottom() + 12.0;
    let snippet = build_snippet_box(
        (x, snippet_top, inner_w),
        small_size,
        &HOOK_COMMANDS,
        FontKind::Mono,
        Setting::AgentHookCommand,
        measure,
    );
    let card_h = (snippet.rect.bottom() - y) + CARD_PAD_Y;

    CardGeom {
        rect: Rect::new(x, y, card_w, card_h),
        title: header_args.title,
        badge,
        action,
        desc_lines,
        desc_top,
        toggles,
        toggle_group: Some(toggle_group),
        preview: Some(preview),
        snippet,
    }
}

fn collect_card_parts(card: &CardGeom, parts: &mut Vec<(Rect, SettingsPart)>) {
    if let Some(action) = &card.action
        && let Some(part) = action.part
    {
        parts.push((action.rect, part));
    }
    for toggle in &card.toggles {
        parts.push((toggle.track, SettingsPart::Switch(toggle.setting)));
    }
    // 复制图标按钮和整个代码框均可点击复制，命中顺序优先匹配更具体的按钮。
    let part = SettingsPart::Action(card.snippet.setting);
    parts.push((card.snippet.copy_btn, part));
    parts.push((card.snippet.rect, part));
}

#[cfg(test)]
mod tests {
    use plinth_config::Config;
    use plinth_editor::Editor;

    use super::*;
    use crate::bench::Bench;

    #[test]
    fn agent_layout_includes_config_card_and_attribution_preview_states() {
        let body = Rect::new(0.0, 0.0, 680.0, 900.0);
        let mut measure = |_: FontKind, size: f32, s: &str| s.chars().count() as f32 * size * 0.55;

        // 1. Default OFF: preview shows dimmed demo sample with neutral Off status.
        let app_off = App::new(
            Editor::default(),
            None,
            Bench::from_env(),
            Config::default(),
        );
        let layout_off = compute(&app_off, body, &mut measure);
        assert_eq!(layout_off.cards.len(), 5);
        assert_eq!(
            layout_off.cards[3].snippet.setting,
            Setting::AgentConfigPrompt
        );
        let prev_off = layout_off.cards[4].preview.as_ref().unwrap();
        assert!(prev_off.dim_ai);
        assert_eq!(prev_off.status_tone, ProbeBadgeTone::NotFound);

        // 2. Enabled + highlights OFF: preview shows full-contrast AI text.
        let cfg_track = Config {
            attribution_enabled: Some(true),
            attribution_show_highlights: Some(false),
            ..Config::default()
        };
        let app_track = App::new(Editor::default(), None, Bench::from_env(), cfg_track);
        let layout_track = compute(&app_track, body, &mut measure);
        let prev_track = layout_track.cards[4].preview.as_ref().unwrap();
        assert!(!prev_track.dim_ai);
        assert_eq!(prev_track.status_tone, ProbeBadgeTone::Detected);

        // 3. Enabled + highlights ON: preview shows dimmed AI text with Ready pill.
        let cfg_dim = Config {
            attribution_enabled: Some(true),
            attribution_show_highlights: Some(true),
            ..Config::default()
        };
        let app_dim = App::new(Editor::default(), None, Bench::from_env(), cfg_dim);
        let layout_dim = compute(&app_dim, body, &mut measure);
        let prev_dim = layout_dim.cards[4].preview.as_ref().unwrap();
        assert!(prev_dim.dim_ai);
        assert_eq!(prev_dim.status_tone, ProbeBadgeTone::Ready);
    }
}
