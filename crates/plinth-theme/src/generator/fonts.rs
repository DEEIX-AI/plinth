//! 全量本地字库的候选筛选与中西文搭配组合池构建。

use crate::font_catalog::{self, FontTag};
use std::collections::HashMap;

/// 传入随机生成器的本地已安装字体特征描述。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontCandidate<'a> {
    /// 可写入 `theme.toml` 的字族名称。
    pub name: &'a str,
    /// 可选本地化显示名。
    pub localized_name: Option<&'a str>,
    /// 是否包含中文常用汉字。
    pub cjk: bool,
    /// 是否为等宽字体。
    pub monospace: bool,
    /// 已解析的代码字体优先级。None 不参与代码搭配，数值越小越优先。
    pub code_rank: Option<usize>,
    /// 是否包含基本拉丁字形。
    pub latin: bool,
}

/// 字体备选搭配（拆开西文、中文、等宽与强调字族）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPairing {
    /// 面向 UI 摘要的中文短名称。
    pub label_zh: String,
    /// 面向 UI 摘要的英文短名称。
    pub label_en: String,
    /// 正文西文优先字体。
    pub body_latin: Option<String>,
    /// 正文中文字体。
    pub body_cjk: Option<String>,
    /// 标题西文优先字体。
    pub heading_latin: Option<String>,
    /// 标题中文字体。
    pub heading_cjk: Option<String>,
    /// 代码与行内代码西文等宽字体。
    pub mono_latin: Option<String>,
    /// 强调字体（优先楷体或仿宋）。
    pub emphasis: Option<String>,
    /// 是否包含专用强调字体（供 `em.style = "font"` 使用）。
    pub has_kai_emphasis: bool,
}

fn normalize_font_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn pick_installed(candidates: &[&str], available: &HashMap<String, &str>) -> Vec<String> {
    candidates
        .iter()
        .filter_map(|name| available.get(&normalize_font_key(name)))
        .map(|name| (*name).to_owned())
        .collect()
}

/// 从纯字体名切片构造兼容 [`FontCandidate`] 列表。
pub(super) fn candidates_from_names<'a>(names: &[&'a str]) -> Vec<FontCandidate<'a>> {
    names
        .iter()
        .map(|&name| {
            let lower = name.to_ascii_lowercase();
            let code_rank = font_catalog::find(&[font_catalog::key(name)])
                .filter(|(_, tags)| tags.contains(&FontTag::Code))
                .map(|(rank, _)| rank);
            let monospace = code_rank.is_some()
                || lower.contains("mono")
                || lower.contains("code")
                || lower.contains("menlo")
                || lower.contains("consolas")
                || lower.contains("courier")
                || lower.contains("monaco");
            let cjk = lower.contains("pingfang")
                || lower.contains("hiragino")
                || lower.contains("yahei")
                || lower.contains("han")
                || lower.contains("noto")
                || lower.contains("song")
                || lower.contains("kai")
                || lower.contains("hei")
                || lower.contains("wenkai")
                || lower.contains("simsun")
                || lower.contains("fangsong");
            FontCandidate {
                name,
                localized_name: None,
                cjk,
                monospace,
                code_rank,
                latin: true,
            }
        })
        .collect()
}

/// 根据本机全量已安装字体构建去重后的高质感字体组合池。
pub fn font_pool(installed_fonts: &[&str]) -> Vec<FontPairing> {
    let candidates = candidates_from_names(installed_fonts);
    font_pool_from_candidates(&candidates)
}

/// 基于带字符集与等宽特征的完整字库候选构建去重后的字体搭配池（优先收录精选组合，同时纳入用户自行安装字库）。
pub fn font_pool_from_candidates(installed: &[FontCandidate<'_>]) -> Vec<FontPairing> {
    pairings(installed, None)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Face {
    Sans,
    Serif,
    Mixed,
}

pub(super) fn pairings(
    installed: &[FontCandidate<'_>],
    preferred: Option<Face>,
) -> Vec<FontPairing> {
    if installed.is_empty() {
        return vec![FontPairing {
            label_zh: "系统默认".to_owned(),
            label_en: "System".to_owned(),
            body_latin: None,
            body_cjk: None,
            heading_latin: None,
            heading_cjk: None,
            mono_latin: None,
            emphasis: None,
            has_kai_emphasis: false,
        }];
    }

    let safe_installed: Vec<FontCandidate<'_>> = installed
        .iter()
        .copied()
        .filter(|f| crate::manifest::is_safe_font_family(f.name))
        .collect();

    // 一次性建立索引。按候选清单顺序遍历，安装顺序和哈希表迭代顺序不参与抽样。
    let mut available = HashMap::new();
    for font in &safe_installed {
        available
            .entry(normalize_font_key(font.name))
            .or_insert(font.name);
    }
    let mut latin_sans = pick_installed(
        &[
            "Inter",
            "SF Pro",
            "SF Pro Text",
            "Helvetica Neue",
            "Avenir Next",
            "Segoe UI",
            "IBM Plex Sans",
            "Optima",
            "Gill Sans",
            "Noto Sans",
        ],
        &available,
    );
    let latin_serif = pick_installed(
        &[
            "New York",
            "Georgia",
            "Iowan Old Style",
            "Palatino",
            "Charter",
            "Baskerville",
            "Athelas",
            "Cambria",
            "Times New Roman",
            "Noto Serif",
        ],
        &available,
    );
    let mut cjk_hei = pick_installed(
        &[
            "PingFang SC",
            "Hiragino Sans GB",
            "Source Han Sans SC",
            "Noto Sans SC",
            "Noto Sans CJK SC",
            "ChillDuanSans",
            "Microsoft YaHei",
            "WenQuanYi Micro Hei",
        ],
        &available,
    );
    let mut cjk_song = pick_installed(
        &[
            "Songti SC",
            "Source Han Serif CN",
            "Source Han Serif SC",
            "Noto Serif CJK SC",
            "Noto Serif SC",
            "STSong",
            "SimSun",
            "FangSong",
        ],
        &available,
    );
    let cjk_kai = pick_installed(
        &["LXGW WenKai", "Kaiti SC", "STKaiti", "KaiTi", "Xingkai SC"],
        &available,
    );
    // 使用调用方已经解析的分类，避免按名字二次筛选时丢掉别名或用户校正。
    let mut coding = safe_installed
        .iter()
        .filter(|f| f.latin && f.monospace)
        .filter_map(|f| f.code_rank.map(|rank| (rank, f.name)))
        .collect::<Vec<_>>();
    coding.sort_unstable();
    coding.dedup();
    let mono_fonts: Vec<_> = coding
        .into_iter()
        .map(|(_, name)| name.to_owned())
        .collect();

    // 全字库仍可供手选。自动搭配仅采用已知适合长文的字体，避免误取符号、展示或花体字。
    for cand in safe_installed.iter().filter(|_| preferred.is_none()) {
        if cand.cjk && cand.latin && !cand.monospace {
            let lower = cand.name.to_ascii_lowercase();
            let looks_serif =
                lower.contains("song") || lower.contains("serif") || lower.contains("ming");
            let looks_kai = lower.contains("kai");
            if !looks_kai {
                if looks_serif {
                    if !cjk_song.iter().any(|f| f == cand.name) && cjk_song.len() < 10 {
                        cjk_song.push(cand.name.to_owned());
                    }
                } else if !cjk_hei.iter().any(|f| f == cand.name) && cjk_hei.len() < 10 {
                    cjk_hei.push(cand.name.to_owned());
                }
            }
        } else if cand.latin
            && !cand.cjk
            && !cand.monospace
            && !latin_sans.iter().any(|f| f == cand.name)
            && !latin_serif.iter().any(|f| f == cand.name)
            && latin_sans.len() < 12
        {
            latin_sans.push(cand.name.to_owned());
        }
    }

    let default_mono = mono_fonts.first().cloned();
    let default_kai = cjk_kai.first().cloned();
    let mut pool = Vec::new();
    fn push_unique(pool: &mut Vec<FontPairing>, pairing: FontPairing) {
        if !pool.contains(&pairing) {
            pool.push(pairing);
        }
    }

    // 1. 现代无衬线中西混排
    for (idx, latin) in latin_sans.iter().take(6).enumerate() {
        for cjk in cjk_hei.iter().take(4) {
            let mono = mono_fonts
                .get(idx % mono_fonts.len().max(1))
                .cloned()
                .or_else(|| default_mono.clone());
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: format!("{latin} · {cjk}"),
                    label_en: format!("{latin} / {cjk}"),
                    body_latin: Some(latin.clone()),
                    body_cjk: Some(cjk.clone()),
                    heading_latin: Some(latin.clone()),
                    heading_cjk: Some(cjk.clone()),
                    mono_latin: mono,
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    let serif_start = pool.len();
    // 2. 刊物衬线混排
    for (idx, latin) in latin_serif.iter().take(6).enumerate() {
        for cjk in cjk_song.iter().take(4) {
            let mono = mono_fonts
                .get((idx + 1) % mono_fonts.len().max(1))
                .cloned()
                .or_else(|| default_mono.clone());
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: format!("{latin} · {cjk}"),
                    label_en: format!("{latin} / {cjk}"),
                    body_latin: Some(latin.clone()),
                    body_cjk: Some(cjk.clone()),
                    heading_latin: Some(latin.clone()),
                    heading_cjk: Some(cjk.clone()),
                    mono_latin: mono,
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    let mixed_start = pool.len();
    // 3. 标题衬线 × 正文无衬线碰撞搭配
    for (idx, h_lat) in latin_serif.iter().take(3).enumerate() {
        if let (Some(b_lat), Some(b_cjk)) = (
            latin_sans.get(idx % latin_sans.len().max(1)),
            cjk_hei.get(idx % cjk_hei.len().max(1)),
        ) {
            let h_cjk = cjk_song
                .get(idx % cjk_song.len().max(1))
                .cloned()
                .or_else(|| Some(b_cjk.clone()));
            let mono = mono_fonts
                .get(idx % mono_fonts.len().max(1))
                .cloned()
                .or_else(|| default_mono.clone());
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: format!("{h_lat} / {b_lat}"),
                    label_en: format!("{h_lat} + {b_lat}"),
                    body_latin: Some(b_lat.clone()),
                    body_cjk: Some(b_cjk.clone()),
                    heading_latin: Some(h_lat.clone()),
                    heading_cjk: h_cjk,
                    mono_latin: mono,
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    if let Some(face) = preferred {
        let ranges = [
            (Face::Sans, 0..serif_start),
            (Face::Serif, serif_start..mixed_start),
            (Face::Mixed, mixed_start..pool.len()),
        ];
        for wanted in [face, Face::Sans, Face::Serif] {
            if let Some((_, range)) = ranges
                .iter()
                .find(|(f, range)| *f == wanted && !range.is_empty())
            {
                return pool.drain(range.clone()).collect();
            }
        }
    }

    // 4. 楷体长文
    for kai in cjk_kai.iter().take(3).filter(|_| preferred.is_none()) {
        let body_lat = latin_serif.first().or_else(|| latin_sans.first()).cloned();
        let head_lat = latin_sans.first().or_else(|| latin_serif.first()).cloned();
        let head_cjk = cjk_hei.first().cloned().or_else(|| Some(kai.clone()));
        push_unique(
            &mut pool,
            FontPairing {
                label_zh: format!("{} · {kai}", body_lat.as_deref().unwrap_or("默认")),
                label_en: format!("{} / {kai}", body_lat.as_deref().unwrap_or("System")),
                body_latin: body_lat,
                body_cjk: Some(kai.clone()),
                heading_latin: head_lat,
                heading_cjk: head_cjk,
                mono_latin: default_mono.clone(),
                emphasis: Some(kai.clone()),
                has_kai_emphasis: true,
            },
        );
    }

    if pool.is_empty() {
        let latin = if latin_sans.is_empty()
            || (preferred == Some(Face::Serif) && !latin_serif.is_empty())
        {
            &latin_serif
        } else {
            &latin_sans
        };
        for latin in latin.iter().take(6) {
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: latin.clone(),
                    label_en: latin.clone(),
                    body_latin: Some(latin.clone()),
                    body_cjk: cjk_hei.first().or(cjk_song.first()).cloned(),
                    heading_latin: Some(latin.clone()),
                    heading_cjk: cjk_hei.first().or(cjk_song.first()).cloned(),
                    mono_latin: default_mono.clone(),
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    if pool.is_empty() {
        let cjk = if preferred == Some(Face::Serif) {
            cjk_song.first().or(cjk_hei.first())
        } else {
            cjk_hei.first().or(cjk_song.first())
        };
        push_unique(
            &mut pool,
            FontPairing {
                label_zh: "系统默认".to_owned(),
                label_en: "System".to_owned(),
                body_latin: None,
                body_cjk: cjk.cloned(),
                heading_latin: None,
                heading_cjk: cjk.cloned(),
                mono_latin: default_mono,
                emphasis: default_kai.clone(),
                has_kai_emphasis: default_kai.is_some(),
            },
        );
    }

    pool
}
