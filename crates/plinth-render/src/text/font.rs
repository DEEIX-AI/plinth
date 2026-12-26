//! 字体：按需 mmap 字体文件，不扫描系统字体库。
//!
//! 槽位依次是等宽字体、界面字体、等宽字体的斜体、数学字体、终端字体及其斜体，其后是按优先级
//! 排列的后备字体，最后是用户在字体列表中写在主字体之后的字体；斜体和后备字体在首次需要时才
//! 映射文件。候选路径按平台给出，用户配置的字体排在最前面。

use std::ops::Range;
use std::path::PathBuf;

use skrifa::raw::types::NameId;

use crate::FontSpec;
use crate::cache::{FastMap, FastSet};
use crate::text::face::{Face, REGULAR, name, postscript_name};
use crate::text::font_path::FontFile;

/// 字体种类：编辑区、界面、正文、注释斜体、数学字体，以及终端的正体和斜体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontKind {
    /// 编辑区的等宽字体。
    Mono,
    /// 界面字体（文件树、标签、状态栏）。
    Ui,
    /// 文档正文字体（Markdown 正文与标题）；未单独设置时与 [`FontKind::Ui`] 相同。
    Body,
    /// 等宽字体的斜体，用于注释。
    ///
    /// 字体没有斜体或斜体的字宽与正体不同时，把正体斜切代替。
    MonoItalic,
    /// 数学字体（Markdown 预览里的公式）：macOS 自带的 STIX Two Math 这类，字母、数字、
    /// 运算符风格一致。
    ///
    /// 系统没有时用界面字体。
    Math,
    /// 终端的等宽字体；没有单独设置终端字体时即 [`FontKind::Mono`]。
    Terminal,
    /// 终端字体的斜体；没有单独设置终端字体时即 [`FontKind::MonoItalic`]。
    TerminalItalic,
    /// 标题专用字体，未配置时使用正文。
    Heading,
    /// 强调用字族，缺字时使用正文字体并斜切。
    BodyEmphasis,
}

impl FontKind {
    /// 字体种类的个数。
    const COUNT: usize = 9;

    /// 是否为斜体：要斜体的字落到正体字体上时斜切。
    pub(crate) fn italic(self) -> bool {
        matches!(self, FontKind::MonoItalic | FontKind::TerminalItalic)
    }
}

/// macOS 系统自带的苹方所在的文件（macOS 15 起）。
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "called only on macOS")
)]
const PINGFANG: &str =
    "/System/Library/PrivateFrameworks/FontServices.framework/Resources/Reserved/PingFangUI.ttc";

/// 可以设置的最小字重。
pub(crate) const WEIGHT_MIN: u16 = 100;
/// 可以设置的最大字重。
pub(crate) const WEIGHT_MAX: u16 = 900;

/// 字体槽位的状态。
enum Slot {
    /// 尚未映射，值是候选字体。
    Pending(Choices),
    /// 已映射，附带打开该槽位的字体文件（用于按需加载同族真粗体）。
    Ready(Face, Option<FontFile>),
    /// 候选文件都无法打开。
    Missing,
}

/// 常规槽位对应的真粗体槽位状态。
#[derive(Clone, Copy)]
enum BoldSlot {
    /// 尚未尝试加载真粗体。
    Pending,
    /// 已加载真粗体到指定槽位。
    Ready(u16),
    /// 该字体无可用真粗体，回退到模拟加粗。
    Unavailable,
}

/// 等宽字体所在的槽位；各槽位的顺序见模块文档。
pub(crate) const MONO: u16 = 0;
/// 界面字体所在的槽位。
const UI: u16 = 1;
/// 文档正文字体所在的槽位；未单独设置时为 `Missing`（使用界面字体）。
const BODY: u16 = 2;
/// 等宽字体的斜体所在的槽位。
const MONO_ITALIC: u16 = 3;
/// 数学字体所在的槽位。
const MATH: u16 = 4;
/// 终端字体所在的槽位；没有单独设置终端字体时为 `Missing`。
const TERMINAL: u16 = 5;
/// 终端字体的斜体所在的槽位。
const TERMINAL_ITALIC: u16 = 6;
/// 第一个后备字体的槽位。
const HEADING: u16 = 7;
const EMPHASIS: u16 = 8;
const FALLBACK: u16 = 9;

/// 一项字体设置中最多使用的字体数（个）：常见的写法只有两三个字体。
const LISTED_FONTS: usize = 16;

/// 字符是否属于中日韩文字、标点或假名脚本区间。
fn is_cjk_script(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3100..=0x312F
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
            | 0x20000..=0x2FA1F
    )
}

/// 字符解析结果缓存的最大项数（项，65536）。
///
/// 缓存项随出现过的字符数增长，满了就整体清空。该值是经验值。
const RESOLVED_ENTRIES: usize = 1 << 16;

/// 把 `(kind, c)` 打包成单个 `u64` 缓存键，减少热路径哈希与比较开销。
#[inline(always)]
fn resolved_key(kind: FontKind, c: char) -> u64 {
    ((kind as u64) << 32) | u64::from(c as u32)
}

/// 最多记录的系统后备未命中码点数，防止极端全字符扫描场景下集合无限膨胀。
const FALLBACK_MISS_ENTRIES: usize = 4096;
/// 同一 256 码点块内连续触发系统后备未命中的上限：超过后直接跳过外部字体查询。
const FALLBACK_BLOCK_MISS_LIMIT: u8 = 3;
/// 最多记录的无法打开的系统后备字体文件数，避免重复打开坏文件或受限路径。
const FALLBACK_UNOPENABLE_ENTRIES: usize = 512;

type ItalicKey = (u16, bool, Option<u16>);
type ItalicMap = FastMap<ItalicKey, Option<(u16, bool)>>;

/// 全部字体槽位及字符解析缓存。
pub(crate) struct Fonts {
    /// 字体槽位，顺序见模块文档。
    slots: Vec<Slot>,
    /// 各槽位对应的真粗体槽位状态，与 `slots` 一一对应。
    bold_of: Vec<BoldSlot>,
    /// 各槽位本身是否为真斜体字面（含可变字体 `ital`/`slnt` 实例化结果），与 `slots` 一一对应。
    is_italic_slot: Vec<bool>,
    /// 按 `(基础槽位, 是否粗体, 显式字重)` 懒加载并缓存的真斜体槽位及其 `faux_bold` 标志。
    italic_of: ItalicMap,
    /// 各字体的字重偏移（见 [`Face::open_at`]）。
    shift: i16,
    /// 字符解析结果缓存：打包后的 `(字体种类, 字符)` →（槽位，字形 id）。
    resolved: FastMap<u64, (u16, u16)>,
    /// 粗体字符解析结果缓存：打包后的 `(字体种类, 字符)` →（槽位，字形 id，是否需要模拟加粗）。
    resolved_bold: FastMap<u64, (u16, u16, bool)>,
    /// 斜体/粗斜体样式解析缓存：`(字体种类, 样式, 字符)` →（槽位，字形 id，是否需要模拟加粗）。
    resolved_styled: FastMap<(FontKind, crate::Faux, char), (u16, u16, bool)>,
    /// ASCII 的快速路径：`[字体种类][码点]` →（槽位，字形 id），字体里没有该字符时为 `None`。
    ///
    /// 用于避免每个字符都查哈希表。
    ascii: [[Option<(u16, u16)>; 128]; FontKind::COUNT],
    /// 粗体 ASCII 的快速路径：`[字体种类][码点]` →（槽位，字形 id，是否需要模拟加粗）。
    ascii_bold: [[Option<(u16, u16, bool)>; 128]; FontKind::COUNT],
    /// 平台后备字体的槽位范围。
    fallbacks: Range<u16>,
    /// 从系统按字符补齐的后备槽位，排在配置与平台默认字体之后。
    system_fallbacks: Vec<u16>,
    /// 系统后备查询未命中的码点负缓存（跨字体种类共享）。
    fallback_misses: FastSet<u32>,
    /// 按 256 码点块（`cp >> 8`）累计的系统后备未命中次数，用于对缺失整块脚本限流。
    fallback_miss_blocks: FastMap<u32, u8>,
    /// 已通过系统后备加载进 `system_fallbacks` 的字体文件集合，避免重复打开。
    fallback_loaded_files: FastSet<FontFile>,
    /// 已尝试打开但失败的系统后备字体文件集合，避免重复探测。
    fallback_unopenable_files: FastSet<FontFile>,
    /// 彩色 emoji 字体所在的后备槽位；默认按 emoji 显示的字符先在这里找。
    emoji: Option<u16>,
    /// 等宽字体、界面字体、正文字体和终端字体的列表中写在主字体之后的字体所在的槽位范围，依次尝试。
    listed: [Range<u16>; 6],
    /// 正文、标题、等宽和界面的中日韩文字优先字体槽位范围。
    cjk_listed: [Range<u16>; 4],
    /// 通用模式下界面专用西文字体，保留 UI 槽位给其他文字作原有回退。
    ui_latin: Option<u16>,
    emphasis_slots: Range<u16>,
    weighted: FastMap<(u16, u16), u16>,
    /// 混排回退槽位的保守视觉字号对齐系数（`1.0` 表示不缩放，按 `(effective_kind, slot)` 懒缓存）。
    slot_scales: FastMap<(FontKind, u16), f32>,
}

impl Fonts {
    /// 加载字体；`mono`、`ui`、`body` 和 `terminal` 是用户配置里指定的字体列表，为空时等宽字体和界面
    /// 字体用内置候选，正文用界面字体，终端用等宽字体。
    ///
    /// 列表中第一个能打开的字体是主字体，其余的字体在主字体缺字时依次尝试。指定的正文或终端字体都打不
    /// 开时退回界面或等宽字体，不报错。`weight` 是全部文字的字重，超出 100 至 900 时取最接近的值。
    ///
    /// # Errors
    ///
    /// 所有候选中都找不到可用的等宽字体时，返回列出已尝试路径的错误描述。
    ///
    /// # Panics
    ///
    /// 等宽字体成功打开后又立即无法打开时 panic。
    pub(crate) fn load(
        mono: &[FontSpec],
        ui: &[FontSpec],
        body: &[FontSpec],
        terminal: &[FontSpec],
        weight: u16,
    ) -> Result<Fonts, String> {
        Self::load_set(
            crate::FontSet {
                mono,
                ui,
                body,
                terminal,
                ..crate::FontSet::default()
            },
            weight,
        )
    }

    pub(crate) fn load_set(set: crate::FontSet<'_>, weight: u16) -> Result<Fonts, String> {
        let crate::FontSet {
            mono,
            ui,
            body,
            terminal,
            heading,
            emphasis,
            body_cjk,
            heading_cjk,
            mono_cjk,
            math,
            ui_latin,
            ui_cjk,
        } = set;
        let shift = weight.clamp(WEIGHT_MIN, WEIGHT_MAX) as i16 - REGULAR as i16;
        // 指定的字体不可用时退回内置候选而不报错：字体配置有误时程序仍可启动。
        let listed = [mono, ui, body, terminal, heading, emphasis].map(resolve_list);
        let math_resolved = resolve_list(math);
        let cjk_resolved = [body_cjk, heading_cjk, mono_cjk, ui_cjk].map(resolve_list);
        let candidates = Candidates::for_platform(&listed[0], &listed[1]);
        let (mono, mono_file) = first_opened(&candidates.mono, shift).ok_or_else(|| {
            format!(
                "找不到等宽字体，尝试过：{:?}。可以用 PLINTH_FONT 指定字体文件，\
                 或在配置里设置 editor.font。",
                candidates.mono.iter().map(|f| &f.path).collect::<Vec<_>>()
            )
        })?;

        // 没有界面字体时用等宽字体代替。
        let (ui, ui_file) = first_opened(&candidates.ui, shift)
            .or_else(|| first_opened(&candidates.mono, shift))
            .expect("等宽字体刚刚成功打开过");

        let (body_slot, body_file) = match first_opened(&listed[2], shift) {
            Some((face, file)) => (Slot::Ready(face, Some(file.clone())), Some(file)),
            None => (Slot::Missing, None),
        };

        let italic = italic_candidates(&mono_file, &mono);
        // 数学字体一开始就映射（只是映射文件，很快）：度量要用到它，`metrics` 不能再去加载。
        let math = first_opened(&math_resolved, shift)
            .or_else(|| first_opened(&candidates.math, shift))
            .map_or(Slot::Missing, |(face, file)| Slot::Ready(face, Some(file)));
        // 终端字体同样一开始就映射：度量要用到它。
        let (terminal, terminal_italic, terminal_file) = match first_opened(&listed[3], shift) {
            Some((face, file)) => {
                let italic = italic_candidates(&file, &face);
                (
                    Slot::Ready(face, Some(file.clone())),
                    Slot::Pending(Choices::files(italic)),
                    Some(file),
                )
            }
            None => (Slot::Missing, Slot::Missing, None),
        };
        let (heading_slot, heading_file) = match first_opened(&listed[4], shift) {
            Some((face, file)) => (Slot::Ready(face, Some(file.clone())), Some(file)),
            None => (Slot::Missing, None),
        };
        let mut slots = vec![
            Slot::Ready(mono, Some(mono_file.clone())),
            Slot::Ready(ui, Some(ui_file.clone())),
            body_slot,
            Slot::Pending(Choices::files(italic)),
            math,
            terminal,
            terminal_italic,
            heading_slot,
            pending_font(&listed[5]),
        ];
        let emoji = resolve_emoji_slot(candidates.emoji);
        slots.extend(candidates.fallbacks.into_iter().map(Slot::Pending));
        let fallbacks = FALLBACK..slots.len() as u16;
        // 列表中主字体之外的字体到第一次用到时才打开。排在主字体之前的字体刚才已打不开，到时
        // 再试一次即成为 `Missing`。没有正文或终端字体时，对应列表不再使用。
        let chosen = [
            Some(&mono_file),
            Some(&ui_file),
            body_file.as_ref(),
            terminal_file.as_ref(),
            heading_file.as_ref(),
            listed[5].first(),
        ];
        let listed = std::array::from_fn(|i| {
            let start = slots.len() as u16;
            if chosen[i].is_some() {
                let rest = listed[i].iter().filter(|file| Some(*file) != chosen[i]);
                slots.extend(rest.map(|file| Slot::Pending(Choices::files(vec![file.clone()]))));
            }
            start..slots.len() as u16
        });
        let ui_latin = first_opened(&resolve_list(ui_latin), shift).and_then(|(face, file)| {
            let slot = u16::try_from(slots.len()).ok().filter(|&s| s < u16::MAX)?;
            slots.push(Slot::Ready(face, Some(file)));
            Some(slot)
        });
        let cjk_listed = std::array::from_fn(|i| {
            let start = slots.len();
            let room = usize::from(u16::MAX).saturating_sub(start);
            for file in cjk_resolved[i].iter().take(room) {
                slots.push(Slot::Pending(Choices::files(vec![file.clone()])));
            }
            (start as u16)..(slots.len() as u16)
        });

        let bold_of = vec![BoldSlot::Pending; slots.len()];
        let mut is_italic_slot = vec![false; slots.len()];
        is_italic_slot[MONO_ITALIC as usize] = true;
        is_italic_slot[TERMINAL_ITALIC as usize] = true;
        let mut fonts = Fonts {
            slots,
            bold_of,
            is_italic_slot,
            italic_of: FastMap::default(),
            shift,
            resolved: FastMap::default(),
            resolved_bold: FastMap::default(),
            resolved_styled: FastMap::default(),
            ascii: [[None; 128]; FontKind::COUNT],
            ascii_bold: [[None; 128]; FontKind::COUNT],
            fallbacks,
            system_fallbacks: Vec::new(),
            fallback_misses: FastSet::default(),
            fallback_miss_blocks: FastMap::default(),
            fallback_loaded_files: FastSet::default(),
            fallback_unopenable_files: FastSet::default(),
            emoji,
            emphasis_slots: listed[5].clone(),
            weighted: FastMap::default(),
            slot_scales: FastMap::default(),
            listed,
            cjk_listed,
            ui_latin,
        };

        for kind in [FontKind::Mono, FontKind::Ui, FontKind::Math] {
            fonts.fill_ascii(kind);
        }
        if fonts.effective(FontKind::Body) == FontKind::Body {
            fonts.fill_ascii(FontKind::Body);
        }
        if fonts.face(TERMINAL).is_some() {
            fonts.fill_ascii(FontKind::Terminal);
        }
        if fonts.face(HEADING).is_some() {
            fonts.fill_ascii(FontKind::Heading);
        }

        Ok(fonts)
    }

    /// 返回实际使用的字体种类：没有单独的终端字体时，终端的正体、斜体即等宽字体的正体、斜体；
    /// 没有单独的正文字体时，正文即界面字体。
    fn effective(&self, kind: FontKind) -> FontKind {
        let separate_terminal = self.face(TERMINAL).is_some();
        // 界面单独换字时，正文仍然走原来的 UI 回退链。
        let separate_body = self.face(BODY).is_some()
            || !self.cjk_listed[0].is_empty()
            || self.ui_latin.is_some()
            || !self.cjk_listed[3].is_empty();
        let separate_heading = !matches!(self.slots[HEADING as usize], Slot::Missing)
            || !self.cjk_listed[1].is_empty();
        match kind {
            FontKind::Heading if !separate_heading => self.effective(FontKind::Body),
            FontKind::Body if !separate_body => FontKind::Ui,
            FontKind::Terminal if !separate_terminal => FontKind::Mono,
            FontKind::TerminalItalic if !separate_terminal => FontKind::MonoItalic,
            kind => kind,
        }
    }

    /// 返回斜体种类 `kind` 对应的（斜体槽位，正体槽位）；不是斜体时返回 `None`。
    fn italic_slots(kind: FontKind) -> Option<(u16, u16)> {
        match kind {
            FontKind::MonoItalic => Some((MONO_ITALIC, MONO)),
            FontKind::TerminalItalic => Some((TERMINAL_ITALIC, TERMINAL)),
            _ => None,
        }
    }

    /// 按 `kind` 主槽位中的字体填写 ASCII 快速路径；槽位中还没有字体时什么也不做。
    ///
    /// 斜体槽位确定没有可用的字体（`Missing`）时，注释里的 ASCII 字符本来就落到正体上（绘制时
    /// 再斜切），按正体填写，同样走快速路径；斜体还没加载（`Pending`）时不填，以免先把正体占上。
    fn fill_ascii(&mut self, kind: FontKind) {
        let primary = self.primary(kind);
        let slot = match (kind, &self.slots[primary as usize]) {
            (FontKind::MonoItalic, Slot::Missing) => MONO,
            (FontKind::TerminalItalic, Slot::Missing) => TERMINAL,
            (FontKind::Math, Slot::Missing) => UI,
            _ => primary,
        };
        let Some(Slot::Ready(face, _)) = self.slots.get(slot as usize) else {
            return;
        };

        for (c, entry) in self.ascii[kind as usize].iter_mut().enumerate() {
            let glyph = face.glyph(char::from(c as u8));
            *entry = (glyph != 0).then_some((slot, glyph));
        }
    }

    /// 返回字体种类 `kind` 对应的主槽位。
    pub(crate) fn primary(&self, kind: FontKind) -> u16 {
        match self.effective(kind) {
            FontKind::Mono => MONO,
            FontKind::Ui => self.ui_latin.unwrap_or(UI),
            FontKind::Body if self.face(BODY).is_none() => UI,
            FontKind::Body => BODY,
            FontKind::Heading => HEADING,
            FontKind::BodyEmphasis => EMPHASIS,
            FontKind::MonoItalic => MONO_ITALIC,
            FontKind::Math => MATH,
            FontKind::Terminal => TERMINAL,
            FontKind::TerminalItalic => TERMINAL_ITALIC,
        }
    }

    /// 字体种类 `kind` 的主字体；数学字体没有时是界面字体。
    pub(crate) fn primary_face(&self, kind: FontKind) -> Option<&Face> {
        self.face(self.primary(kind)).or_else(|| match kind {
            FontKind::Heading | FontKind::BodyEmphasis => self.primary_face(FontKind::Body),
            FontKind::Body => self.face(UI),
            _ => self.face(UI),
        })
    }

    /// 首次用到斜体种类 `kind` 时映射它的斜体字体。
    ///
    /// 斜体的字宽与正体不同时不使用斜体（字符必须落在等宽的格子里），改为把正体斜切代替。
    fn load_italic(&mut self, kind: FontKind) {
        let Some((italic, upright)) = Self::italic_slots(kind) else {
            return;
        };
        if !matches!(self.slots[italic as usize], Slot::Pending(_)) {
            return;
        }
        self.ensure_loaded(italic);

        let width = |face: &Face| face.advance(face.glyph('0'), 1.0);
        if let (Some(regular), Some(slanted)) = (self.face(upright), self.face(italic))
            && (width(regular) - width(slanted)).abs() > 0.005
        {
            self.slots[italic as usize] = Slot::Missing;
        }
        self.fill_ascii(kind);
    }

    /// 返回槽位 `slot` 中已映射的字体；尚未映射或不存在时返回 `None`。
    pub(crate) fn face(&self, slot: u16) -> Option<&Face> {
        match self.slots.get(slot as usize) {
            Some(Slot::Ready(face, _)) => Some(face),
            _ => None,
        }
    }

    /// Returns whether the loaded font in `slot` exposes `calt`, `liga`, or `clig` in `GSUB`.
    #[inline]
    pub(crate) fn slot_has_ligatures(&self, slot: u16) -> bool {
        self.face(slot).is_some_and(Face::has_ligatures)
    }

    /// 槽位 `slot` 是否是彩色 emoji 字体的槽位。
    pub(crate) fn is_emoji_slot(&self, slot: u16) -> bool {
        self.emoji == Some(slot)
    }

    /// 返回比例字体 `kind` 下回退槽位 `slot` 的保守视觉大小对齐系数（基于 `cap_height`，
    /// 0.96–1.04 死区内保持 1.0，其余夹紧到 0.85–1.15 并按 1/128 量化）。
    pub(crate) fn slot_scale(&mut self, kind: FontKind, slot: u16) -> f32 {
        if matches!(
            kind,
            FontKind::Mono
                | FontKind::MonoItalic
                | FontKind::Terminal
                | FontKind::TerminalItalic
                | FontKind::Math
        ) || self.is_emoji_slot(slot)
        {
            return 1.0;
        }
        let eff = self.effective(kind);
        if slot == self.primary(eff) {
            return 1.0;
        }
        if let Some(&cached) = self.slot_scales.get(&(eff, slot)) {
            return cached;
        }
        let scale = match (
            self.primary_face(eff).and_then(Face::cap_height_em),
            self.face(slot).and_then(Face::cap_height_em),
        ) {
            (Some(p), Some(s)) if s > 0.0 => {
                let raw = p / s;
                if (0.96..=1.04).contains(&raw) {
                    1.0
                } else {
                    let clamped = raw.clamp(0.85, 1.15);
                    (clamped * 128.0).round() / 128.0
                }
            }
            _ => 1.0,
        };
        self.slot_scales.insert((eff, slot), scale);
        scale
    }

    /// 槽位 `slot` 本身是否为真斜体字体（O(1) 数组读取）。
    #[inline]
    pub(crate) fn is_italic_slot(&self, slot: u16) -> bool {
        self.is_italic_slot
            .get(slot as usize)
            .copied()
            .unwrap_or(false)
    }

    /// 返回彩色 emoji 字体的槽位和字体，必要时才映射文件；系统中没有时返回 `None`。
    pub(crate) fn emoji_face(&mut self) -> Option<(u16, &Face)> {
        let slot = self.emoji?;
        self.ensure_loaded(slot);
        Some((slot, self.face(slot)?))
    }

    /// 返回能显示字符 `c` 的（槽位，字形 id）。
    ///
    /// 依次尝试 `kind` 对应的主字体、另一种主字体和各后备字体，必要时才映射文件。所有字体都没有
    /// 该字符时返回（主槽位，0），即该字体的 `.notdef` 字形。
    pub(crate) fn resolve(&mut self, kind: FontKind, c: char) -> (u16, u16) {
        let kind = match kind {
            FontKind::Mono | FontKind::Ui => kind,
            _ => {
                self.prepare(kind);
                let kind = self.effective(kind);
                if kind.italic() {
                    self.load_italic(kind);
                }
                kind
            }
        };

        if (c as u32) < 128
            && let Some(hit) = self.ascii[kind as usize][c as usize]
        {
            return hit;
        }

        let key = resolved_key(kind, c);
        if let Some(&hit) = self.resolved.get(&key) {
            return hit;
        }

        let primary = self.primary(kind);

        // 先找主字体及其列表中的字体，再找其他主字体及其列表（斜体没有的字符用正体，终端字体
        // 没有的用等宽字体，正文没有的用界面字体），最后是后备字体。斜体、终端字体不作为其他字体的后备。
        let [mono, ui, body, terminal, heading, emphasis] = self.listed.clone();
        let [body_cjk, heading_cjk, mono_cjk, ui_cjk] = self.cjk_listed.clone();
        let heading_cjk = if heading_cjk.is_empty() {
            body_cjk.clone()
        } else {
            heading_cjk
        };
        let cjk = is_cjk_script(c);
        let with = |slot: u16, listed: Range<u16>| std::iter::once(slot).chain(listed);
        let with_cjk = |primary_iter: Vec<u16>, cjk_slots: Range<u16>| -> Vec<u16> {
            if cjk {
                cjk_slots.chain(primary_iter).collect()
            } else {
                primary_iter.into_iter().chain(cjk_slots).collect()
            }
        };
        let mono_chain: Vec<u16> = with(MONO, mono).collect();
        let ui_chain: Vec<u16> = with(UI, ui).collect();
        let mut order: Vec<u16> = match kind {
            FontKind::Mono => with_cjk(
                mono_chain.iter().copied().chain(ui_chain).collect(),
                mono_cjk,
            ),
            FontKind::Ui => with_cjk(
                self.ui_latin
                    .into_iter()
                    .chain(ui_chain)
                    .chain(mono_chain)
                    .collect(),
                ui_cjk,
            ),
            FontKind::Body => with_cjk(
                with(BODY, body).chain(ui_chain).chain(mono_chain).collect(),
                body_cjk,
            ),
            FontKind::Heading => with_cjk(
                with(HEADING, heading)
                    .chain(with(BODY, body))
                    .chain(ui_chain)
                    .chain(mono_chain)
                    .collect(),
                heading_cjk,
            ),
            FontKind::BodyEmphasis => with(EMPHASIS, emphasis)
                .chain(with(BODY, body))
                .chain(body_cjk)
                .chain(ui_chain)
                .chain(mono_chain)
                .collect(),
            FontKind::MonoItalic => with_cjk(
                [MONO_ITALIC]
                    .into_iter()
                    .chain(mono_chain)
                    .chain(ui_chain)
                    .collect(),
                mono_cjk,
            ),
            FontKind::Math => [MATH]
                .into_iter()
                .chain(ui_chain)
                .chain(mono_chain)
                .collect(),
            FontKind::Terminal => with(TERMINAL, terminal)
                .chain(mono_chain)
                .chain(ui_chain)
                .collect(),
            FontKind::TerminalItalic => [TERMINAL_ITALIC]
                .into_iter()
                .chain(with(TERMINAL, terminal))
                .chain(mono_chain)
                .chain(ui_chain)
                .collect(),
        };
        order.extend(self.fallbacks.clone());
        // 默认按 emoji 显示的字符优先使用彩色 emoji 字体：顺序在前的符号字体、
        // 中文字体和主字体常带有同一字符的单色字形。
        if plinth_emoji::presentation(c)
            && let Some(slot) = self.emoji
        {
            order.insert(0, slot);
        }

        let mut result = (primary, 0);
        // 缓存项数随出现过的字符数增长（例如打开一个几乎每个字符都不同的文件），满了就整体清空；
        // 之后重新解析只需再查几次字体的字符映射表。
        if self.resolved.len() >= RESOLVED_ENTRIES {
            self.resolved = FastMap::default();
        }

        for slot in order {
            self.ensure_loaded(slot);

            if let Some(face) = self.face(slot) {
                let glyph = face.glyph(c);

                if glyph != 0 {
                    result = (slot, glyph);
                    break;
                }
            }
        }

        if result.1 == 0
            && !c.is_control()
            && let Some(found) = self.system_fallback(c)
        {
            result = found;
        }

        self.resolved.insert(key, result);
        result
    }

    fn system_fallback(&mut self, c: char) -> Option<(u16, u16)> {
        #[cfg(target_os = "macos")]
        return self.system_fallback_with(c, |ch| super::font_path::fallback_for(ch).into_iter());
        #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
        return self.system_fallback_with(c, |ch| {
            super::fontconfig::for_char("sans-serif", ch).into_iter()
        });
        #[cfg(any(windows, target_arch = "wasm32"))]
        return self.system_fallback_with(c, |_| std::iter::empty::<FontFile>());
    }

    fn system_fallback_with<I: IntoIterator<Item = FontFile>>(
        &mut self,
        c: char,
        query: impl FnOnce(char) -> I,
    ) -> Option<(u16, u16)> {
        for &slot in &self.system_fallbacks {
            if let Some(face) = self.face(slot) {
                let id = face.glyph(c);
                if id != 0 {
                    return Some((slot, id));
                }
            }
        }
        let cp = c as u32;
        let block = cp >> 8;
        if self.fallback_misses.contains(&cp)
            || self.fallback_miss_blocks.get(&block).copied().unwrap_or(0)
                >= FALLBACK_BLOCK_MISS_LIMIT
        {
            return None;
        }
        let slot = u16::try_from(self.slots.len()).ok()?;
        for file in query(c) {
            if self.fallback_loaded_files.contains(&file)
                || self.fallback_unopenable_files.contains(&file)
            {
                continue;
            }
            let Some(face) = Face::open_at(&file, self.shift) else {
                if self.fallback_unopenable_files.len() < FALLBACK_UNOPENABLE_ENTRIES {
                    self.fallback_unopenable_files.insert(file);
                }
                continue;
            };
            let id = face.glyph(c);
            if id != 0 {
                self.slots.push(Slot::Ready(face, Some(file.clone())));
                self.bold_of.push(BoldSlot::Pending);
                self.is_italic_slot.push(false);
                self.system_fallbacks.push(slot);
                self.fallback_loaded_files.insert(file);
                return Some((slot, id));
            }
        }
        if self.fallback_misses.len() < FALLBACK_MISS_ENTRIES {
            self.fallback_misses.insert(cp);
        }
        let misses = self.fallback_miss_blocks.entry(block).or_insert(0);
        *misses = misses.saturating_add(1);
        None
    }

    /// 返回粗体字符 `c` 对应的（槽位，字形 id，是否需要模拟加粗）。
    ///
    /// 优先为常规命中的槽位按需加载真粗体（可变字体 `wght` 轴、同族粗体文件或系统粗体命名实例）；
    /// 当真粗体不可用或缺少该字符时，回退到常规槽位并置 `faux_bold = true`。
    pub(crate) fn resolve_bold(&mut self, kind: FontKind, c: char) -> (u16, u16, bool) {
        let kind = self.effective(kind);
        if (c as u32) < 128
            && let Some(hit) = self.ascii_bold[kind as usize][c as usize]
        {
            return hit;
        }
        let key = resolved_key(kind, c);
        if let Some(&hit) = self.resolved_bold.get(&key) {
            return hit;
        }
        let (slot, glyph) = self.resolve(kind, c);
        let result = if glyph == 0 || self.is_emoji_slot(slot) {
            (slot, glyph, false)
        } else if let Some(bold_slot) = self.ensure_bold_slot(slot)
            && let Some(face) = self.face(bold_slot)
            && let bold_glyph = face.glyph(c)
            && bold_glyph != 0
        {
            (bold_slot, bold_glyph, false)
        } else {
            (slot, glyph, true)
        };
        if (c as u32) < 128 {
            self.ascii_bold[kind as usize][c as usize] = Some(result);
        } else {
            if self.resolved_bold.len() >= RESOLVED_ENTRIES {
                self.resolved_bold = FastMap::default();
            }
            self.resolved_bold.insert(key, result);
        }
        result
    }

    /// 统一解析任意样式（正体、粗体、斜体、粗斜体及显式字重）对应的 `(槽位, 字形 id, faux_bold)`。
    ///
    /// 非斜体直接走既有快速路径；请求斜体时按槽位懒加载真斜体（可变字体 `ital`/`slnt` 轴、
    /// 同族斜体/粗斜体文件或系统字族查询），缺字或无真斜体时平滑回退到正体斜切。
    pub(crate) fn resolve_styled(
        &mut self,
        kind: FontKind,
        faux: crate::Faux,
        c: char,
    ) -> (u16, u16, bool) {
        if !faux.italic {
            return if let Some(weight) = faux.weight {
                let (slot, glyph) = self.resolve_weight(kind, c, weight);
                (slot, glyph, false)
            } else if faux.bold {
                self.resolve_bold(kind, c)
            } else {
                let (slot, glyph) = self.resolve(kind, c);
                (slot, glyph, false)
            };
        }
        let eff = self.effective(kind);
        let cache_key = (eff, faux, c);
        if let Some(&hit) = self.resolved_styled.get(&cache_key) {
            return hit;
        }
        let (slot, glyph) = self.resolve(eff, c);
        let result = if glyph == 0 || self.is_emoji_slot(slot) {
            (slot, glyph, false)
        } else if let Some((italic_slot, faux_bold)) =
            self.ensure_italic_slot(slot, faux.bold, faux.weight)
            && let Some(face) = self.face(italic_slot)
            && let id = face.glyph(c)
            && id != 0
        {
            (italic_slot, id, faux_bold)
        } else if let Some(weight) = faux.weight {
            let (ws, wg) = self.resolve_weight(eff, c, weight);
            (ws, wg, false)
        } else if faux.bold {
            self.resolve_bold(eff, c)
        } else {
            (slot, glyph, false)
        };
        if self.resolved_styled.len() >= RESOLVED_ENTRIES {
            self.resolved_styled = FastMap::default();
        }
        self.resolved_styled.insert(cache_key, result);
        result
    }

    /// 按需为槽位 `slot` 加载真斜体（或粗斜体）槽位；结果按 `(slot, bold, weight)` 缓存。
    fn ensure_italic_slot(
        &mut self,
        slot: u16,
        bold: bool,
        target_weight: Option<u16>,
    ) -> Option<(u16, bool)> {
        if self.is_italic_slot(slot) {
            if !bold && target_weight.is_none() {
                return Some((slot, false));
            }
            if bold
                && target_weight.is_none()
                && let Some(bold_slot) = self.ensure_bold_slot(slot)
            {
                return Some((bold_slot, false));
            }
            return Some((slot, bold));
        }
        let key = (slot, bold, target_weight);
        if let Some(&cached) = self.italic_of.get(&key) {
            return cached;
        }
        let opened = self.open_italic_for_slot(slot, bold, target_weight);
        let result = opened.and_then(|(face, faux_bold)| {
            let new_slot = u16::try_from(self.slots.len())
                .ok()
                .filter(|&s| s < u16::MAX)?;
            self.slots.push(Slot::Ready(face, None));
            self.bold_of.push(BoldSlot::Unavailable);
            self.is_italic_slot.push(true);
            Some((new_slot, faux_bold))
        });
        self.italic_of.insert(key, result);
        result
    }

    fn open_italic_for_slot(
        &self,
        slot: u16,
        bold: bool,
        target_weight: Option<u16>,
    ) -> Option<(Face, bool)> {
        let Slot::Ready(base_face, Some(file)) = self.slots.get(slot as usize)? else {
            return None;
        };
        // 1. 优先尝试可变字体自身的 `ital` / `slnt` 轴（保留字重与 `opsz` 能力）。
        if let Some(found) = Face::open_italic_variable(file, self.shift, bold, target_weight) {
            return Some(found);
        }
        // 2. 按文件名/PostScript 候选或系统字族查询独立斜体/粗斜体字面。
        // 优先尝试同目录/同集合本地候选，避免 macOS 内部 `.SF NS` 等点前缀字体名触发 CoreText 警告。
        let want_bold = bold || target_weight.is_some_and(|w| w >= 600);
        let candidates = italic_candidates_for(file, base_face, want_bold);
        let open_candidate = |cand: &FontFile, matched_bold: bool| -> Option<(Face, bool)> {
            if let Some(w) = target_weight {
                if matched_bold {
                    Face::open_at(cand, self.shift).map(|f| (f, false))
                } else {
                    let shift = w.clamp(WEIGHT_MIN, WEIGHT_MAX) as i16 - REGULAR as i16;
                    Face::open_at(cand, shift).map(|f| (f, false))
                }
            } else if bold && !matched_bold {
                Face::open_bold(cand, self.shift)
                    .map(|f| (f, false))
                    .or_else(|| Face::open_at(cand, self.shift).map(|f| (f, true)))
            } else {
                Face::open_at(cand, self.shift).map(|f| (f, false))
            }
        };
        for cand in &candidates {
            let is_bold_name = cand
                .postscript
                .as_deref()
                .is_some_and(|ps| ps.contains("Bold"))
                || cand
                    .path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.contains("Bold"));
            if let Some(opened) = open_candidate(cand, is_bold_name) {
                return Some(opened);
            }
        }
        let family_name = name(base_face.font(), NameId::TYPOGRAPHIC_FAMILY_NAME)
            .or_else(|| name(base_face.font(), NameId::FAMILY_NAME));
        if let Some(family) = family_name.as_deref()
            && !family.starts_with('.')
            && let Some(found) = crate::text::font_path::resolve_face(family, want_bold, true)
            && found.italic
            && let Some(opened) = open_candidate(&found.file, found.bold)
        {
            return Some(opened);
        }
        None
    }

    /// 按需为常规槽位 `slot` 加载对应的真粗体槽位；不存在或无法加载时记住 `Unavailable`。
    fn ensure_bold_slot(&mut self, slot: u16) -> Option<u16> {
        let idx = slot as usize;
        match *self.bold_of.get(idx)? {
            BoldSlot::Ready(bold) => return Some(bold),
            BoldSlot::Unavailable => return None,
            BoldSlot::Pending => {}
        }
        let file = match self.slots.get(idx) {
            Some(Slot::Ready(_, Some(file))) => file.clone(),
            _ => {
                self.bold_of[idx] = BoldSlot::Unavailable;
                return None;
            }
        };
        if self.slots.len() >= u16::MAX as usize {
            self.bold_of[idx] = BoldSlot::Unavailable;
            return None;
        }
        match Face::open_bold(&file, self.shift) {
            Some(face) => {
                let bold_slot = self.slots.len() as u16;
                self.slots.push(Slot::Ready(face, None));
                self.bold_of.push(BoldSlot::Unavailable);
                self.is_italic_slot.push(self.is_italic_slot(slot));
                self.bold_of[idx] = BoldSlot::Ready(bold_slot);
                Some(bold_slot)
            }
            None => {
                self.bold_of[idx] = BoldSlot::Unavailable;
                None
            }
        }
    }

    pub(crate) fn prepare(&mut self, kind: FontKind) {
        if matches!(kind, FontKind::Heading | FontKind::BodyEmphasis) {
            self.ensure_loaded(self.primary(kind));
        }
    }

    pub(crate) fn needs_oblique(&self, kind: FontKind, slot: u16, italic: bool) -> bool {
        if kind == FontKind::BodyEmphasis {
            let dedicated = |s| s == EMPHASIS || self.emphasis_slots.contains(&s);
            !dedicated(slot)
                && !self.is_italic_slot(slot)
                && !self.bold_of.iter().enumerate().any(|(original, bold)| {
                    dedicated(original as u16)
                        && matches!(bold, BoldSlot::Ready(index) if *index == slot)
                })
                && !self
                    .weighted
                    .iter()
                    .any(|(&(original, _), &weighted)| weighted == slot && dedicated(original))
                && !self.is_emoji_slot(slot)
        } else {
            (kind.italic() || italic) && !self.is_italic_slot(slot)
        }
    }

    pub(crate) fn resolve_weight(&mut self, kind: FontKind, c: char, weight: u16) -> (u16, u16) {
        let (slot, glyph) = self.resolve(kind, c);
        if glyph == 0 || self.is_emoji_slot(slot) {
            return (slot, glyph);
        }
        let weighted = if let Some(&cached) = self.weighted.get(&(slot, weight)) {
            cached
        } else {
            let opened = match self.slots.get(slot as usize) {
                Some(Slot::Ready(_, Some(file))) if self.slots.len() < u16::MAX as usize => {
                    Face::open_at(
                        file,
                        weight.clamp(WEIGHT_MIN, WEIGHT_MAX) as i16 - REGULAR as i16,
                    )
                }
                _ => None,
            };
            let index = opened.map_or(slot, |face| {
                let index = self.slots.len() as u16;
                self.slots.push(Slot::Ready(face, None));
                self.bold_of.push(BoldSlot::Unavailable);
                self.is_italic_slot.push(self.is_italic_slot(slot));
                index
            });
            self.weighted.insert((slot, weight), index);
            index
        };
        // 同一字族不同字重可能使用独立字面，字形编号并不通用。
        if weighted != slot
            && let Some(face) = self.face(weighted)
            && let id = face.glyph(c)
            && id != 0
        {
            return (weighted, id);
        }
        (slot, glyph)
    }

    /// 判断当前生效的正文字体（`BODY`，未设置时退回 `UI`）是否原生支持偏细字重（`<= 350`）。
    pub(crate) fn body_supports_light(&mut self) -> bool {
        self.ensure_loaded(BODY);
        let slot = if matches!(self.slots.get(BODY as usize), Some(Slot::Ready(..))) {
            BODY
        } else {
            self.ensure_loaded(UI);
            UI
        };
        match self.slots.get(slot as usize) {
            Some(Slot::Ready(face, file)) => face.supports_light(file.as_ref()),
            _ => false,
        }
    }

    /// 槽位 `slot` 仍是 `Pending` 时，尝试映射其候选文件，并把槽位更新为 `Ready` 或 `Missing`。
    fn ensure_loaded(&mut self, slot: u16) {
        let Some(entry) = self.slots.get_mut(slot as usize) else {
            return;
        };

        if let Slot::Pending(choices) = entry {
            *entry = match choices.open(self.shift) {
                Some((face, file)) => Slot::Ready(face, Some(file)),
                None => Slot::Missing,
            };
        }
    }
}

fn pending_font(files: &[FontFile]) -> Slot {
    if files.is_empty() {
        Slot::Missing
    } else {
        Slot::Pending(Choices::files(files.to_vec()))
    }
}

/// 返回用户配置的字体列表解析出的候选，按列表的顺序；解析不出来的字体略去，超过
/// [`LISTED_FONTS`] 个的部分不用。都解析不出来时为空列表，调用方会按平台默认字体处理。
fn resolve_list(specs: &[FontSpec]) -> Vec<FontFile> {
    let mut files: Vec<FontFile> = Vec::new();
    for file in specs
        .iter()
        .take(LISTED_FONTS)
        .filter_map(FontSpec::resolve)
    {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}
/// 返回 `files` 中第一个能打开的字体及其文件；都打不开时返回 `None`。
fn first_opened(files: &[FontFile], shift: i16) -> Option<(Face, FontFile)> {
    files
        .iter()
        .find_map(|file| Face::open_at(file, shift).map(|face| (face, file.clone())))
}

/// 返回等宽字体 `file`（已打开为 `face`）的斜体候选，按优先级排列。
///
/// 先在同一目录下按常见的命名找文件，只做几次 `stat`：`X-Regular.ttf` → `X-Italic.ttf`，
/// `X[wght].ttf` → `X-Italic[wght].ttf`，`consola.ttf` → `consolai.ttf`，`.ttc` 集合中
/// `Menlo-Regular` → `Menlo-Italic`。都没有时才按字族名向系统查询（macOS 上一次约几毫秒）。
fn italic_candidates(file: &FontFile, face: &Face) -> Vec<FontFile> {
    italic_candidates_for(file, face, false)
}

fn italic_candidates_for(file: &FontFile, face: &Face, bold: bool) -> Vec<FontFile> {
    if file.path.to_str() == Some("web-font://mono") {
        return vec![FontFile::first("web-font://mono-italic")];
    }
    if file.path.to_str() == Some("web-font://ui") {
        return vec![FontFile::first("web-font://ui-italic")];
    }
    let mut out = Vec::new();
    let path = &file.path;
    let (Some(stem), Some(ext)) = (
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|s| s.to_str()),
    ) else {
        return out;
    };

    if ext.eq_ignore_ascii_case("ttc") {
        let postscript = file
            .postscript
            .clone()
            .or_else(|| postscript_name(face.font()));
        if let Some(name) = postscript {
            let base = name.strip_suffix("-Regular").unwrap_or(&name);
            if bold {
                out.push(FontFile {
                    path: path.clone(),
                    postscript: Some(format!("{base}-BoldItalic")),
                    index: None,
                });
            }
            out.push(FontFile {
                path: path.clone(),
                postscript: Some(format!("{base}-Italic")),
                index: None,
            });
        }
    } else {
        let mut names = Vec::new();
        if bold {
            if stem.contains("Regular") {
                names.push(stem.replacen("Regular", "BoldItalic", 1));
                names.push(stem.replacen("Regular", "Bold-Italic", 1));
            }
            for suffix in ["BoldItalic", "-BoldItalic", "-Bold-Italic", "z"] {
                names.push(format!("{stem}{suffix}"));
            }
        }
        if stem.contains("Regular") {
            names.push(stem.replacen("Regular", "Italic", 1));
        }
        if let Some((name, axes)) = stem.split_once('[') {
            names.push(format!("{name}-Italic[{axes}"));
        }
        for suffix in ["Italic", "-Italic", "-Oblique", "i"] {
            names.push(format!("{stem}{suffix}"));
        }
        out.extend(
            names
                .into_iter()
                .map(|name| path.with_file_name(format!("{name}.{ext}")))
                .filter(|p| p.is_file())
                .map(FontFile::first),
        );
    }

    if out.is_empty()
        && let Some(family) = name(face.font(), NameId::FAMILY_NAME)
        && let Some(found) = crate::text::font_path::resolve_face(&family, false, true)
        && found.italic
    {
        out.push(found.file);
    }
    out
}

/// 各字体槽位的候选字体。
struct Candidates {
    /// 等宽字体的候选，按优先级排列。
    mono: Vec<FontFile>,
    /// 界面字体的候选，按优先级排列。
    ui: Vec<FontFile>,
    /// 数学字体的候选，按优先级排列。
    math: Vec<FontFile>,
    /// 每一项是一个后备槽位的候选。
    fallbacks: Vec<Choices>,
    /// 彩色 emoji 字体在 `fallbacks` 中的下标（从 0 起），平台无默认 emoji 字体时为 `None`。
    emoji: Option<usize>,
}

fn resolve_emoji_slot(index: Option<usize>) -> Option<u16> {
    index
        .and_then(|i| u16::try_from(i).ok())
        .and_then(|i| FALLBACK.checked_add(i))
}

/// 一个后备槽位的候选：先按序尝试 fontconfig 的查询结果（有查询时），再按优先级尝试固定的字体
/// 文件。
///
/// 后备槽位在第一次用到时才打开，fontconfig 也在那时查询。
struct Choices {
    /// 交给 fontconfig 的查询，如 `sans-serif:lang=zh-cn`。
    #[cfg_attr(
        any(target_os = "macos", windows, target_arch = "wasm32"),
        allow(dead_code, reason = "called only in Linux desktop builds")
    )]
    query: Option<String>,
    /// 固定的候选字体文件，按优先级排列。
    files: Vec<FontFile>,
    /// 槽位要显示的代表字符；不为 `None` 时选用第一个含有该字符的字体。
    probe: Option<char>,
}

impl Choices {
    /// 只有固定字体文件的候选。
    fn files(files: Vec<FontFile>) -> Choices {
        Choices {
            query: None,
            files,
            probe: None,
        }
    }

    /// 打开第一个含有 [`Self::probe`] 的候选字体及其文件；没有 `probe` 时打开第一个能打开的。
    ///
    /// 都不含 `probe` 时返回第一个能打开的字体，都打不开时返回 `None`。`shift` 是字重的偏移。
    fn open(&self, shift: i16) -> Option<(Face, FontFile)> {
        #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
        let asked = self
            .query
            .as_deref()
            .map_or_else(Vec::new, super::fontconfig::sorted);
        #[cfg(not(all(unix, not(target_os = "macos"), not(target_arch = "wasm32"))))]
        let asked: Vec<FontFile> = Vec::new();
        let mut first = None;
        let faces = asked.iter().chain(&self.files);
        for (face, file) in
            faces.filter_map(|file| Face::open_at(file, shift).map(|f| (f, file.clone())))
        {
            let Some(probe) = self.probe else {
                return Some((face, file));
            };
            if face.glyph(probe) != 0 {
                return Some((face, file));
            }
            first.get_or_insert((face, file));
        }
        first
    }
}

impl Candidates {
    /// 返回各槽位的候选字体：用户配置的字体排在最前面，其后是平台默认字体。
    fn for_platform(mono: &[FontFile], ui: &[FontFile]) -> Candidates {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();

        // `PLINTH_FONT` 环境变量指定的字体排在最前面，其次是用户配置的字体，便于临时试用其他字体。
        let mut mono = mono.to_vec();
        if let Some(font) = std::env::var_os("PLINTH_FONT") {
            mono.insert(0, FontFile::first(font));
        }
        let mut ui_paths = ui.to_vec();

        let user_fonts = |name: &str| -> Vec<FontFile> {
            vec![
                FontFile::first(home.join("Library/Fonts").join(name)),
                FontFile::first(PathBuf::from("/Library/Fonts").join(name)),
            ]
        };
        let paths = |list: &[&str]| -> Vec<FontFile> {
            list.iter().copied().map(FontFile::first).collect()
        };
        if cfg!(target_arch = "wasm32") {
            let paths = |list: &[&str]| -> Vec<FontFile> {
                list.iter().copied().map(FontFile::first).collect()
            };
            mono.extend(paths(&["web-font://mono"]));
            ui_paths.extend(paths(&["web-font://ui"]));
            Candidates {
                mono,
                ui: ui_paths,
                math: paths(&["web-font://math"]),
                fallbacks: vec![Choices::files(paths(&["web-font://cjk"]))],
                emoji: None,
            }
        } else if cfg!(target_os = "macos") {
            mono.extend(user_fonts("JetBrainsMono-Regular.ttf"));
            mono.extend(user_fonts("JetBrainsMono[wght].ttf"));
            mono.extend(paths(&[
                "/System/Library/Fonts/SFNSMono.ttf",
                "/System/Library/Fonts/Menlo.ttc",
                "/System/Library/Fonts/Monaco.ttf",
            ]));

            Candidates {
                mono,
                ui: {
                    ui_paths.extend(paths(&[
                        "/System/Library/Fonts/SFNS.ttf",
                        "/System/Library/Fonts/Helvetica.ttc",
                    ]));
                    ui_paths
                },
                math: paths(&["/System/Library/Fonts/Supplemental/STIXTwoMath.otf"]),
                fallbacks: vec![
                    // 中文先用苹方（系统界面的中文字体）。macOS 15 起它的字形只在 `hvgl` 表中，
                    // 由系统提供轮廓；文件不存在时（更早的系统）用冬青黑体。
                    std::iter::once(FontFile {
                        path: PINGFANG.into(),
                        postscript: Some("PingFangSC-Regular".to_owned()),
                        index: None,
                    })
                    .chain(paths(&[
                        "/System/Library/Fonts/Hiragino Sans GB.ttc",
                        "/System/Library/Fonts/STHeiti Medium.ttc",
                        "/System/Library/Fonts/STHeiti Light.ttc",
                    ]))
                    .collect(),
                    paths(&["/System/Library/Fonts/Menlo.ttc"]),
                    paths(&["/System/Library/Fonts/Apple Symbols.ttf"]),
                    paths(&["/System/Library/Fonts/Apple Color Emoji.ttc"]),
                    paths(&["/System/Library/Fonts/AppleSDGothicNeo.ttc"]),
                ]
                .into_iter()
                .map(Choices::files)
                .collect(),
                emoji: Some(3),
            }
        } else if cfg!(target_os = "windows") {
            let fonts = crate::text::font_path::windows_fonts();
            let system = |list: &[&str]| -> Vec<FontFile> {
                list.iter()
                    .map(|name| FontFile::first(fonts.join(name)))
                    .collect()
            };
            mono.extend(system(&["CascadiaMono.ttf", "consola.ttf"]));

            Candidates {
                mono,
                ui: {
                    ui_paths.extend(system(&["segoeui.ttf"]));
                    ui_paths
                },
                math: vec![FontFile {
                    path: fonts.join("cambria.ttc"),
                    postscript: Some("CambriaMath".to_owned()),
                    index: None,
                }],
                fallbacks: vec![
                    system(&["msyh.ttc", "simsun.ttc"]),
                    system(&["seguisym.ttf"]),
                    system(&["seguiemj.ttf"]),
                    system(&["tahoma.ttf"]),
                    system(&["nirmala.ttf"]),
                    system(&["leelawui.ttf"]),
                    system(&["khmerui.ttf"]),
                    system(&["mmrtext.ttf"]),
                    system(&["ebrima.ttf"]),
                    system(&["malgun.ttf"]),
                ]
                .into_iter()
                .map(Choices::files)
                .collect(),
                emoji: Some(2),
            }
        } else {
            #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
            {
                let language =
                    app_language().map_or_else(String::new, |lang| format!(":lang={lang}"));
                let (asked_mono, asked_ui) = std::thread::scope(|scope| {
                    let ui = scope.spawn(|| {
                        super::fontconfig::best(&format!("sans-serif{language}")).map(|m| m.file)
                    });
                    (
                        super::fontconfig::best(&format!("monospace{language}")).map(|m| m.file),
                        ui.join().ok().flatten(),
                    )
                });
                mono.extend(asked_mono);
                ui_paths.extend(asked_ui);
            }
            mono.extend(paths(&[
                "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
                "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
            ]));
            ui_paths.extend(paths(&[
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            ]));

            Candidates {
                mono,
                ui: ui_paths,
                math: paths(&[
                    "/usr/share/fonts/opentype/stix/STIXTwoMath-Regular.otf",
                    "/usr/share/fonts/opentype/lmodern/latinmodern-math.otf",
                    "/usr/share/fonts/texlive-lm-math/latinmodern-math.otf",
                ]),
                fallbacks: vec![
                    Choices {
                        query: Some(format!("sans-serif:lang={}", cjk_language())),
                        files: paths(&[
                            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
                        ]),
                        probe: Some('中'),
                    },
                    Choices {
                        query: Some("emoji".to_owned()),
                        files: paths(&["/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"]),
                        probe: Some('😀'),
                    },
                ],
                emoji: Some(1),
            }
        }
    }
}

/// 应用指定的、选日韩文字体用的语言；为 `None` 时按系统语言选。见 [`set_cjk_language`]。
static CJK_LANGUAGE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// 缓存 `set_cjk_language` / 系统语言对应的整形语言标签，避免热路径反复加锁与分配字符串。
static CJK_SHAPE_LANG: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// 设置选日韩文字体和 OpenType `locl` 整形用的语言（如 `zh-cn`），使汉字按该地区的字形显示；
/// `None` 表示按系统语言选。
///
/// 应用的界面语言是中文时传入对应的语言，使界面文字与字形一致。只有之后加载的字体（新建
/// 渲染器、[`crate::Renderer::set_fonts`]）按新语言选。返回语言是否改变，改变时调用方应重新
/// 加载字体。Linux 同时用它选择字体文件，全平台在整形阶段都用它驱动 `locl` 特性。
pub fn set_cjk_language(language: Option<&str>) -> bool {
    let mut current = CJK_LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let changed = current.as_deref() != language;
    *current = language.map(str::to_owned);
    if changed {
        let resolved = match language {
            Some(tag) => tag.to_ascii_lowercase().replace('_', "-"),
            None => system_cjk_language(),
        };
        CJK_SHAPE_LANG.store(
            crate::text::shaper::ShapeLang::from_tag(&resolved) as u8,
            std::sync::atomic::Ordering::Release,
        );
    }
    changed
}

/// 返回用于 OpenType `locl` 整形的当前 CJK 语言枚举（零分配，O(1) 原子读）。
pub(crate) fn cjk_shape_lang() -> crate::text::shaper::ShapeLang {
    let raw = CJK_SHAPE_LANG.load(std::sync::atomic::Ordering::Acquire);
    if raw != 0 {
        return crate::text::shaper::ShapeLang::from_raw(raw);
    }
    let resolved = cjk_language();
    let lang = crate::text::shaper::ShapeLang::from_tag(&resolved);
    CJK_SHAPE_LANG.store(lang as u8, std::sync::atomic::Ordering::Release);
    lang
}

/// 返回应用指定的、选日韩文字体用的语言；没有指定时返回 `None`。
fn app_language() -> Option<String> {
    CJK_LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// 返回选日韩文字体用的语言：应用指定了就用它，否则按系统语言（`LC_ALL`、`LC_CTYPE`、
/// `LANG`）选，见 [`cjk_language_of`]。
pub(crate) fn cjk_language() -> String {
    if let Some(language) = app_language() {
        return language;
    }
    system_cjk_language()
}

fn system_cjk_language() -> String {
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    cjk_language_of(&locale)
}

/// 返回选日韩文字体用的语言：系统语言 `locale`（如 `zh_TW.UTF-8`）是中文、日文或韩文时用它
/// （`zh-tw`），汉字按该地区的字形显示；其他语言用简体中文 `zh-cn`。
fn cjk_language_of(locale: &str) -> String {
    let tag = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace('_', "-");
    let language = tag.split('-').next().unwrap_or_default();
    if matches!(language, "ja" | "ko") || (language == "zh" && tag != "zh") {
        tag
    } else {
        "zh-cn".to_owned()
    }
}

#[cfg(test)]
pub(crate) mod tests;
