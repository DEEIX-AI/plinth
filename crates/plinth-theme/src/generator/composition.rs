//! 先定一套阅读场景，再在场景内选色对、版式和工作区。两种外观共用这次选择。
use super::fonts::{Face, pairings};
use super::layers::*;
use super::{
    AMBER, AccentFamily, COBALT, DUSK, FontCandidate, INDIGO, MIST, MOSS, NEUTRAL, OAT, PAPER,
    PETAL, PINE, PLUM, ROSE, SAGE, SALT, SLATE, SplitMix, SurfaceFamily, TEAL, ThemeLocks,
    VERMILION, oklch,
};
use crate::draft::ThemeDraft;
use crate::{Backdrop, ThemeLayout};

#[derive(Clone, Copy)]
pub(super) enum Heading {
    Plain,
    Ruled,
    Centered,
    Ribbon,
    Double,
    Accent,
    Tech,
}
#[derive(Clone, Copy)]
pub(super) enum Blocks {
    Grid,
    Book,
    Soft,
    Minimal,
    Tiles,
    Engineering,
}
#[derive(Clone, Copy)]
pub(super) enum Rhythm {
    Airy,
    Balanced,
    Wide,
    Compact,
    Literary,
    Crisp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Workspace {
    Continuous,
    Rail,
    Split,
    Paper,
    Wash,
}

struct Plan {
    paper: SurfaceFamily,
    accent: AccentFamily,
    face: Face,
    heading: Heading,
    blocks: Blocks,
    rhythm: Rhythm,
    workspace: Workspace,
    syntax_chroma: f32,
}

impl Plan {
    fn new(seed: u64) -> Self {
        use Blocks::*;
        use Face::*;
        use Heading::*;
        use Rhythm::*;
        use Workspace::*;
        let mut rng = SplitMix(seed ^ 0xC9A2_D9BF);
        // 两组场景交替，应用的种子步长为奇数。连续点击不会两次抽到同一场景。
        let scene = 2 * rng.pick(3) + (seed & 1) as usize;
        type Pair = (SurfaceFamily, AccentFamily);
        type Setting = (Face, Heading, Blocks, Rhythm);
        let (palette, settings, workspace, syntax_chroma): (&[Pair], &[Setting], _, _) = match scene
        {
            // 随笔。留出纸面，重心在书名和字形。
            0 => (
                &[
                    (PAPER, VERMILION),
                    (PAPER, SLATE),
                    (OAT, AMBER),
                    (OAT, PINE),
                ],
                &[
                    (Serif, Centered, Book, Literary),
                    (Serif, Plain, Minimal, Airy),
                ],
                Continuous,
                0.68,
            ),
            // 技术手册。宽栏、可辨的代码和表格边界。
            1 => (
                &[
                    (NEUTRAL, COBALT),
                    (MIST, INDIGO),
                    (SALT, TEAL),
                    (NEUTRAL, SLATE),
                ],
                &[(Sans, Tech, Engineering, Wide), (Sans, Ruled, Grid, Crisp)],
                Split,
                1.0,
            ),
            // 田野笔记。内收文件树，标记与标题共用一个色相。
            2 => (
                &[(SAGE, MOSS), (SAGE, PINE), (SALT, PINE), (PAPER, MOSS)],
                &[(Mixed, Accent, Book, Balanced), (Mixed, Plain, Soft, Airy)],
                Rail,
                0.78,
            ),
            // 笺纸。唯一带柔和渐变的场景，不叠加强色标题或装饰线。
            3 => (
                &[(PETAL, ROSE), (DUSK, PLUM), (MIST, COBALT), (SALT, TEAL)],
                &[(Sans, Plain, Soft, Balanced), (Sans, Plain, Minimal, Airy)],
                Wash,
                0.74,
            ),
            // 工作台。短行距和紧凑文件树适合频繁导航。
            4 => (
                &[
                    (NEUTRAL, TEAL),
                    (MIST, SLATE),
                    (DUSK, INDIGO),
                    (NEUTRAL, PINE),
                ],
                &[(Sans, Ribbon, Tiles, Compact), (Sans, Tech, Grid, Balanced)],
                Paper,
                0.92,
            ),
            // 刊物。衬线标题与细分隔线保持黑白层级。
            _ => (
                &[
                    (PAPER, AMBER),
                    (NEUTRAL, VERMILION),
                    (PETAL, PLUM),
                    (SAGE, SLATE),
                ],
                &[
                    (Mixed, Double, Minimal, Airy),
                    (Mixed, Ruled, Book, Balanced),
                ],
                Continuous,
                0.72,
            ),
        };
        let &(mut paper, accent) = rng.choose(palette);
        if workspace == Wash {
            // 让渐变留在纸面外，避免大面积彩色背景和行内高亮竞争。
            paper.light_c *= 0.32;
            paper.light_l = 0.986;
            paper.dark_c *= 0.52;
        }
        let &(face, heading, blocks, rhythm) = rng.choose(settings);
        Self {
            paper,
            accent,
            face,
            heading,
            blocks,
            rhythm,
            workspace,
            syntax_chroma,
        }
    }

    fn chrome(&self, draft: &mut ThemeDraft) -> (String, String) {
        use Workspace::*;
        let (zh, en, inset, radius, row, padding) = match self.workspace {
            Continuous => ("一体纸面", "Continuous", 0, 0, 34, 48),
            Rail => ("内收侧栏", "Inset sidebar", 0, 0, 34, 44),
            Split => ("平直分栏", "Split", 0, 0, 30, 32),
            Paper => ("轻卡片", "Inset paper", 6, 6, 30, 32),
            Wash => ("柔光笺纸", "Wash", 9, 10, 34, 46),
        };
        let rail = self.workspace == Rail;
        let flat = matches!(self.workspace, Continuous | Split);
        draft.layout = ThemeLayout {
            surface_inset: Some(inset),
            surface_radius: Some(radius),
            surface_gap: Some(inset),
            sidebar_inset: rail.then_some(8),
            sidebar_radius: rail.then_some(12),
            tree_radius: Some(if flat { 0 } else { 7 }),
            tree_selection_inset: Some(if flat { 0 } else { 7 }),
            tree_selection_shadow: Some(self.workspace == Wash),
            tree_row_height: Some(row),
            tree_icons: Some(true),
            compact_search: Some(true),
            tabs_inside: Some(true),
            page_padding: Some(padding),
        };
        let dark = draft.dark;
        // 柔光用相邻色相。正文和弹层仍使用不透明的纯色底。
        draft.backdrop = (self.workspace == Wash).then(|| {
            let base_hue = crate::ShadeScale::new(current_accent_rgb(draft)).hue();
            let stop = |offset: f32| {
                let hue = (base_hue + offset).rem_euclid(360.0);
                oklch(
                    if dark { 0.245 } else { 0.924 },
                    if dark { 0.036 } else { 0.033 },
                    hue,
                )
            };
            Backdrop {
                stops: [stop(-24.0), stop(16.0), stop(64.0)],
                angle: 146.0,
                middle: 0.54,
                glow: Some(stop(-58.0)),
                reach: 0.7,
            }
        });
        let sidebar = match self.workspace {
            Continuous => "$card".into(),
            _ => "$frame".into(),
        };
        draft.chrome.clear();
        draft.chrome.insert("sidebar_bg".into(), sidebar);
        for key in ["top_bar_bg", "status_bar_bg"] {
            draft.chrome.insert(key.into(), "$card".into());
        }
        draft.chrome.insert("caret".into(), "$accent".into());
        if !flat {
            draft.chrome.insert("folder".into(), "$accent".into());
        }
        // 文件行默认由主题引擎从实时强调色和侧栏表面推导，只有亮色笺纸需要浮起的白色选中条。
        if self.workspace == Wash && !dark {
            draft
                .chrome
                .insert("tree_selected_bg".into(), "$card".into());
        }
        draft.tinted_tab = Some(matches!(self.workspace, Rail | Paper));
        (zh.into(), en.into())
    }
}

pub(super) type Labels = [(String, String); super::ThemeDimension::ALL.len()];

pub(super) fn compose(
    draft: &mut ThemeDraft,
    seed: u64,
    locks: &ThemeLocks,
    fonts: &[FontCandidate<'_>],
    pair: bool,
) -> Labels {
    use super::ThemeDimension as Layer;
    let plan = Plan::new(seed);
    let mut labels = Labels::default();
    let was_paired = draft.is_adaptive();
    if pair {
        draft.ensure_pair();
    }
    let active = draft.dark;
    // 字体选择只做一次，也不会因本机安装的字体数量影响其他维度。
    if !locks.fonts {
        let pool = pairings(fonts, Some(plan.face));
        labels[Layer::Fonts as usize] =
            roll_fonts_layer(draft, SplitMix(seed ^ 0x7777_8888).choose(&pool));
    }
    if !locks.rhythm {
        labels[Layer::Rhythm as usize] =
            roll_rhythm_layer(draft, &mut SplitMix(seed ^ 0xDDDD_EEEE), plan.rhythm);
    }
    for other in [false, true] {
        if other && !draft.is_adaptive() {
            break;
        }
        draft.select_variant(active ^ other);
        // 单色草稿第一次整套随机时，锁只作用于已有的那一面。
        let initialize = other && !was_paired;
        if !locks.surface || initialize {
            labels[Layer::Surface as usize] =
                roll_surface_layer(draft, &mut SplitMix(seed ^ 0x1111_2222), plan.paper);
            draft.gutter = None;
        }
        if !locks.accent || initialize {
            labels[Layer::Accent as usize] =
                roll_accent_layer(draft, &mut SplitMix(seed ^ 0x3333_4444), plan.accent);
        }
        if !locks.syntax || initialize {
            labels[Layer::Syntax as usize] =
                roll_syntax_layer(draft, &mut SplitMix(seed ^ 0x5555_6666), plan.syntax_chroma);
            draft.git = None;
            draft.ansi = None;
        }
        if !locks.headings {
            labels[Layer::Headings as usize] =
                roll_headings_layer(draft, &mut SplitMix(seed ^ 0x9999_AAAA), plan.heading);
        }
        if !locks.blocks {
            labels[Layer::Blocks as usize] = roll_blocks_layer(draft, plan.blocks);
        }
        if !locks.chrome {
            labels[Layer::Chrome as usize] = plan.chrome(draft);
        }
    }
    draft.select_variant(active);
    if pair {
        draft.description = Some(format!(
            "Generated in Plinth Theme Mixer (seed {seed:016x})."
        ));
    }
    labels
}
