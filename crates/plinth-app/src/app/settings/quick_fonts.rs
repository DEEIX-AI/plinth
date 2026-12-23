//! 外观页的字体快捷选择。菜单只携带稳定的字族名，下载安装后不依赖本机字体列表的旧下标。
use std::collections::HashSet;

use super::{App, FontFilter, Setting};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::font_library::{PACKAGES, Package, Status, size_label};
use crate::layout::QuickFont;
use plinth_i18n::t;
use plinth_render::find_installed_family;

fn package_for(family: &str) -> Option<(usize, &'static Package)> {
    PACKAGES
        .iter()
        .enumerate()
        .find(|(_, p)| p.family == family)
}

/// 中日韩字库一般同时包含拉丁字符，须先按区域归组，等宽优先于衬线类别。
fn group_for(pkg: &Package, slot: QuickFont) -> Option<FontFilter> {
    use FontFilter::*;
    use plinth_theme::font_catalog::{self, FontTag};
    let has = |filter| pkg.tags.contains(&filter);
    let (_, roles) =
        font_catalog::find(&[font_catalog::key(pkg.family), font_catalog::key(pkg.label)])?;
    let language = [HongKong, Traditional, Simplified, Japanese, Korean]
        .into_iter()
        .find(|&f| has(f));
    if language.is_some() != slot.cjk() || roles.contains(&FontTag::Pixel) {
        return None;
    }
    if language.is_some() {
        // BIZ UD 系列为日文阅读字体，尽管其字面宽度固定。
        return if (slot.code() && has(Monospace) && roles.contains(&FontTag::Code))
            || (!slot.code()
                && (roles.contains(&FontTag::Reading) || roles.contains(&FontTag::Heading)))
        {
            language
        } else {
            None
        };
    }
    if !has(Latin) || slot.code() && (!has(Monospace) || !roles.contains(&FontTag::Code)) {
        return None;
    }
    [Monospace, Sans, Serif].into_iter().find(|&f| has(f))
}

/// 扁平化添加某一组推荐字体：精选本机字体优先，随后按精选顺序列出全部可下载/已安装在线字族。
fn add_group(
    menu: &mut Vec<MenuEntry>,
    seen: &mut HashSet<usize>,
    slot: QuickFont,
    kind: FontFilter,
    local: &[&'static str],
    indices: &[usize],
) {
    use FontFilter::*;
    let featured: &[&str] = match kind {
        Sans => &["Inter", "Geist", "Noto Sans"],
        Serif => &["Source Serif 4", "Merriweather", "Lora"],
        Monospace => &["JetBrains Mono", "Fira Code", "Geist Mono"],
        Simplified if slot == QuickFont::UiCjk => &["Source Han Sans SC", "Noto Sans SC"],
        Traditional if slot == QuickFont::UiCjk => &["Source Han Sans TC", "Noto Sans TC"],
        Japanese if slot == QuickFont::UiCjk => &["Source Han Sans", "BIZ UDGothic"],
        Korean if slot == QuickFont::UiCjk => &["Pretendard", "Source Han Sans K"],
        Simplified => &["Source Han Sans SC", "LXGW WenKai GB"],
        Traditional => &["Source Han Sans TC", "LXGW WenKai TC"],
        Japanese => &["Source Han Sans", "BIZ UDMincho"],
        Korean => &["Pretendard", "Source Han Serif K"],
        _ => &[],
    };
    let mut families: Vec<&'static str> = local
        .iter()
        .copied()
        .filter(|f| find_installed_family(f).is_some())
        .collect();
    let mut online: Vec<&'static str> = indices.iter().map(|&i| PACKAGES[i].family).collect();
    online.sort_by_key(|family| {
        featured
            .iter()
            .position(|f| f == family)
            .unwrap_or(usize::MAX)
    });
    let locals = families.len().min(if slot.cjk() { 1 } else { 2 });
    families.splice(locals..locals, online);
    if families.is_empty() {
        return;
    }
    let mut emitted = HashSet::new();
    let mut entries = Vec::new();
    for family in families {
        if !emitted.insert(family) {
            continue;
        }
        if let Some(idx) = find_installed_family(family) {
            seen.insert(idx);
        }
        entries.push(MenuEntry::Item(MenuCommand::QuickFont(family, kind), true));
    }
    if !entries.is_empty() {
        menu.push(MenuEntry::Heading(kind.label().to_owned()));
        menu.extend(entries);
    }
}

impl App {
    /// 扁平化构建可搜索字体选择器：默认项 + 全部推荐分组 + 其余已安装字体。
    pub(in crate::app) fn quick_font_picker_entries(&self, slot: QuickFont) -> Vec<MenuEntry> {
        use FontFilter::*;
        use MenuEntry::{Heading, Item, Separator};
        let mut menu = vec![Item(MenuCommand::FontDefault, true), Separator];
        let packages: Vec<_> = PACKAGES
            .iter()
            .enumerate()
            .filter_map(|(i, p)| group_for(p, slot).map(|group| (group, i)))
            .collect();
        let mut seen = HashSet::new();
        let mut group = |kind: FontFilter, local: &[&'static str]| {
            let indices: Vec<_> = packages
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|&(_, i)| i)
                .collect();
            add_group(&mut menu, &mut seen, slot, kind, local, &indices);
        };
        match slot {
            QuickFont::UiLatin | QuickFont::BodyLatin | QuickFont::CodeLatin => {
                if !slot.code() {
                    group(
                        Sans,
                        &[
                            "SF Pro",
                            "Avenir Next",
                            "Helvetica Neue",
                            "Segoe UI",
                            "Arial",
                        ],
                    );
                    group(
                        Serif,
                        &["New York", "Georgia", "Charter", "Times New Roman"],
                    );
                }
                group(Monospace, &["SF Mono", "Menlo", "Monaco", "Consolas"]);
            }
            QuickFont::UiCjk | QuickFont::BodyCjk => {
                group(Simplified, &["PingFang SC", "Songti SC", "Microsoft YaHei"]);
                group(
                    Traditional,
                    &["PingFang TC", "Songti TC", "Microsoft JhengHei"],
                );
                group(
                    HongKong,
                    &["PingFang HK", "Source Han Sans HC", "Source Han Serif HC"],
                );
                group(
                    Japanese,
                    &[
                        "Hiragino Sans",
                        "Hiragino Mincho ProN",
                        "Hiragino Maru Gothic ProN",
                        "Yu Gothic",
                    ],
                );
                group(
                    Korean,
                    &[
                        "Apple SD Gothic Neo",
                        "AppleMyungjo",
                        "AppleGothic",
                        "Malgun Gothic",
                    ],
                );
            }
            QuickFont::CodeCjk => {
                group(Simplified, &[]);
                group(Traditional, &[]);
                group(HongKong, &["Sarasa Term HC"]);
                group(Japanese, &["MS Gothic"]);
                group(Korean, &["GulimChe"]);
            }
        }
        let installed = plinth_render::installed_fonts();
        let mut others: Vec<(usize, bool)> = installed
            .iter()
            .enumerate()
            .filter(|(i, _)| !seen.contains(i))
            .map(|(i, family)| (i, family.monospace))
            .collect();
        if slot == QuickFont::CodeLatin {
            others.sort_by_key(|&(_, mono)| !mono);
        }
        if !others.is_empty() {
            menu.push(Separator);
            menu.push(Heading(t!("settings-font-installed-other").to_owned()));
            menu.extend(
                others
                    .into_iter()
                    .map(|(i, _)| Item(MenuCommand::Font(i), true)),
            );
        }
        menu
    }

    fn quick_transfer_status(&self, index: usize) -> Option<Status> {
        self.link
            .shared
            .font_library
            .borrow()
            .transfers
            .get(&index)
            .copied()
    }

    pub(in crate::app) fn quick_font_item(
        &self,
        family: &str,
        kind: FontFilter,
    ) -> (String, Option<String>) {
        let package = package_for(family);
        let title = package.map_or(family, |(_, pkg)| pkg.label);
        if let Some(index) = find_installed_family(family) {
            // 用所在分组选择试排字，避免跨语种字体在简体中文分组里显示韩文。
            let sample = match kind {
                FontFilter::Simplified => Some("简体"),
                FontFilter::Traditional => Some("繁體"),
                FontFilter::HongKong => Some("香港"),
                FontFilter::Japanese => Some("かな"),
                FontFilter::Korean => Some("한글"),
                _ => None,
            };
            if title.is_ascii()
                && let Some(sample) = sample
                && let Some(font) = plinth_render::installed_fonts().get(index)
                && sample.chars().all(|c| font.covers(c))
            {
                return (format!("{title}  {sample}"), None);
            }
            return (title.to_owned(), None);
        }
        let detail = package.map(|(index, pkg)| match self.quick_transfer_status(index) {
            Some(Status::Progress(percent)) => format!("{percent}%"),
            Some(Status::Failed(_)) => t!("settings-font-retry").to_owned(),
            None => format!("↓ {}", size_label(pkg.source.bytes)),
        });
        (title.to_owned(), detail)
    }

    pub(super) fn quick_font_label(&self, slot: QuickFont) -> String {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(&index) = self.link.shared.font_library.borrow().pending.get(&slot) {
            let pkg = &PACKAGES[index];
            if let Some(Status::Progress(pct)) = self.quick_transfer_status(index) {
                return format!("{} · {pct}%", pkg.label);
            }
        }
        let setting = Setting::QuickFont(slot);
        if let Some(name) = self.font_value(setting) {
            return package_for(name)
                .map_or(name.as_str(), |(_, p)| p.label)
                .to_owned();
        }
        if self.font_value(slot.base()).is_some() {
            t!("settings-font-inherited").to_owned()
        } else {
            t!("settings-font-follow-theme").to_owned()
        }
    }

    pub(in crate::app) fn choose_quick_font(&mut self, slot: QuickFont, family: Option<&str>) {
        let setting = Setting::QuickFont(slot);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.link
                .shared
                .font_library
                .borrow_mut()
                .pending
                .remove(&slot);
            if let Some(name) = family
                && let Some((index, _)) = package_for(name)
                && find_installed_family(name).is_none()
            {
                self.settings.error = None;
                if self.start_font_download(index) {
                    self.link
                        .shared
                        .font_library
                        .borrow_mut()
                        .pending
                        .insert(slot, index);
                } else {
                    self.settings.error =
                        Some((setting, t!("settings-font-transfer-failed").to_owned()));
                }
                self.request_redraw();
                return;
            }
        }
        self.settings_choose_font(setting, family.map(str::to_owned));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn finish_quick_fonts(&mut self) {
        let pending = {
            let library = self.link.shared.font_library.borrow();
            if library.pending.is_empty() {
                return;
            }
            library.pending.clone()
        };
        self.request_redraw();
        for (slot, index) in pending {
            if matches!(self.quick_transfer_status(index), Some(Status::Progress(_))) {
                continue;
            }
            let installed = {
                let mut library = self.link.shared.font_library.borrow_mut();
                library.pending.remove(&slot);
                library.installed.contains_key(&index)
            };
            let setting = Setting::QuickFont(slot);
            // 下载可在输入其他设置或编辑文档时完成，不能抢焦点或关闭输入框。
            let result = if installed {
                self.apply_font_chain(setting, vec![PACKAGES[index].family.to_owned()])
            } else {
                Err(t!("settings-font-transfer-failed").to_owned())
            };
            if let Err(message) = result {
                if self.settings.open {
                    self.settings.error = Some((setting, message));
                } else {
                    self.flash(message);
                }
            }
        }
    }
}
