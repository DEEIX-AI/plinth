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
pub(crate) const CLI_EXAMPLES_TEXT: &str = "plinth-cli ls\nplinth-cli outline notes/draft.md\nplinth-cli read notes/draft.md --json\nplinth-cli guide";
const CLI_EXAMPLES: [&str; 4] = [
    "plinth-cli ls",
    "plinth-cli outline notes/draft.md",
    "plinth-cli read notes/draft.md --json",
    "plinth-cli guide",
];
pub(crate) const HOOK_COMMAND: &str =
    "plinth-cli attr hook --workspace . --harness claude --event post --json";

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

    // 4. AI 内容归属与 Hooks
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
        snippet,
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
        snippet_lines: &[HOOK_COMMAND],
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
    let group_top = desc_top + desc_h + 12.0;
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
        &[HOOK_COMMAND],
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
