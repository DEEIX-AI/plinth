//! 风格与用途是可修正的建议，与语言覆盖、字宽等可直接测量的属性分开。
use super::{PACKAGES, Package};
use plinth_render::FontFamily;
use plinth_theme::font_catalog::{self, FontTag, key};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// 只保存用户主动打开或屏蔽的标签，其他标签仍随分类器更新。
pub(crate) type TagEdits = BTreeMap<String, BTreeMap<FontTag, bool>>;

#[derive(Debug)]
pub(crate) struct Advice {
    pub family: String,
    pub tags: Vec<FontTag>,
    pub rank: Option<usize>,
}

// 同一字族下载前后共用校正。推荐名单中同组的不同字族不能共用校正。
fn family_key(names: &[String]) -> String {
    static PACKAGED: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
        let mut map = HashMap::new();
        for package in PACKAGES {
            let family = key(package.family);
            map.insert(family.clone(), family.clone());
            map.entry(key(package.label)).or_insert(family);
        }
        map
    });
    names
        .iter()
        .find_map(|n| PACKAGED.get(n))
        .unwrap_or(&names[0])
        .clone()
}

impl Advice {
    fn resolve(names: &[String], edits: &TagEdits, installed: Option<&FontFamily>) -> Self {
        let family = family_key(names);
        let pick = font_catalog::find(names);
        let mut tags = pick.map_or_else(Vec::new, |(_, tags)| tags.to_vec());
        if let Some(font) = installed {
            if pick.is_none() {
                infer(font, names, &mut tags);
            } else if font.pixel_grid {
                tags.push(FontTag::Pixel);
            }
        }
        if let Some(changes) = edits.get(&family) {
            for (&tag, &enabled) in changes {
                if enabled {
                    tags.push(tag);
                } else {
                    tags.retain(|t| *t != tag);
                }
            }
        }
        tags.sort_unstable();
        tags.dedup();
        Self {
            family,
            tags,
            rank: pick.map(|(rank, _)| rank),
        }
    }

    pub fn installed(font: &FontFamily, edits: &TagEdits) -> Self {
        let names = std::iter::once(&font.name)
            .chain(&font.localized_name)
            .chain(&font.aliases)
            .map(|name| key(name))
            .collect::<Vec<_>>();
        Self::resolve(&names, edits, Some(font))
    }

    /// 随机搭配只用适合编程的等宽字体，避免像素展示字体进入长文正文。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn candidate<'a>(
        &self,
        font: &'a FontFamily,
        edits: &TagEdits,
    ) -> Option<plinth_theme::FontCandidate<'a>> {
        let code_rank = if font.monospace {
            if !self.tags.contains(&FontTag::Code) {
                return None;
            }
            // 非目录字族也可通过字形规则或人工标注入选，排在目录候选后。
            Some(self.rank.unwrap_or(usize::MAX))
        } else {
            let reading = edits
                .get(&self.family)
                .and_then(|e| e.get(&FontTag::Reading));
            if !reading
                .copied()
                .unwrap_or_else(|| !self.tags.contains(&FontTag::Pixel))
            {
                return None;
            }
            None
        };
        Some(plinth_theme::FontCandidate {
            name: font.name.as_str(),
            localized_name: font.localized_name.as_deref(),
            cjk: font.cjk,
            monospace: font.monospace,
            code_rank,
            latin: font.latin,
        })
    }

    pub fn package(pkg: &Package, edits: &TagEdits) -> Self {
        Self::resolve(&[key(pkg.family), key(pkg.label)], edits, None)
    }
}

fn infer(font: &FontFamily, names: &[String], tags: &mut Vec<FontTag>) {
    use FontTag::*;
    let includes = |parts: &[&str]| {
        names
            .iter()
            .any(|name| parts.iter().any(|part| name.contains(part)))
    };
    if font.pixel_grid
        || includes(&[
            "pixel",
            "zpix",
            "像素",
            "点阵",
            "點陣",
            "dotgothic",
            "bitmap",
            "unifont",
        ])
    {
        tags.extend([Pixel, Heading]);
    }
    if includes(&[
        "wenkai",
        "kaiti",
        "handwriting",
        "handwritten",
        "script",
        "chancery",
        "brush",
        "楷",
        "手写",
        "手寫",
        "行書",
        "行书",
    ]) {
        tags.extend([Hand, Heading]);
    }
    if includes(&["rounded", "maru", "圆体", "圓體", "丸ゴ"]) {
        tags.extend([Round, Heading]);
    }
    if includes(&["hyperlegible", "bizud", "opendyslexic"]) {
        tags.push(Legible);
    }
    // 等宽与基本编程符号是必要但不充分的依据。普通打字机体不能因此获得代码推荐。
    if font.monospace && "Il1O0{}[]()<>_#=+*/|&!$@".chars().all(|c| font.covers(c)) {
        let terminal = includes(&["terminal", "sarasaterm", "iosevka", "nerdfont"]);
        if terminal
            || includes(&[
                "firacode",
                "sourcecode",
                "cascadiacode",
                "coding",
                "sarasamono",
                "maplemono",
                "jetbrainsmono",
                "victormono",
                "monaspace",
                "commitmono",
                "plemoljp",
                "codepro",
            ])
        {
            tags.push(Code);
        }
        if terminal && "┌─┐│└┘".chars().all(|c| font.covers(c)) {
            tags.push(Terminal);
        }
    }
    if !font.monospace && !tags.contains(&Pixel) && !tags.contains(&Hand) {
        if font.serif {
            tags.extend([Reading, Heading]);
        } else if font.system {
            tags.extend([Interface, Reading]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FontTag::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn font_tag_edits_follow_package_aliases_and_apply_to_random_theme_pool() {
        let pkg = PACKAGES
            .iter()
            .find(|p| p.family == "Fusion Pixel 12px Mono zh-Hans")
            .unwrap();
        let Some(mut font) = plinth_render::installed_fonts().first().cloned() else {
            return;
        };
        font.name = pkg.label.into();
        font.localized_name = None;
        font.aliases.clear();
        font.monospace = true;
        let mut edits = TagEdits::new();
        assert!(
            Advice::installed(&font, &edits)
                .candidate(&font, &edits)
                .is_some()
        );
        edits.insert(
            key(pkg.family),
            BTreeMap::from([(Code, false), (Pixel, false), (Book, true)]),
        );
        let local = Advice::installed(&font, &edits);
        assert_eq!(local.tags, Advice::package(pkg, &edits).tags);
        assert!(local.candidate(&font, &edits).is_none());
        assert!(local.tags.contains(&Book) && !local.tags.contains(&Pixel));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn manual_code_tag_reaches_theme_generator_without_a_catalog_entry() {
        let Some(mut font) = plinth_render::installed_fonts().first().cloned() else {
            return;
        };
        font.name = "Local Test Face".into();
        font.localized_name = None;
        font.aliases.clear();
        font.monospace = true;
        font.latin = true;
        let mut edits = TagEdits::new();
        assert!(
            Advice::installed(&font, &edits)
                .candidate(&font, &edits)
                .is_none()
        );
        edits.insert(key(&font.name), BTreeMap::from([(Code, true)]));
        let candidate = Advice::installed(&font, &edits)
            .candidate(&font, &edits)
            .unwrap();
        let recipe = plinth_theme::generator::randomize_with_candidates(
            1,
            false,
            &Default::default(),
            None,
            &[candidate],
        );
        assert_eq!(recipe.draft.mono_font, ["Local Test Face"]);
    }

    #[test]
    fn departure_aliases_share_pixel_and_code_recommendations() {
        for name in ["Departure Mono", "DepartureMono-Regular", "departure_mono"] {
            let advice = Advice::resolve(&[key(name)], &TagEdits::new(), None);
            assert!(advice.tags.contains(&Pixel) && advice.tags.contains(&Code));
            assert!(advice.rank.is_some());
        }
    }

    #[test]
    fn family_corrections_never_leak_to_other_members_of_a_recommendation_group() {
        let edits = TagEdits::from([(
            key("Silver"),
            BTreeMap::from([(Pixel, false), (Reading, true)]),
        )]);
        let silver = Advice::resolve(&[key("Silver")], &edits, None);
        assert!(silver.tags.contains(&Reading) && !silver.tags.contains(&Pixel));
        assert!(
            Advice::resolve(&[key("Zpix")], &edits, None)
                .tags
                .contains(&Pixel)
        );
    }

    #[test]
    fn anonymous_grid_font_is_pixel_but_monospace_alone_is_not_code() {
        let fonts = plinth_render::installed_fonts();
        let Some(mut family) = fonts.first().cloned() else {
            return;
        };
        family.name = "Untitled".into();
        family.localized_name = None;
        family.aliases.clear();
        family.monospace = true;
        family.pixel_grid = true;
        let edits = TagEdits::new();
        let grid = Advice::installed(&family, &edits);
        assert!(grid.tags.contains(&Pixel));
        assert!(!grid.tags.contains(&Code));
        family.pixel_grid = false;
        assert!(!Advice::installed(&family, &edits).tags.contains(&Pixel));
    }
}
