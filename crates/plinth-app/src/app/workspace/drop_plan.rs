//! 纯函数拖放落点解析器：将几何命中、策略决策与视觉反馈解耦。
//!
//! 外部拖入与侧栏内部拖入共用同一套 [`resolve_drop`] 规则，确保悬停提示与松手执行完全一致。

use std::path::PathBuf;

use plinth_editor::panes::{Axis, PaneId};
use plinth_render::Rect;

use super::drag_bridge::DragEffect;

/// 拖放松手时执行的语义动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropAction {
    /// 在新标签页打开（不替换当前活动标签）。
    OpenNewTab,
    /// 定位/打开（工作区内已有或替换可替换标签）。
    Open,
    /// 作为相对路径链接插入当前编辑中的 Markdown 笔记。
    InsertLink,
    /// 作为图片嵌入当前编辑中的 Markdown 笔记。
    EmbedImage,
    /// 在目标窗格指定边缘拆分出新窗格打开。
    Split {
        pane: PaneId,
        axis: Axis,
        before: bool,
    },
    /// 复制进文件树目录。
    CopyToDir,
    /// 移动进文件树目录（工作区内拖移）。
    MoveToDir,
    /// 在终端输入转义后的路径。
    TerminalPath,
    /// 将拖入的纯文本片段插入目标编辑器。
    InsertText,
    /// 按目录拖入规则处理（添加为附加目录、打开或复制）。
    HandleFolder,
    /// 禁止放置（如模态浮层遮挡或回拉到无效的侧栏源目录），松手不执行任何操作。
    Forbidden,
}

impl DropAction {
    /// 映射到系统拖放光标反馈。
    pub(crate) fn os_effect(self) -> DragEffect {
        match self {
            Self::CopyToDir | Self::TerminalPath | Self::InsertText => DragEffect::Copy,
            Self::MoveToDir => DragEffect::Move,
            Self::InsertLink | Self::EmbedImage => DragEffect::Link,
            Self::OpenNewTab | Self::Open | Self::Split { .. } | Self::HandleFolder => {
                DragEffect::Generic
            }
            Self::Forbidden => DragEffect::None,
        }
    }
}

/// 拖放载荷来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropOrigin {
    /// 系统文件管理器或另一应用/窗口的外部拖入。
    External,
    /// 当前窗口侧栏文件树或平铺列表拖入。
    InternalTree,
}

/// 拖放覆盖层写入 `Hits` 的命中目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropOverlayHit {
    /// 悬浮选项条整体底卡（防止滑过胶囊间隙时跌落到底层边缘分屏热区）。
    Dock,
    /// 单个落点动作胶囊。
    Option(DropAction),
}

/// 纯几何命中区域（不包含动作策略）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DropRegion {
    /// 悬停在主区域浮动的落点选项胶囊上。
    OptionPill(DropAction),
    /// 落在终端面板上。
    Terminal,
    /// 落在侧栏文件树的某个目录上。
    SidebarTree(PathBuf),
    /// 落在窗格顶栏/标签栏上。
    PaneHeader {
        pane: PaneId,
        tab_slot: Option<(usize, Rect)>,
    },
    /// 落在窗格四条窄边缘上。
    PaneEdge {
        pane: PaneId,
        axis: Axis,
        before: bool,
    },
    /// 落在窗格正文区域上。
    PaneBody { pane: PaneId },
    /// 未命中任何特定交互区域。
    Outside,
    /// 被模态浮层遮挡或属于无效放置目标。
    Forbidden,
}

/// 载荷大类：用于决定拖放时是走文件工作流还是富内容插入。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum PayloadKind {
    #[default]
    Files,
    ImageBytes,
    Url,
    Text,
}

/// 参与决策的只读上下文快照。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct DropContext {
    /// 载荷类型（文件 / 图片字节 / URL / 纯文本）。
    pub payload_kind: PayloadKind,
    /// 目标窗格当前是否可编辑 Markdown 正文。
    pub can_insert_markdown: bool,
    /// 目标窗格当前是否可编辑任意文本文档（含纯文本与 Markdown）。
    pub can_insert_text: bool,
    /// 载荷是否全为可嵌入图片文件。
    pub all_images: bool,
    /// 载荷是否包含目录。
    pub has_dir: bool,
    /// 载荷是否全部位于当前打开的工作区内。
    pub all_in_workspace: bool,
    /// 载荷是否为单文件且正是目标窗格当前打开的文档。
    pub same_as_active_doc: bool,
    /// 当前是否存在可供拆分的标签。
    pub has_splittable_tab: bool,
    /// 用户是否在配置中显式偏好拖入正文时直接打开（未按插入链接修饰键）。
    pub prefer_open_on_body: bool,
    /// 是否按住了复制修饰键（`⌥`）。
    pub copy_modifier: bool,
}

/// 纯函数解析出的完整拖放计划，同时驱动系统光标、覆盖层绘制与松手执行。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DropPlan {
    /// 命中的几何区域。
    pub region: DropRegion,
    /// 此刻松手立即执行的主动作。
    pub primary: DropAction,
    /// 主区域浮动选择器展示的候选动作列表（空时不显示选项条）。
    pub choices: Vec<DropAction>,
    /// 浮动选择器中当前高亮的选项。
    pub active_choice: Option<DropAction>,
    /// 回传给系统的拖放光标反馈。
    pub os_effect: DragEffect,
    /// 跟随鼠标的轻量文案提示动作。
    pub hint: Option<DropAction>,
    /// 标签栏插入竖线几何。
    pub header_line: Option<Rect>,
    /// 窄边缘分屏时绘制的半屏预览矩形（正文区与标签栏恒为 `None`，不再铺满整卡）。
    pub split_preview: Option<Rect>,
    /// 文件树高亮的目标目录。
    pub tree_dir: Option<PathBuf>,
    /// 目标窗格编号。
    pub pane: Option<PaneId>,
}

/// 计算窗格正文区的候选动作列表与默认动作。
fn body_choices(ctx: DropContext) -> (Vec<DropAction>, DropAction) {
    if ctx.has_dir {
        return (Vec::new(), DropAction::HandleFolder);
    }
    if ctx.can_insert_markdown {
        let insert = if ctx.all_images {
            DropAction::EmbedImage
        } else {
            DropAction::InsertLink
        };
        let mut choices = vec![insert, DropAction::OpenNewTab];
        if ctx.all_in_workspace && !ctx.same_as_active_doc {
            choices.push(DropAction::Open);
        }
        let default = if ctx.all_images || !ctx.prefer_open_on_body {
            insert
        } else if ctx.all_in_workspace && !ctx.same_as_active_doc {
            DropAction::Open
        } else {
            DropAction::OpenNewTab
        };
        return (choices, default);
    }
    let mut choices = vec![DropAction::OpenNewTab];
    if ctx.all_in_workspace && !ctx.same_as_active_doc {
        choices.push(DropAction::Open);
    }
    (choices, DropAction::OpenNewTab)
}

/// 纯函数：根据拖放来源、命中区域与上下文生成 [`DropPlan`]。
pub(crate) fn resolve_drop(
    origin: DropOrigin,
    region: DropRegion,
    ctx: DropContext,
    split_preview: Option<Rect>,
    option_pane: Option<PaneId>,
) -> DropPlan {
    if ctx.payload_kind != PayloadKind::Files {
        return resolve_rich_payload(region, ctx, option_pane);
    }
    match region.clone() {
        DropRegion::Terminal => DropPlan {
            region,
            primary: DropAction::TerminalPath,
            choices: Vec::new(),
            active_choice: None,
            os_effect: DragEffect::Copy,
            hint: Some(DropAction::TerminalPath),
            header_line: None,
            split_preview: None,
            tree_dir: None,
            pane: None,
        },
        DropRegion::SidebarTree(dir) => {
            let primary = if ctx.has_dir && origin == DropOrigin::External {
                DropAction::HandleFolder
            } else if origin == DropOrigin::External || ctx.copy_modifier {
                DropAction::CopyToDir
            } else {
                DropAction::MoveToDir
            };
            DropPlan {
                region,
                primary,
                choices: Vec::new(),
                active_choice: None,
                os_effect: primary.os_effect(),
                hint: None,
                header_line: None,
                split_preview: None,
                tree_dir: Some(dir),
                pane: None,
            }
        }
        DropRegion::OptionPill(action) => {
            let (choices, _) = body_choices(ctx);
            DropPlan {
                region,
                primary: action,
                choices,
                active_choice: Some(action),
                os_effect: action.os_effect(),
                hint: Some(action),
                header_line: None,
                split_preview: None,
                tree_dir: None,
                pane: option_pane,
            }
        }
        DropRegion::PaneHeader { pane, tab_slot } => {
            let primary = if ctx.has_dir {
                DropAction::HandleFolder
            } else {
                DropAction::OpenNewTab
            };
            DropPlan {
                region,
                primary,
                choices: Vec::new(),
                active_choice: None,
                os_effect: primary.os_effect(),
                hint: Some(primary),
                header_line: (!ctx.has_dir)
                    .then(|| tab_slot.map(|(_, rect)| rect))
                    .flatten(),
                split_preview: None,
                tree_dir: None,
                pane: Some(pane),
            }
        }
        DropRegion::PaneEdge { pane, axis, before } => {
            if !ctx.has_dir && ctx.has_splittable_tab {
                let primary = DropAction::Split { pane, axis, before };
                DropPlan {
                    region,
                    primary,
                    choices: Vec::new(),
                    active_choice: None,
                    os_effect: primary.os_effect(),
                    hint: Some(primary),
                    header_line: None,
                    split_preview,
                    tree_dir: None,
                    pane: Some(pane),
                }
            } else {
                let (choices, primary) = body_choices(ctx);
                DropPlan {
                    region: DropRegion::PaneBody { pane },
                    primary,
                    choices,
                    active_choice: (!ctx.has_dir).then_some(primary),
                    os_effect: primary.os_effect(),
                    hint: Some(primary),
                    header_line: None,
                    split_preview: None,
                    tree_dir: None,
                    pane: Some(pane),
                }
            }
        }
        DropRegion::PaneBody { pane } => {
            let (choices, primary) = body_choices(ctx);
            DropPlan {
                region,
                primary,
                choices,
                active_choice: (!ctx.has_dir).then_some(primary),
                os_effect: primary.os_effect(),
                hint: Some(primary),
                header_line: None,
                split_preview: None,
                tree_dir: None,
                pane: Some(pane),
            }
        }
        DropRegion::Outside => {
            let primary = if ctx.has_dir {
                DropAction::HandleFolder
            } else {
                DropAction::OpenNewTab
            };
            DropPlan {
                region,
                primary,
                choices: Vec::new(),
                active_choice: None,
                os_effect: primary.os_effect(),
                hint: None,
                header_line: None,
                split_preview: None,
                tree_dir: None,
                pane: None,
            }
        }
        DropRegion::Forbidden => DropPlan {
            region,
            primary: DropAction::Forbidden,
            choices: Vec::new(),
            active_choice: None,
            os_effect: DragEffect::None,
            hint: None,
            header_line: None,
            split_preview: None,
            tree_dir: None,
            pane: None,
        },
    }
}

fn resolve_rich_payload(
    region: DropRegion,
    ctx: DropContext,
    option_pane: Option<PaneId>,
) -> DropPlan {
    let forbidden = DropPlan {
        region: DropRegion::Forbidden,
        primary: DropAction::Forbidden,
        choices: Vec::new(),
        active_choice: None,
        os_effect: DragEffect::None,
        hint: None,
        header_line: None,
        split_preview: None,
        tree_dir: None,
        pane: None,
    };
    let in_pane = matches!(
        region,
        DropRegion::PaneBody { .. } | DropRegion::PaneEdge { .. }
    );
    match ctx.payload_kind {
        PayloadKind::Files => forbidden,
        PayloadKind::ImageBytes => {
            if in_pane && ctx.can_insert_markdown {
                DropPlan {
                    region,
                    primary: DropAction::EmbedImage,
                    choices: Vec::new(),
                    active_choice: None,
                    os_effect: DragEffect::Copy,
                    hint: Some(DropAction::EmbedImage),
                    header_line: None,
                    split_preview: None,
                    tree_dir: None,
                    pane: option_pane,
                }
            } else {
                forbidden
            }
        }
        PayloadKind::Url => {
            if matches!(region, DropRegion::Terminal) {
                DropPlan {
                    region,
                    primary: DropAction::TerminalPath,
                    choices: Vec::new(),
                    active_choice: None,
                    os_effect: DragEffect::Copy,
                    hint: Some(DropAction::TerminalPath),
                    header_line: None,
                    split_preview: None,
                    tree_dir: None,
                    pane: None,
                }
            } else if in_pane && (ctx.can_insert_markdown || ctx.can_insert_text) {
                DropPlan {
                    region,
                    primary: DropAction::InsertLink,
                    choices: Vec::new(),
                    active_choice: None,
                    os_effect: DragEffect::Link,
                    hint: Some(DropAction::InsertLink),
                    header_line: None,
                    split_preview: None,
                    tree_dir: None,
                    pane: option_pane,
                }
            } else {
                forbidden
            }
        }
        PayloadKind::Text => {
            if matches!(region, DropRegion::Terminal) {
                DropPlan {
                    region,
                    primary: DropAction::TerminalPath,
                    choices: Vec::new(),
                    active_choice: None,
                    os_effect: DragEffect::Copy,
                    hint: Some(DropAction::TerminalPath),
                    header_line: None,
                    split_preview: None,
                    tree_dir: None,
                    pane: None,
                }
            } else if in_pane && (ctx.can_insert_markdown || ctx.can_insert_text) {
                DropPlan {
                    region,
                    primary: DropAction::InsertText,
                    choices: Vec::new(),
                    active_choice: None,
                    os_effect: DragEffect::Copy,
                    hint: Some(DropAction::InsertText),
                    header_line: None,
                    split_preview: None,
                    tree_dir: None,
                    pane: option_pane,
                }
            } else {
                forbidden
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane() -> PaneId {
        PaneId(1)
    }

    #[test]
    fn header_drop_always_opens_new_tab_without_full_tint() {
        let line = Rect::new(120.0, 8.0, 2.0, 24.0);
        let plan = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneHeader {
                pane: pane(),
                tab_slot: Some((1, line)),
            },
            DropContext {
                can_insert_markdown: true,
                all_in_workspace: true,
                has_splittable_tab: true,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(plan.primary, DropAction::OpenNewTab);
        assert_eq!(plan.hint, Some(DropAction::OpenNewTab));
        assert_eq!(plan.header_line, Some(line));
        assert_eq!(plan.split_preview, None);
        assert!(plan.choices.is_empty());
    }

    #[test]
    fn markdown_body_offers_insert_new_tab_and_workspace_open_without_tint() {
        let ctx_ext = DropContext {
            can_insert_markdown: true,
            ..Default::default()
        };
        let ext = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            ctx_ext,
            Some(Rect::new(0.0, 0.0, 100.0, 100.0)),
            None,
        );
        assert_eq!(ext.primary, DropAction::InsertLink);
        assert_eq!(
            ext.choices,
            vec![DropAction::InsertLink, DropAction::OpenNewTab]
        );
        assert_eq!(ext.split_preview, None);
        assert_eq!(ext.os_effect, DragEffect::Link);

        let ctx_ws = DropContext {
            can_insert_markdown: true,
            all_in_workspace: true,
            ..Default::default()
        };
        let ws = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            ctx_ws,
            None,
            None,
        );
        assert_eq!(
            ws.choices,
            vec![
                DropAction::InsertLink,
                DropAction::OpenNewTab,
                DropAction::Open
            ]
        );

        let same = resolve_drop(
            DropOrigin::InternalTree,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                same_as_active_doc: true,
                ..ctx_ws
            },
            None,
            None,
        );
        assert_eq!(
            same.choices,
            vec![DropAction::InsertLink, DropAction::OpenNewTab]
        );

        let img = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                can_insert_markdown: true,
                all_images: true,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(img.primary, DropAction::EmbedImage);
        assert_eq!(
            img.choices,
            vec![DropAction::EmbedImage, DropAction::OpenNewTab]
        );
    }

    #[test]
    fn non_markdown_body_drops_insert_action_and_pill_overrides_primary() {
        let ctx = DropContext {
            can_insert_markdown: false,
            all_in_workspace: true,
            ..Default::default()
        };
        let body = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            ctx,
            None,
            None,
        );
        assert_eq!(body.primary, DropAction::OpenNewTab);
        assert_eq!(body.choices, vec![DropAction::OpenNewTab, DropAction::Open]);

        let pill = resolve_drop(
            DropOrigin::External,
            DropRegion::OptionPill(DropAction::Open),
            ctx,
            None,
            Some(pane()),
        );
        assert_eq!(pill.primary, DropAction::Open);
        assert_eq!(pill.active_choice, Some(DropAction::Open));
        assert_eq!(pill.pane, Some(pane()));
    }

    #[test]
    fn edge_split_requires_splittable_tab_and_non_directory_payload() {
        let preview = Rect::new(50.0, 0.0, 50.0, 100.0);
        let split = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneEdge {
                pane: pane(),
                axis: Axis::Row,
                before: false,
            },
            DropContext {
                has_splittable_tab: true,
                ..Default::default()
            },
            Some(preview),
            None,
        );
        assert_eq!(
            split.primary,
            DropAction::Split {
                pane: pane(),
                axis: Axis::Row,
                before: false,
            }
        );
        assert_eq!(split.split_preview, Some(preview));

        let folder = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneEdge {
                pane: pane(),
                axis: Axis::Row,
                before: false,
            },
            DropContext {
                has_dir: true,
                has_splittable_tab: true,
                ..Default::default()
            },
            Some(preview),
            None,
        );
        assert_eq!(folder.primary, DropAction::HandleFolder);
        assert_eq!(folder.split_preview, None);
    }

    #[test]
    fn sidebar_and_terminal_respect_origin_and_copy_modifier() {
        let dir = PathBuf::from("/ws/sub");
        let ext_file = resolve_drop(
            DropOrigin::External,
            DropRegion::SidebarTree(dir.clone()),
            DropContext::default(),
            None,
            None,
        );
        assert_eq!(ext_file.primary, DropAction::CopyToDir);
        assert_eq!(ext_file.os_effect, DragEffect::Copy);

        let int_move = resolve_drop(
            DropOrigin::InternalTree,
            DropRegion::SidebarTree(dir.clone()),
            DropContext::default(),
            None,
            None,
        );
        assert_eq!(int_move.primary, DropAction::MoveToDir);
        assert_eq!(int_move.os_effect, DragEffect::Move);

        let int_copy = resolve_drop(
            DropOrigin::InternalTree,
            DropRegion::SidebarTree(dir),
            DropContext {
                copy_modifier: true,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(int_copy.primary, DropAction::CopyToDir);

        let term = resolve_drop(
            DropOrigin::External,
            DropRegion::Terminal,
            DropContext::default(),
            None,
            None,
        );
        assert_eq!(term.primary, DropAction::TerminalPath);
        assert_eq!(term.os_effect, DragEffect::Copy);
    }

    #[test]
    fn forbidden_region_emits_none_effect_and_no_choices() {
        let plan = resolve_drop(
            DropOrigin::InternalTree,
            DropRegion::Forbidden,
            DropContext {
                can_insert_markdown: true,
                all_in_workspace: true,
                has_splittable_tab: true,
                ..Default::default()
            },
            Some(Rect::new(0.0, 0.0, 100.0, 100.0)),
            Some(pane()),
        );
        assert_eq!(plan.primary, DropAction::Forbidden);
        assert_eq!(plan.os_effect, DragEffect::None);
        assert!(plan.choices.is_empty());
        assert_eq!(plan.hint, None);
        assert_eq!(plan.split_preview, None);
    }

    #[test]
    fn prefer_open_on_body_selects_open_or_new_tab_for_non_images_while_keeping_choices() {
        let ws = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                can_insert_markdown: true,
                all_in_workspace: true,
                prefer_open_on_body: true,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(ws.primary, DropAction::Open);
        assert!(ws.choices.contains(&DropAction::InsertLink));

        let ext = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                can_insert_markdown: true,
                prefer_open_on_body: true,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(ext.primary, DropAction::OpenNewTab);
        assert!(ext.choices.contains(&DropAction::InsertLink));

        let same = resolve_drop(
            DropOrigin::InternalTree,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                can_insert_markdown: true,
                all_in_workspace: true,
                same_as_active_doc: true,
                prefer_open_on_body: true,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(same.primary, DropAction::OpenNewTab);
        assert!(same.choices.contains(&DropAction::InsertLink));

        let img = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                can_insert_markdown: true,
                all_images: true,
                all_in_workspace: true,
                prefer_open_on_body: true,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(img.primary, DropAction::EmbedImage);
        assert!(img.choices.contains(&DropAction::EmbedImage));
    }

    #[test]
    fn rich_payloads_resolve_for_markdown_plain_text_terminal_and_readonly() {
        let img = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                payload_kind: PayloadKind::ImageBytes,
                can_insert_markdown: true,
                can_insert_text: true,
                ..Default::default()
            },
            None,
            Some(pane()),
        );
        assert_eq!(img.primary, DropAction::EmbedImage);
        assert_eq!(img.os_effect, DragEffect::Copy);
        assert!(img.choices.is_empty());

        let img_ro = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                payload_kind: PayloadKind::ImageBytes,
                can_insert_markdown: false,
                can_insert_text: false,
                ..Default::default()
            },
            None,
            Some(pane()),
        );
        assert_eq!(img_ro.primary, DropAction::Forbidden);

        let url_md = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                payload_kind: PayloadKind::Url,
                can_insert_markdown: true,
                can_insert_text: true,
                ..Default::default()
            },
            None,
            Some(pane()),
        );
        assert_eq!(url_md.primary, DropAction::InsertLink);
        assert_eq!(url_md.os_effect, DragEffect::Link);

        let text_plain = resolve_drop(
            DropOrigin::External,
            DropRegion::PaneBody { pane: pane() },
            DropContext {
                payload_kind: PayloadKind::Text,
                can_insert_markdown: false,
                can_insert_text: true,
                ..Default::default()
            },
            None,
            Some(pane()),
        );
        assert_eq!(text_plain.primary, DropAction::InsertText);
        assert_eq!(text_plain.os_effect, DragEffect::Copy);

        let url_term = resolve_drop(
            DropOrigin::External,
            DropRegion::Terminal,
            DropContext {
                payload_kind: PayloadKind::Url,
                ..Default::default()
            },
            None,
            None,
        );
        assert_eq!(url_term.primary, DropAction::TerminalPath);
        assert_eq!(url_term.os_effect, DragEffect::Copy);

        for kind in [PayloadKind::Text, PayloadKind::ImageBytes, PayloadKind::Url] {
            let header = resolve_drop(
                DropOrigin::External,
                DropRegion::PaneHeader {
                    pane: pane(),
                    tab_slot: None,
                },
                DropContext {
                    payload_kind: kind,
                    can_insert_markdown: true,
                    can_insert_text: true,
                    ..Default::default()
                },
                None,
                Some(pane()),
            );
            assert_eq!(header.primary, DropAction::Forbidden);
        }
    }
}
