//! 单个字体文件的加载、选择和可变字体字重调整。
//!
//! 负责按需映射或读取字体文件（[`load`]），在字体集合中按 PostScript 名或集合下标选取
//! 字体或命名实例（[`select`]），以及按字重偏移打开单个 [`Face`]。

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use web_time::SystemTime;

use skrifa::Font;
use skrifa::Tag;
use skrifa::font::InstanceBuilder;
#[cfg(not(target_arch = "wasm32"))]
use skrifa::font::attribute::Style;
use skrifa::raw::types::{F2Dot14, GlyphId, NameId};
use skrifa::raw::{FileRef, TableProvider as _};

use crate::text::font_path::FontFile;
use crate::text::system_outline::{Coverage, GlyphPath, SystemOutlines};

/// 由系统轮廓接口光栅化的结果。
pub(crate) enum SystemFill {
    /// 字体不由系统提供轮廓，调用方应改用 `skrifa` + `zeno`。
    NotSystem,
    /// 系统提供了轮廓，结果为位图（字形为空或无轮廓时为 `None`）。
    Mask(Option<Coverage>),
}

/// 一个已经打开的字体文件实例。
pub(crate) struct Face {
    /// 已应用可变坐标的 `skrifa::Font`，同文件的多个字面共享底层字节。
    font: Font,
    /// 字体文件的共享原始字节（按需供测试或诊断使用）。
    #[cfg_attr(not(test), allow(dead_code, reason = "called only in test builds"))]
    data: Arc<FontData>,
    /// 所选字体在集合中的下标。
    #[cfg_attr(not(test), allow(dead_code, reason = "called only in test builds"))]
    index: u32,
    /// 可变字体的归一化坐标：请求的是命名实例（如 `PingFangSC-Regular`）时取该实例的坐标，
    /// 否则把 `wght` 轴固定为 400 字重，再加上打开时给定的偏移；不是可变字体，或以不固定字重的
    /// 方式打开时为空。
    ///
    /// 系统等宽字体 `SFNSMono.ttf` 的 `wght` 轴默认值约为 295（取自该字体的 `fvar` 表），
    /// 低于常规字重 400，因此需要固定。
    #[cfg_attr(not(test), allow(dead_code, reason = "called only in test builds"))]
    pub(crate) coords: Vec<i16>,
    /// 字形只放在 `hvgl` 表中时，由系统提供轮廓；否则为 `None`，由 `skrifa` 读取。
    system: Option<SystemOutlines>,
    /// 笔画加宽的量与字号之比，补足字体自身达不到的字重。
    pub(crate) embolden: f32,
    /// 可变字体的光学字号（`opsz`）轴范围；系统轮廓字体或不含该轴时为 `None`。
    opsz_range: Option<(f32, f32)>,
    /// Whether the font's `GSUB` table declares any ligature/contextual feature (`calt`/`liga`/`clig`).
    has_ligatures: bool,
    /// 供 `opsz` 重实例化时复用的基础可变轴取值（含命名实例和字重固定/偏移）。
    /// 仅在 `opsz_range.is_some()` 时填充，避免普通字体额外分配。
    base_variations: Vec<(Tag, f32)>,
    /// 按量化后的逻辑光学字号缓存的 `Font` 实例（上限 16 项）。
    opsz_cache: Mutex<Vec<(i16, Font)>>,
}

impl Face {
    /// 返回已配置好坐标的 `skrifa` 字体。
    pub(crate) fn font(&self) -> &Font {
        &self.font
    }

    /// 返回字体是否包含 `calt`、`liga` 或 `clig` 之一。
    #[inline]
    pub(crate) fn has_ligatures(&self) -> bool {
        self.has_ligatures
    }

    /// 返回给定逻辑字号对应的量化光学字号（`opsz`）；不含 `opsz` 轴时立即返回 `0`。
    #[inline]
    pub(crate) fn optical_quantized(&self, logical_size: f32) -> i16 {
        let Some((min, max)) = self.opsz_range else {
            return 0;
        };
        if !logical_size.is_finite() {
            return 0;
        }
        let clamped = logical_size.round().clamp(min, max);
        let value = clamped.round() as i16;
        if value == 0 && max >= 1.0 { 1 } else { value }
    }

    /// 返回应用了光学字号 `optical` 的 `skrifa::Font`；`optical == 0` 时直接克隆默认字面。
    pub(crate) fn font_at_optical(&self, optical: i16) -> Font {
        let Some((min, max)) = self.opsz_range else {
            return self.font.clone();
        };
        if optical == 0 {
            return self.font.clone();
        }
        let target = f32::from(optical).clamp(min, max);
        let mut cache = self
            .opsz_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((_, cached)) = cache.iter().find(|(k, _)| *k == optical) {
            return cached.clone();
        }
        let mut variations = self.base_variations.clone();
        if let Some((_, v)) = variations.iter_mut().find(|(tag, _)| *tag == OPSZ) {
            *v = target;
        } else {
            variations.push((OPSZ, target));
        }
        let built = self
            .font
            .default_instance()
            .instance_builder()
            .variations(variations)
            .build();
        if cache.len() >= 16 {
            cache.remove(0);
        }
        cache.push((optical, built.clone()));
        built
    }

    /// 返回 `c` 在本字面中的字形编号；缺字时返回 0。
    pub(crate) fn glyph(&self, c: char) -> u16 {
        glyph(&self.font, c)
    }

    /// 返回每 em 的字体单位数（至少为 1）。
    pub(crate) fn units_per_em(&self) -> f32 {
        f32::from(self.font.units_per_em().max(1))
    }

    /// 返回字形 `glyph` 在 1 em 单位下的水平墨迹边界 `(ink_left_em, ink_right_em)`（相对原点 `0.0`）。
    ///
    /// 同时覆盖 `skrifa` 字形与 macOS 15+ `hvgl` 系统轮廓字体（如苹方）。
    pub(crate) fn horizontal_ink_em(&self, glyph: u16) -> Option<(f32, f32)> {
        let upem = self.units_per_em();
        if self.system.is_some() {
            let path = self.system_outline(glyph, upem)?;
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            for pt in &path.points {
                if pt.x.is_finite() {
                    min_x = min_x.min(pt.x);
                    max_x = max_x.max(pt.x);
                }
            }
            return (max_x > min_x && min_x.is_finite()).then_some((min_x / upem, max_x / upem));
        }
        let ext = self
            .font
            .glyph_metrics()
            .extents(GlyphId::new(glyph.into()))?;
        (ext.width > 0.0).then_some((ext.x_bearing / upem, (ext.x_bearing + ext.width) / upem))
    }

    /// 返回字形 `glyph` 在 1 em 单位下的纵向墨迹边界 `(top_em, bottom_em)`
    /// （相对基线：`top_em` 向上为正，`bottom_em` 向下为正；空白或无轮廓字形返回 `None`）。
    ///
    /// 同时覆盖 `skrifa` 字形与 macOS 15+ `hvgl` 系统轮廓字体（如苹方）。
    pub(crate) fn vertical_ink_em(&self, glyph: u16) -> Option<(f32, f32)> {
        let upem = self.units_per_em();
        if self.system.is_some() {
            let path = self.system_outline(glyph, upem)?;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for pt in &path.points {
                if pt.y.is_finite() {
                    min_y = min_y.min(pt.y);
                    max_y = max_y.max(pt.y);
                }
            }
            return (max_y > min_y && min_y.is_finite()).then_some((max_y / upem, -min_y / upem));
        }
        let ext = self
            .font
            .glyph_metrics()
            .extents(GlyphId::new(glyph.into()))?;
        // `read_fonts::model::metrics::glyph::GlyphExtents`: `y_bearing` is upward from baseline,
        // `height` is non-negative downward from `y_bearing`.
        (ext.height > 0.0).then_some((ext.y_bearing / upem, (ext.height - ext.y_bearing) / upem))
    }

    /// 返回字体的大写字高（以 1 em 为单位），用于跨字族混排的保守视觉大小对齐。
    ///
    /// 优先实测 `'H'` 字形轮廓高度，而非先信 `OS/2.sCapHeight`：部分中文字体（如苹方）在
    /// 元数据里填写的是汉字字面框高度（`0.86 em`），而实际 `'H'` 高度只有 `0.714 em`（与 SF Pro
    /// 的 `0.705 em` 接近）；先信元数据会把整段中文误缩到 `0.85×`。
    pub(crate) fn cap_height_em(&self) -> Option<f32> {
        let upem = self.units_per_em();
        let h_glyph = self.glyph('H');
        if h_glyph == 0 {
            return None;
        }
        let measured = if self.system.is_some() {
            self.system_outline(h_glyph, upem).and_then(|path| {
                let max_y = path
                    .points
                    .iter()
                    .filter(|p| p.y.is_finite())
                    .map(|p| p.y)
                    .fold(f32::NEG_INFINITY, f32::max);
                max_y.is_finite().then_some(max_y / upem)
            })
        } else {
            self.font
                .glyph_metrics()
                .extents(GlyphId::new(h_glyph.into()))
                .map(|ext| ext.y_bearing / upem)
        };
        if let Some(h) = measured.filter(|&h| h > 0.2 && h < 1.2) {
            return Some(h);
        }
        self.font
            .metrics()
            .cap_height
            .map(|h| h.to_f32() / upem)
            .filter(|&h| h > 0.2 && h < 1.2)
    }

    /// 返回字形 `glyph` 在逻辑像素字号 `size` 下的水平前进宽度。
    pub(crate) fn advance(&self, glyph: u16, size: f32) -> f32 {
        self.font
            .glyph_metrics()
            .h_advance(GlyphId::new(glyph.into()))
            * size
            / self.units_per_em()
    }

    /// 返回字形 `glyph` 在逻辑像素字号 `size` 及光学字号 `optical` 下的水平前进宽度。
    pub(crate) fn advance_at(&self, glyph: u16, size: f32, optical: i16) -> f32 {
        if optical == 0 || self.opsz_range.is_none() {
            return self.advance(glyph, size);
        }
        let font = self.font_at_optical(optical);
        font.glyph_metrics().h_advance(GlyphId::new(glyph.into())) * size
            / f32::from(font.units_per_em().max(1))
    }

    /// 返回底层字体数据及集合下标（仅用于测试）。
    #[cfg(test)]
    pub(super) fn raw_data(&self) -> (&Arc<FontData>, u32) {
        (&self.data, self.index)
    }

    /// 打开 `file` 指定的字体（`.ttc` 集合中按 PostScript 名或下标选取），可变字体不是命名实例时
    /// 把字重固定为 400（见 [`Self::coords`]）。
    ///
    /// 文件无法打开、映射或解析，或字体中没有可绘制的字形数据时返回 `None`。
    pub(crate) fn open(file: &FontFile) -> Option<Face> {
        Self::open_at(file, 0)
    }

    /// 同 [`Self::open`]，字重在字体自身的基础上加 `shift`（正数更粗）。
    ///
    /// 依次采用：沿 `wght` 轴调整、改用同目录中同族的字体（见 `sibling`）、加宽笔画
    /// （[`Self::embolden`]）。笔画只能加宽，调细时达不到的部分不处理。
    pub(crate) fn open_at(file: &FontFile, shift: i16) -> Option<Face> {
        Self::open_as(file, Some(shift))
    }

    /// 同 [`Self::open`]；`pin_weight` 为假时不固定字重，可变字体不是命名实例时坐标为空，由
    /// 调用方按需要的字重另算（SVG 文字的轮廓，见 `outline` 模块）。
    pub(crate) fn open_with(file: &FontFile, pin_weight: bool) -> Option<Face> {
        Self::open_as(file, pin_weight.then_some(0))
    }

    /// 按真粗体打开 `file`（相对常规字重偏移 `base_shift` 增加粗体字重，优先走可变字体 `wght` 轴、
    /// 同族粗体文件或系统轮廓字体的粗体命名实例，如 `PingFangSC-Semibold`）。
    ///
    /// 仅当确实获得明显更重的真实字形（字重增量不少于 [`MIN_BOLD_GAIN`]）时返回 `Some`
    /// （且 `embolden == 0.0`），否则返回 `None` 交由调用方回退到描边模拟粗体。
    pub(crate) fn open_bold(file: &FontFile, base_shift: i16) -> Option<Face> {
        let data = load(&file.path)?;
        let selected = select(&data, file.postscript.as_deref(), file.index)?;
        let font = selected.font;
        let base_shift = f32::from(base_shift);

        // 1. 系统提供轮廓的字体（macOS 15+ `hvgl` 苹方）：在同一文件中查找同字族更粗的命名实例。
        if selected.system {
            let base_weight = selected
                .instance
                .as_ref()
                .map_or(REGULAR, |inst| inst.weight(&font))
                + base_shift;
            let (bold_index, bold_font, bold_ps, coords, gained) = system_bold_instance(
                &data,
                file.postscript.as_deref(),
                &font,
                base_weight,
                BOLD_STEP,
            )?;
            if gained < MIN_BOLD_GAIN {
                return None;
            }
            let system = SystemOutlines::new(&file.path, &bold_ps, &bold_font)?;
            let built_font = instance(&bold_font, &coords);
            let has_ligatures = detect_ligatures(&built_font);
            return Some(Face {
                font: built_font,
                data,
                index: bold_index,
                coords,
                system: Some(system),
                embolden: 0.0,
                opsz_range: None,
                has_ligatures,
                base_variations: Vec::new(),
                opsz_cache: Mutex::new(Vec::new()),
            });
        }

        // 2. 可变字体（`skrifa` 直接读取轮廓，如 `SFNS.ttf` / `Inter[wght]`）：沿 `wght` 轴加粗。
        if let Some((min, max)) = weight_range(&font) {
            let (coords, gained, base_weight) = match selected.instance {
                Some(ref instance) => {
                    let base = (instance.weight(&font) + base_shift).clamp(min, max);
                    let (coords, reached) =
                        instance.shifted(&font, base_shift + BOLD_STEP, (min, max));
                    (coords, reached - base, reached)
                }
                None => {
                    let base = (REGULAR + base_shift).clamp(min, max);
                    let target = (base + BOLD_STEP).clamp(min, max);
                    let coords = coords(font.instance_builder().variations([("wght", target)]));
                    (coords, target - base, target)
                }
            };
            if gained < MIN_BOLD_GAIN {
                return None;
            }
            let (opsz_range, base_variations) =
                opsz_meta(&font, false, || match selected.instance {
                    Some(ref instance) => instance.variations_with_weight(&font, base_weight),
                    None => vec![(WGHT, base_weight)],
                });
            let built_font = instance(&font, &coords);
            let has_ligatures = detect_ligatures(&built_font);
            return Some(Face {
                font: built_font,
                data,
                index: selected.index,
                coords,
                system: None,
                embolden: 0.0,
                opsz_range,
                has_ligatures,
                base_variations,
                opsz_cache: Mutex::new(Vec::new()),
            });
        }

        // 3. 静态字族：在同一目录中查找同族粗体文件（如 `SegoeUI-Bold`、`NotoSansCJK-Bold`）。
        let (sibling_file, reached) = sibling(file, &font, BOLD_STEP)?;
        if reached < MIN_BOLD_GAIN {
            return None;
        }
        let mut face = Self::open_as(&sibling_file, Some(0))?;
        face.embolden = 0.0;
        Some(face)
    }

    /// 尝试沿可变字体自身的 `ital` / `slnt` 轴打开真斜体（或粗斜体），返回 `(face, faux_bold)`。
    ///
    /// 系统轮廓字体（macOS `hvgl` 苹方）和不含斜体/倾斜轴的字体返回 `None`，
    /// 由调用方改用同族斜体文件或系统字族查询。
    pub(crate) fn open_italic_variable(
        file: &FontFile,
        base_shift: i16,
        bold: bool,
        target_weight: Option<u16>,
    ) -> Option<(Face, bool)> {
        let data = load(&file.path)?;
        let selected = select(&data, file.postscript.as_deref(), file.index)?;
        if selected.system {
            return None;
        }
        let font = selected.font;
        let ital_axis = font.axes().get_by_tag(ITAL);
        let slnt_axis = font.axes().get_by_tag(SLNT);
        let (slant_tag, slant_val) = if let Some(axis) = ital_axis
            && axis.max_value() >= 1.0
        {
            (ITAL, 1.0_f32)
        } else if let Some(axis) = slnt_axis
            && axis.max_value() > axis.min_value()
        {
            let (min, max) = (axis.min_value(), axis.max_value());
            let target = if min < 0.0 {
                (-10.0_f32).clamp(min, max)
            } else {
                10.0_f32.clamp(min, max)
            };
            (SLNT, target)
        } else {
            return None;
        };

        let base_weight = match (selected.instance.as_ref(), target_weight) {
            (_, Some(w)) => {
                f32::from(w.clamp(crate::text::font::WEIGHT_MIN, crate::text::font::WEIGHT_MAX))
            }
            (Some(inst), None) => inst.weight(&font) + f32::from(base_shift),
            (None, None) => REGULAR + f32::from(base_shift),
        };
        let wanted_weight = if target_weight.is_some() || !bold {
            base_weight
        } else {
            base_weight + BOLD_STEP
        };

        let mut variations = match selected.instance.as_ref() {
            Some(inst) => inst.variations(&font),
            None => Vec::new(),
        };
        let mut set_var = |tag: Tag, val: f32| {
            if let Some((_, existing)) = variations.iter_mut().find(|(t, _)| *t == tag) {
                *existing = val;
            } else {
                variations.push((tag, val));
            }
        };
        set_var(slant_tag, slant_val);
        let faux_bold = if let Some((min, max)) = weight_range(&font) {
            let clamped = wanted_weight.clamp(min, max);
            set_var(WGHT, clamped);
            bold && target_weight.is_none()
                && (clamped - base_weight.clamp(min, max)) < MIN_BOLD_GAIN
        } else {
            bold && target_weight.is_none()
        };

        let built_coords = coords(
            font.instance_builder()
                .variations(variations.iter().copied()),
        );
        let (opsz_range, base_variations) = opsz_meta(&font, false, || variations);
        let built_font = instance(&font, &built_coords);
        let has_ligatures = detect_ligatures(&built_font);
        let face = Face {
            font: built_font,
            data,
            index: selected.index,
            coords: built_coords,
            system: None,
            embolden: 0.0,
            opsz_range,
            has_ligatures,
            base_variations,
            opsz_cache: Mutex::new(Vec::new()),
        };
        Some((face, faux_bold))
    }

    /// 打开字体；`shift` 为 `None` 时不固定字重，否则是字重的偏移。
    fn open_as(file: &FontFile, shift: Option<i16>) -> Option<Face> {
        let data = load(&file.path)?;
        let selected = select(&data, file.postscript.as_deref(), file.index)?;
        let font = selected.font;
        let wanted = f32::from(shift.unwrap_or(0));
        // 没有字重轴：改用同族中字重更接近的字体。
        if wanted != 0.0
            && !selected.system
            && weight_range(&font).is_none()
            && let Some((sibling, reached)) = sibling(file, &font, wanted)
            && let Some(mut face) = Self::open_as(&sibling, Some(0))
        {
            face.embolden = (wanted - reached).max(0.0) / BOLD_STEP * crate::BOLD_RATIO;
            return Some(face);
        }
        // 系统提供轮廓时，CoreText 字体就是所请求的实例（或默认实例），字宽要与之一致，
        // 不再固定字重，也不沿字重轴调整。
        let axis = weight_range(&font).filter(|_| !selected.system);
        let (coords, reached, base_weight) = match (selected.instance.as_ref(), axis) {
            (Some(instance), Some(axis)) if wanted != 0.0 => {
                let (coords, weight) = instance.shifted(&font, wanted, axis);
                (coords, weight - instance.weight(&font), Some(weight))
            }
            (Some(instance), _) => (instance.coords.clone(), 0.0, None),
            (None, Some((min, max))) if shift.is_some() => {
                let weight = (REGULAR + wanted).clamp(min, max);
                let at = coords(font.instance_builder().variations([("wght", weight)]));
                // 轴的范围不含 400 时，以其中最接近 400 的值为基准。
                (at, weight - REGULAR.clamp(min, max), Some(weight))
            }
            (None, _) => (Vec::new(), 0.0, None),
        };
        let embolden = (wanted - reached).max(0.0) / BOLD_STEP * crate::BOLD_RATIO;
        let system = match selected.system {
            true => {
                let name = file.postscript.clone().or_else(|| postscript_name(&font))?;
                Some(SystemOutlines::new(&file.path, &name, &font)?)
            }
            false => None,
        };
        let (opsz_range, base_variations) = opsz_meta(&font, selected.system, || {
            match (selected.instance.as_ref(), base_weight) {
                (Some(instance), Some(weight)) => instance.variations_with_weight(&font, weight),
                (Some(instance), None) => instance.variations(&font),
                (None, Some(weight)) => vec![(WGHT, weight)],
                (None, None) => Vec::new(),
            }
        });

        let built_font = instance(&font, &coords);
        let has_ligatures = detect_ligatures(&built_font);
        Some(Face {
            font: built_font,
            data,
            index: selected.index,
            coords,
            system,
            embolden,
            opsz_range,
            has_ligatures,
            base_variations,
            opsz_cache: Mutex::new(Vec::new()),
        })
    }

    /// 轮廓能否按字重调整：字体有 `wght`（字重）轴，且轮廓不由系统提供。
    ///
    /// 系统提供的轮廓固定为所请求的实例，不能按字重调整。
    pub(crate) fn has_weight_axis(&self) -> bool {
        self.system.is_none() && weight_axis(&self.font)
    }

    /// 该字面或其同族文件是否原生支持偏细字重（`<= 350`）。
    pub(crate) fn supports_light(&self, file: Option<&FontFile>) -> bool {
        if self.system.is_some() {
            return false;
        }
        weight_range(&self.font).is_some_and(|(min, _)| min <= 350.0)
            || file.is_some_and(|f| sibling(f, &self.font, -50.0).is_some())
    }

    /// 如果本字体由系统提供轮廓，按给定参数光栅化字形；否则返回 [`SystemFill::NotSystem`]。
    pub(crate) fn fill_system(
        &self,
        glyph: u16,
        size_px: f32,
        dx: f32,
        shape: (f32, f32),
        widen: f32,
    ) -> SystemFill {
        match &self.system {
            Some(system) => SystemFill::Mask(system.fill(glyph, size_px, dx, shape, widen)),
            None => SystemFill::NotSystem,
        }
    }

    /// 如果本字体由系统提供轮廓，取出 `glyph` 在 `upem` 单位下的路径；否则返回 `None`。
    pub(crate) fn system_outline(&self, glyph: u16, upem: f32) -> Option<GlyphPath> {
        let system = self.system.as_ref()?;
        let mut path = GlyphPath::default();
        system.outline(glyph, upem, &mut path);
        Some(path)
    }

    /// 如果本字体由系统提供轮廓，返回系统报告的字宽；否则返回 `None`。
    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn system_advance(&self, glyph: u16, em: f32) -> Option<f32> {
        Some(self.system.as_ref()?.advance(glyph, em))
    }
}

/// 返回按归一化坐标 `coords` 实例化的字体。
pub(crate) fn instance(font: &Font, coords: &[i16]) -> Font {
    if coords.iter().all(|&c| c == 0) {
        return font.default_instance();
    }
    let coords = coords.iter().map(|&c| F2Dot14::from_bits(c));
    font.instance_builder().normalized_coords(coords).build()
}

/// 返回 `InstanceBuilder` 构建出的归一化坐标数组。
fn coords(builder: InstanceBuilder) -> Vec<i16> {
    builder
        .build()
        .normalized_coords()
        .iter()
        .map(|c| c.to_bits())
        .collect()
}

/// 打开共享字节 `data` 中下标为 `index` 的字体。
pub(crate) fn open_font(data: &Arc<FontData>, index: u32) -> Option<Font> {
    let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
    Font::new(shared, index)
}

/// 返回 `data` 中包含的字体个数；无法解析为字体或集合时返回 0。
pub(crate) fn font_count(data: &[u8]) -> u32 {
    match FileRef::new(data) {
        Ok(FileRef::Font(_)) => 1,
        Ok(FileRef::Collection(collection)) => collection.len(),
        Err(_) => 0,
    }
}

/// 枚举 `data` 中所有字体及其在集合中的下标。
pub(crate) fn fonts(data: &Arc<FontData>) -> impl Iterator<Item = (u32, Font)> + '_ {
    let count = font_count(data);
    (0..count).filter_map(|index| Some((index, open_font(data, index)?)))
}

/// 返回字符 `c` 在 `font` 中的字形编号；缺失时返回 0。
pub(crate) fn glyph(font: &Font, c: char) -> u16 {
    font.charmap()
        .map_unicode(c)
        .map_or(0, |glyph| glyph.to_u32() as u16)
}

/// 返回 `data` 中下标为 `index` 的字体是否包含 `tag` 表。
pub(super) fn has_table(data: &[u8], index: u32, tag: &[u8; 4]) -> bool {
    skrifa::raw::FontRef::from_index(data, index)
        .is_ok_and(|font| font.table_data(Tag::new(tag)).is_some())
}

/// 返回 `font` 的名字 `id`（优先取英文名，其次第一条记录）。
pub(crate) fn name(font: &Font, id: NameId) -> Option<String> {
    let name = font.names().get(id)?.english_or_first()?;
    Some(name.name().chars().collect())
}

/// 读取字体的本地化字族名（优先中文名称）与可用于检索/解析的别名列表。
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
pub(crate) fn localized_family_names(font: &Font, primary: &str) -> (Option<String>, Vec<String>) {
    let primary_key = super::font_path::normalize(primary);
    let mut localized_zh: Option<String> = None;
    let mut seen_keys = vec![primary_key.clone()];
    let mut aliases = Vec::new();

    let mut push_alias = |candidate: String| {
        let key = super::font_path::normalize(&candidate);
        if key.is_empty() || seen_keys.contains(&key) {
            return;
        }
        seen_keys.push(key);
        aliases.push(candidate);
    };

    for id in [
        NameId::TYPOGRAPHIC_FAMILY_NAME,
        NameId::FAMILY_NAME,
        NameId::POSTSCRIPT_NAME,
    ] {
        let Some(entries) = font.names().get(id) else {
            continue;
        };
        for entry in entries.iter() {
            let text: String = entry.name().chars().collect();
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.starts_with('.') {
                continue;
            }
            let owned = trimmed.to_owned();
            if id != NameId::POSTSCRIPT_NAME
                && super::font_path::normalize(trimmed) != primary_key
                && localized_zh.is_none()
            {
                let is_zh = entry.language().is_some_and(|lang| {
                    lang.chars()
                        .take(2)
                        .collect::<String>()
                        .eq_ignore_ascii_case("zh")
                });
                if is_zh {
                    localized_zh = Some(owned.clone());
                }
            }
            push_alias(owned);
        }
    }

    if let Some(loc) = &localized_zh {
        let loc_key = super::font_path::normalize(loc);
        aliases.retain(|alias| super::font_path::normalize(alias) != loc_key);
    }
    (localized_zh, aliases)
}

/// 返回字体的排版字族名（把同一族各字重归为一族），缺失时退回常规字族名。
pub(crate) fn family(font: &Font) -> Option<String> {
    name(font, NameId::TYPOGRAPHIC_FAMILY_NAME).or_else(|| name(font, NameId::FAMILY_NAME))
}

/// 字体是否有 `wght`（字重）轴。
fn weight_axis(font: &Font) -> bool {
    weight_range(font).is_some()
}

/// 返回 `wght` 轴的最小值和最大值；没有该轴时返回 `None`。
pub(super) fn weight_range(font: &Font) -> Option<(f32, f32)> {
    let axis = font.axes().get_by_tag(WGHT)?;
    Some((axis.min_value(), axis.max_value()))
}

/// 返回 `opsz`（光学字号）轴的最小值和最大值；没有该轴或范围退化时返回 `None`。
fn opsz_range(font: &Font) -> Option<(f32, f32)> {
    let axis = font.axes().get_by_tag(OPSZ)?;
    let (min, max) = (axis.min_value(), axis.max_value());
    (min.is_finite() && max.is_finite() && max > min).then_some((min, max))
}

type OpszMeta = (Option<(f32, f32)>, Vec<(Tag, f32)>);

fn opsz_meta(font: &Font, system: bool, variations: impl FnOnce() -> Vec<(Tag, f32)>) -> OpszMeta {
    if system {
        return (None, Vec::new());
    }
    let Some(range) = opsz_range(font) else {
        return (None, Vec::new());
    };
    (Some(range), variations())
}

/// 在 `file` 所在的目录中找与 `font` 同族、同样式的字体：字重介于自身与「自身加 `shift`」
/// 之间，且最接近后者。返回该字体和实际得到的字重差。
///
/// 只打开文件名前 [`SIBLING_PREFIX`] 个字符与 `file` 相同的字体文件，包括 `file` 自身。
fn sibling(file: &FontFile, font: &Font, shift: f32) -> Option<(FontFile, f32)> {
    let family_name = family(font)?;
    let attributes = font.default_attributes();
    let own = attributes.weight.value();
    let wanted = own + shift;
    if let Some(s) = file.path.to_str() {
        let bold_path = match s {
            "web-font://ui" if shift >= MIN_BOLD_GAIN => Some("web-font://ui-bold"),
            "web-font://mono" if shift >= MIN_BOLD_GAIN => Some("web-font://mono-bold"),
            _ => None,
        };
        if let Some(p) = bold_path
            && web_font_data(Path::new(p)).is_some()
        {
            return Some((FontFile::first(p), 300.0));
        }
    }
    let prefix = name_prefix(&file.path)?;
    let mut best: Option<(FontFile, f32)> = None;
    for entry in std::fs::read_dir(file.path.parent()?).ok()?.flatten() {
        let path = entry.path();
        let is_font = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["ttf", "otf", "ttc", "otc"]
                .iter()
                .any(|known| e.eq_ignore_ascii_case(known))
        });
        if !is_font || name_prefix(&path).as_ref() != Some(&prefix) {
            continue;
        }
        let Some(data) = load(&path) else {
            continue;
        };
        let count = font_count(&data);
        for (index, other) in fonts(&data) {
            let other_attributes = other.default_attributes();
            let weight = other_attributes.weight.value();
            let between = weight != own && weight >= own.min(wanted) && weight <= own.max(wanted);
            let closer = best
                .as_ref()
                .is_none_or(|(_, reached)| (wanted - weight).abs() < (shift - reached).abs());
            if between
                && closer
                && (other_attributes.width, other_attributes.style)
                    == (attributes.width, attributes.style)
                && weight_range(&other).is_none()
                && family(&other).as_deref() == Some(family_name.as_str())
            {
                let found = FontFile {
                    path: path.clone(),
                    postscript: postscript_name(&other),
                    index: (count > 1).then_some(index),
                };
                best = Some((found, weight - own));
            }
        }
    }
    best
}

/// 查找同族字体时比较的文件名前缀的长度（字符）。
const SIBLING_PREFIX: usize = 3;

/// 返回文件名的前 [`SIBLING_PREFIX`] 个字符（小写）；不足该长度时返回 `None`。
fn name_prefix(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let prefix: String = name.chars().take(SIBLING_PREFIX).collect();
    (prefix.chars().count() == SIBLING_PREFIX).then_some(prefix)
}

/// `wght`、`opsz`、`ital`、`slnt` 轴标签。
const WGHT: Tag = Tag::new(b"wght");
const OPSZ: Tag = Tag::new(b"opsz");
const ITAL: Tag = Tag::new(b"ital");
const SLNT: Tag = Tag::new(b"slnt");

/// 常规体的字重。
pub(super) const REGULAR: f32 = 400.0;

/// `BOLD_RATIO` 对应的字重差：常规体 400 到粗体 700。
const BOLD_STEP: f32 = 300.0;

/// 认定找到真实粗体字形的最小字重增量（例如 Regular 400 → Semibold 600 增量为 200）。
const MIN_BOLD_GAIN: f32 = 150.0;

/// 在系统轮廓字体文件 `data`（如 macOS `PingFangUI.ttc`）中查找与当前字族前缀一致的更粗命名实例。
fn system_bold_instance(
    data: &Arc<FontData>,
    postscript: Option<&str>,
    fallback_font: &Font,
    base_weight: f32,
    step: f32,
) -> Option<(u32, Font, String, Vec<i16>, f32)> {
    let ps = postscript
        .map(str::to_owned)
        .or_else(|| postscript_name(fallback_font))?;
    let prefix = ps.split_once('-').map_or(ps.as_str(), |(p, _)| p);
    let wanted = base_weight + step;
    let mut best: Option<(u32, Font, String, Vec<i16>, f32)> = None;
    for (index, font) in fonts(data) {
        let Some(axis) = font.axes().get_by_tag(WGHT) else {
            continue;
        };
        for inst in font.named_instances().iter() {
            let Some(name) = instance_postscript(&font, inst.index()) else {
                continue;
            };
            let inst_prefix = name.split_once('-').map_or(name.as_str(), |(p, _)| p);
            if inst_prefix != prefix {
                continue;
            }
            let Some(weight) = inst.user_coords().nth(axis.index() as usize) else {
                continue;
            };
            let gained = weight - base_weight;
            if gained < MIN_BOLD_GAIN || weight > wanted + 100.0 {
                continue;
            }
            let closer = best.as_ref().is_none_or(|(_, _, _, _, best_gain)| {
                (step - gained).abs() < (step - *best_gain).abs()
            });
            if closer && let Some(found) = Instance::new(&font, inst.index()) {
                best = Some((index, font.clone(), name, found.coords, gained));
            }
        }
    }
    best
}

/// 可变字体的一个命名实例。
pub(crate) struct Instance {
    /// 实例的归一化坐标。
    #[cfg_attr(not(test), allow(dead_code, reason = "called only in test builds"))]
    pub(crate) coords: Vec<i16>,
    /// 实例在各轴上的取值，顺序与字体的轴相同。
    values: Vec<f32>,
}

impl Instance {
    /// 构建 `font` 中第 `index` 个命名实例。
    pub(crate) fn new(font: &Font, index: u32) -> Option<Instance> {
        let named = font.named_instances().get(index)?;
        Some(Instance {
            coords: coords(font.instance_builder().named_instance(index)),
            values: named.user_coords().collect(),
        })
    }

    /// 返回实例的字重；没有 `wght` 轴时为 400。
    fn weight(&self, font: &Font) -> f32 {
        let axis = font.axes().get_by_tag(WGHT);
        axis.and_then(|axis| self.values.get(axis.index() as usize).copied())
            .unwrap_or(REGULAR)
    }

    /// 返回字重加 `shift`（限制在 `range` 之内）后的归一化坐标和字重，其余各轴不变。
    fn shifted(&self, font: &Font, shift: f32, range: (f32, f32)) -> (Vec<i16>, f32) {
        let weight = (self.weight(font) + shift).clamp(range.0, range.1);
        let settings = font.axes().iter().zip(&self.values).map(|(axis, &value)| {
            let value = if axis.tag() == WGHT { weight } else { value };
            (axis.tag(), value)
        });
        (coords(font.instance_builder().variations(settings)), weight)
    }

    /// 返回命名实例各轴的取值列表。
    fn variations(&self, font: &Font) -> Vec<(Tag, f32)> {
        font.axes()
            .iter()
            .zip(&self.values)
            .map(|(axis, &value)| (axis.tag(), value))
            .collect()
    }

    /// 返回将 `wght` 替换为 `weight` 后的各轴取值列表。
    fn variations_with_weight(&self, font: &Font, weight: f32) -> Vec<(Tag, f32)> {
        font.axes()
            .iter()
            .zip(&self.values)
            .map(|(axis, &value)| {
                let value = if axis.tag() == WGHT { weight } else { value };
                (axis.tag(), value)
            })
            .collect()
    }
}

/// 可由 `skrifa` + `zeno` 直接读取绘制的字形表：TrueType 轮廓、CFF 轮廓、彩色位图。
pub(super) const GLYPH_TABLES: [&[u8; 4]; 5] = [b"glyf", b"CFF ", b"CFF2", b"sbix", b"CBDT"];

/// Apple 未公开格式的字形表。
///
/// macOS 15 起系统自带的苹方只有该表，轮廓由系统提供（见 `SystemOutlines`）。
const SYSTEM_GLYPH_TABLE: &[u8; 4] = b"hvgl";

/// 从字体文件中选出的字体。
pub(crate) struct Selected {
    /// 所选字体在文件中的下标。
    pub index: u32,
    /// 选中的字体。
    pub font: Font,
    /// 请求的 PostScript 名是可变字体的命名实例时为该实例；否则为 `None`。
    pub instance: Option<Instance>,
    /// 字形只放在 `SYSTEM_GLYPH_TABLE`（`hvgl` 表）中，轮廓要由系统提供。
    pub system: bool,
}

/// 返回字体文件数据 `data` 中 PostScript 名为 `postscript`（或集合下标 `index`）的字体。
///
/// 名字先与各字体自身的 PostScript 名比对，再与可变字体的命名实例比对；找不到时按 `index`，
/// 再否则取第一个字体。数据无法解析或选中的字体没有可绘制的字形时返回 `None`。
pub(crate) fn select(
    data: &Arc<FontData>,
    postscript: Option<&str>,
    index: Option<u32>,
) -> Option<Selected> {
    let (index, font, instance) = match postscript.and_then(|ps| find(data, ps)) {
        Some(found) => found,
        None => match index.and_then(|idx| Some((idx, open_font(data, idx)?))) {
            Some((idx, font)) => (idx, font, None),
            None => (0, open_font(data, 0)?, None),
        },
    };
    let has = |tag: &[u8; 4]| has_table(data, index, tag);
    let system = if GLYPH_TABLES.iter().any(|tag| has(tag)) {
        false
    } else if cfg!(target_os = "macos") && has(SYSTEM_GLYPH_TABLE) {
        true
    } else {
        return None;
    };
    Some(Selected {
        index,
        font,
        instance,
        system,
    })
}

/// 在字体文件数据 `data` 中查找 PostScript 名为 `postscript` 的字体，返回下标、字体和命名实例。
fn find(data: &Arc<FontData>, postscript: &str) -> Option<(u32, Font, Option<Instance>)> {
    let named = |font: &Font| postscript_name(font).as_deref() == Some(postscript);
    if let Some((index, font)) = fonts(data).find(|(_, font)| named(font)) {
        return Some((index, font, None));
    }
    fonts(data).find_map(|(index, font)| {
        let named = font
            .named_instances()
            .iter()
            .find(|inst| instance_postscript(&font, inst.index()).as_deref() == Some(postscript))?;
        let instance = Instance::new(&font, named.index())?;
        Some((index, font, Some(instance)))
    })
}

/// 返回可变字体 `font` 中第 `index` 个命名实例的 PostScript 名；没有时返回 `None`。
pub(super) fn instance_postscript(font: &Font, index: u32) -> Option<String> {
    font.named_instances()
        .get(index)?
        .postscript_name()
        .and_then(|id| name(font, id))
}

/// 返回字体自身的 PostScript 名；字体中没有该名字时返回 `None`。
pub(crate) fn postscript_name(font: &Font) -> Option<String> {
    name(font, NameId::POSTSCRIPT_NAME)
}

/// 返回 `file` 所指字面实际是否为粗体、斜体；打不开时返回 `None`。
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "called only on non-macOS platforms")
)]
pub(crate) fn actual_style(file: &FontFile) -> Option<(bool, bool)> {
    let data = load(&file.path)?;
    let selected = select(&data, file.postscript.as_deref(), file.index)?;
    let attributes = selected.font.default_attributes();
    let mut bold = attributes.weight.value() >= 600.0;
    let mut italic = attributes.style != Style::Normal;
    if let Some(instance) = &selected.instance {
        for (axis, &value) in selected.font.axes().iter().zip(&instance.values) {
            match axis.tag() {
                WGHT => bold = value >= 600.0,
                ITAL | SLNT => italic = value != 0.0,
                _ => {}
            }
        }
    }
    Some((bold, italic))
}

/// 浏览器（`wasm32`）环境中预注册的字体槽位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WebFontRole {
    /// 界面及正文常规字体。
    Ui,
    /// 界面及正文粗体。
    UiBold,
    /// 界面及正文斜体。
    UiItalic,
    /// 等宽常规字体。
    Mono,
    /// 等宽粗体。
    MonoBold,
    /// 等宽斜体。
    MonoItalic,
    /// 中日韩后备字体。
    FallbackCjk,
    /// 数学公式字体。
    Math,
}

impl WebFontRole {
    pub(crate) const fn virtual_path(self) -> &'static str {
        match self {
            WebFontRole::Ui => "web-font://ui",
            WebFontRole::UiBold => "web-font://ui-bold",
            WebFontRole::UiItalic => "web-font://ui-italic",
            WebFontRole::Mono => "web-font://mono",
            WebFontRole::MonoBold => "web-font://mono-bold",
            WebFontRole::MonoItalic => "web-font://mono-italic",
            WebFontRole::FallbackCjk => "web-font://cjk",
            WebFontRole::Math => "web-font://math",
        }
    }
}

struct WebFamilyEntry {
    name: String,
    path: String,
    monospace: bool,
    serif: bool,
    cjk: bool,
}

static WEB_FONTS: OnceLock<Mutex<BTreeMap<String, Arc<FontData>>>> = OnceLock::new();
static WEB_FAMILIES: OnceLock<Mutex<Vec<WebFamilyEntry>>> = OnceLock::new();

/// 向渲染器注册一份已加载到内存中的 Web 字体字节，供虚拟路径 `web-font://*` 使用。
pub fn register_web_font(role: WebFontRole, bytes: Vec<u8>) {
    let map = WEB_FONTS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut guard = map.lock().unwrap_or_else(PoisonError::into_inner);
    guard.insert(
        role.virtual_path().to_owned(),
        Arc::new(FontData::Owned(bytes)),
    );
}

/// 动态注册的 Web 字族样式标记。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WebFamilyFlags {
    /// 是否为等宽字体。
    pub monospace: bool,
    /// 是否为衬线字体。
    pub serif: bool,
    /// 是否包含中日韩字形。
    pub cjk: bool,
}

/// 向渲染器动态注册一份按字族名引用的 Web 字体字节，并刷新已安装字族索引。
///
/// # Errors
///
/// 当字族名为空、字体数据为空或无法被字体解析器识别时返回错误说明。
pub fn register_web_family(
    family: &str,
    bytes: Vec<u8>,
    flags: WebFamilyFlags,
) -> Result<(), String> {
    let WebFamilyFlags {
        monospace,
        serif,
        cjk,
    } = flags;
    let name = family.trim();
    if name.is_empty() {
        return Err("empty font family name".to_owned());
    }
    if bytes.is_empty() {
        return Err("empty font buffer".to_owned());
    }
    let data = Arc::new(FontData::Owned(bytes));
    if select(&data, None, None).is_none() {
        return Err("unsupported font file".to_owned());
    }
    let norm = super::font_path::normalize(name);
    let path = format!("web-font://family/{norm}");
    {
        let map = WEB_FONTS.get_or_init(|| Mutex::new(BTreeMap::new()));
        let mut guard = map.lock().unwrap_or_else(PoisonError::into_inner);
        guard.insert(path.clone(), data);
    }
    {
        let families = WEB_FAMILIES.get_or_init(|| Mutex::new(Vec::new()));
        let mut guard = families.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = guard
            .iter_mut()
            .find(|entry| super::font_path::normalize(&entry.name) == norm)
        {
            existing.name = name.to_owned();
            existing.path = path;
            existing.monospace = monospace;
            existing.serif = serif;
            existing.cjk = cjk;
        } else {
            guard.push(WebFamilyEntry {
                name: name.to_owned(),
                path,
                monospace,
                serif,
                cjk,
            });
        }
    }
    let _ = super::font_list::refresh_installed_fonts();
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn web_families() -> Vec<(String, String, bool, bool, bool)> {
    let Some(families) = WEB_FAMILIES.get() else {
        return Vec::new();
    };
    let guard = families.lock().unwrap_or_else(PoisonError::into_inner);
    guard
        .iter()
        .map(|e| (e.name.clone(), e.path.clone(), e.monospace, e.serif, e.cjk))
        .collect()
}

pub(crate) fn web_font_data(path: &Path) -> Option<Arc<FontData>> {
    let key = path.to_str()?;
    if !key.starts_with("web-font://") {
        return None;
    }
    let map = WEB_FONTS.get()?;
    let guard = map.lock().unwrap_or_else(PoisonError::into_inner);
    guard.get(key).cloned()
}

/// 字体文件的内容：当前用户无法修改的文件映射进内存，其余的读进内存，见 [`load`]。
pub(crate) enum FontData {
    /// 映射的文件。
    #[cfg(not(target_arch = "wasm32"))]
    Mapped(memmap2::Mmap),
    /// 读进内存的文件内容。
    #[cfg_attr(
        not(any(unix, target_arch = "wasm32")),
        allow(dead_code, reason = "called only on Unix and wasm32")
    )]
    Owned(Vec<u8>),
}

impl AsRef<[u8]> for FontData {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl std::ops::Deref for FontData {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            FontData::Mapped(map) => map,
            FontData::Owned(bytes) => bytes,
        }
    }
}

/// 一份字体文件内容的来源：路径、长度和修改时间都相同时是同一份内容。
#[derive(PartialEq)]
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
pub(super) struct Source {
    pub(super) path: PathBuf,
    /// 文件的长度（字节）。
    len: u64,
    /// 文件的修改时间；平台不提供时为 `None`。
    modified: Option<SystemTime>,
}

/// 进程中正在使用的字体文件内容：同一个文件只保留一份，各字重、各字号和各窗口共用。
#[cfg_attr(
    target_arch = "wasm32",
    allow(dead_code, reason = "desktop-only; not called on wasm32")
)]
pub(super) static LOADED: Mutex<Vec<(Source, Weak<FontData>)>> = Mutex::new(Vec::new());

/// 返回字体文件 `path` 的内容；无法读取时返回 `None`。
pub(crate) fn load(path: &Path) -> Option<Arc<FontData>> {
    if let Some(data) = web_font_data(path) {
        return Some(data);
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let file = File::open(path).ok()?;
        let metadata = file.metadata().ok()?;
        let source = Source {
            path: path.to_owned(),
            len: metadata.len(),
            modified: metadata.modified().ok(),
        };
        let lock = || LOADED.lock().unwrap_or_else(PoisonError::into_inner);
        let in_use = |loaded: &[(Source, Weak<FontData>)]| {
            let (_, data) = loaded.iter().find(|(known, _)| *known == source)?;
            data.upgrade()
        };
        if let Some(data) = in_use(&lock()) {
            return Some(data);
        }
        let data = Arc::new(read(&file, &metadata)?);
        let mut loaded = lock();
        loaded.retain(|(_, data)| data.strong_count() > 0);
        if let Some(data) = in_use(&loaded) {
            return Some(data);
        }
        loaded.push((source, Arc::downgrade(&data)));
        Some(data)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read(file: &File, metadata: &Metadata) -> Option<FontData> {
    #[cfg(unix)]
    if modifiable(metadata) {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut &*file, &mut bytes).ok()?;
        return Some(FontData::Owned(bytes));
    }
    #[cfg(not(unix))]
    let _ = metadata;
    map(file).map(FontData::Mapped)
}

#[cfg(unix)]
const WRITABLE_BY_OTHERS: u32 = 0o022;

#[cfg(unix)]
#[allow(unsafe_code, reason = "calls native system font library FFI")]
fn modifiable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: `geteuid` 没有参数，不访问内存，总是成功。
    let user = unsafe { libc::geteuid() };
    is_modifiable(metadata.uid(), metadata.mode(), user)
}

#[cfg(unix)]
pub(super) fn is_modifiable(owner: u32, mode: u32, user: u32) -> bool {
    let by_owner = owner != 0 && (owner == user || user == 0);
    by_owner || mode & WRITABLE_BY_OTHERS != 0
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(unsafe_code, reason = "calls native system font library FFI")]
fn map(file: &File) -> Option<memmap2::Mmap> {
    // SAFETY: `file` 是调用方持有的有效文件句柄，映射为只读；只映射当前用户不可修改的文件。
    unsafe { memmap2::Mmap::map(file) }.ok()
}

/// Checks whether a font's `GSUB` table declares any programming/contextual ligature feature.
fn detect_ligatures(font: &Font) -> bool {
    const TAGS: [Tag; 3] = [Tag::new(b"calt"), Tag::new(b"liga"), Tag::new(b"clig")];
    let Ok(gsub) = font.tables().gsub() else {
        return false;
    };
    let Ok(features) = gsub.feature_list() else {
        return false;
    };
    features
        .feature_records()
        .iter()
        .any(|record| TAGS.contains(&record.feature_tag()))
}
