//! 「关于」页的几何与内容：产品信息、版本号与各链接。

use plinth_i18n::t;

use super::Setting;
use super::geometry::SettingsMeasure;
#[cfg(test)]
use super::geometry::SettingsPart;
use crate::layout::{
    SETTINGS_BOTTOM, SETTINGS_GLYPH_PAD, SETTINGS_INSET, SETTINGS_PAD, SETTINGS_TITLE,
};
use plinth_render::Rect;

/// 链接文字与其后外链箭头之间的距离，加上箭头的宽度（逻辑像素）。
pub const LINK_ICON_W: f32 = 6.0 + 9.0;
/// 版本号和链接的悬停区域左右留白之和。
pub const VALUE_PADDING: f32 = 10.0 + SETTINGS_GLYPH_PAD;

/// 产品名称，与 README 的标题和 macOS 应用包的显示名一致：显示在「关于」页顶部、开始页，
/// 以及没有打开目录时的窗口标题中。命令行命令仍是小写的 `plinth`。
pub const PRODUCT_NAME: &str = "Plinth";

fn use_zh_docs_for(builtin: plinth_i18n::Locale, external: Option<&str>) -> bool {
    match external {
        Some(tag) => {
            tag.eq_ignore_ascii_case("zh")
                || (tag.len() > 2
                    && tag[..2].eq_ignore_ascii_case("zh")
                    && matches!(tag.as_bytes()[2], b'-' | b'_'))
        }
        None => builtin == plinth_i18n::Locale::ZhCn,
    }
}

/// 让桌面菜单与设置页使用同一语言的官网入口。
pub fn website_url() -> &'static str {
    if use_zh_docs_for(
        plinth_i18n::locale(),
        plinth_i18n::external_locale().as_deref(),
    ) {
        concat!(env!("CARGO_PKG_HOMEPAGE"), "/zh")
    } else {
        env!("CARGO_PKG_HOMEPAGE")
    }
}

pub fn documentation_url() -> &'static str {
    if use_zh_docs_for(
        plinth_i18n::locale(),
        plinth_i18n::external_locale().as_deref(),
    ) {
        "https://docs.plinthwrite.com/zh/docs"
    } else {
        "https://docs.plinthwrite.com/docs"
    }
}

pub fn feedback_url() -> &'static str {
    concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new/choose")
}

pub fn contact_email() -> &'static str {
    "contact@plinthwrite.com"
}

pub fn github_url() -> &'static str {
    env!("CARGO_PKG_REPOSITORY")
}

pub fn privacy_url() -> &'static str {
    concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/HEAD/docs/privacy.md")
}

pub fn license_url() -> &'static str {
    concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/HEAD/LICENSE")
}

pub fn winc_url() -> &'static str {
    "https://winc.si"
}

/// 精简版本号与平台信息，例如 `v0.1.1 (macOS, Apple Silicon)`。
pub fn short_version_platform() -> String {
    format!(
        "{} ({})",
        display_version(plinth_version::VERSION),
        platform_label().replace(" · ", ", ")
    )
}

/// 「关于」页中可交互的入口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboutAction {
    Logo,
    Version,
    CheckUpdates,
    Website,
    Documentation,
    ReleaseNotes,
    GitHub,
    Feedback,
    Diagnostics,
    License,
    Privacy,
    Contact,
    Winc,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AboutPill {
    pub action: AboutAction,
    pub rect: Rect,
}

/// 「关于」页的主卡片与 Winc 友链卡布局。
#[derive(Debug, Clone, PartialEq)]
pub struct AboutLayout {
    pub body: Rect,
    pub main_card: Rect,
    pub version_row: Rect,
    pub icon: Rect,
    pub update_row: Option<Rect>,
    pub links_row: Rect,
    pub link_buttons: Vec<AboutPill>,
    pub feedback_row: Rect,
    pub diagnostics_row: Rect,
    pub footer_row: Rect,
    pub footer_license: Rect,
    pub footer_privacy: Rect,
    pub footer_contact: Rect,
    pub separators: Vec<Rect>,
    pub privacy: Option<(Rect, super::SettingRow)>,
    pub friend_heading: Rect,
    pub friend_card: Rect,
    pub winc_row: Rect,
    pub content_h: f32,
}

impl AboutLayout {
    pub fn compute(
        body: Rect,
        scroll: f32,
        update_label: Option<&str>,
        view: &super::SettingsView<'_>,
        measure: &mut dyn FnMut(SettingsMeasure<'_>) -> f32,
    ) -> Self {
        let drawn = super::super::drawn_scroll(scroll);
        let x = body.x + SETTINGS_PAD;
        let w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
        let inner_w = (w - SETTINGS_INSET * 2.0).max(0.0);

        let card_y = body.y - drawn;
        let mut y = card_y;
        let mut separators = Vec::new();
        let push_sep = |seps: &mut Vec<Rect>, sy: f32| {
            seps.push(Rect::new(x + SETTINGS_INSET, sy, inner_w, 1.0));
        };

        // 1. 品牌与版本号行（左侧小隙可单独点击互动）
        let version_row = Rect::new(x, y, w, 64.0);
        let icon_size = 42.0_f32;
        let icon = Rect::new(
            x + SETTINGS_INSET,
            version_row.y + (version_row.h - icon_size) / 2.0,
            icon_size,
            icon_size,
        );
        y += version_row.h;

        // 2. 可选「检查更新」行
        let update_row = update_label.map(|_| {
            push_sep(&mut separators, y);
            let r = Rect::new(x, y, w, 44.0);
            y += r.h;
            r
        });

        // 3. 极简纯文字链接按钮行：官网 / 文档 / 更新日志 / GitHub
        push_sep(&mut separators, y);
        let links_label_w = measure(SettingsMeasure::UiText(t!("settings-about-links"))).ceil();
        let btn_specs = [
            (AboutAction::Website, t!("settings-website")),
            (AboutAction::Documentation, t!("settings-about-docs-short")),
            (AboutAction::ReleaseNotes, t!("settings-release-notes")),
            (AboutAction::GitHub, t!("settings-about-github")),
        ];
        let btn_h = 26.0_f32;
        let btn_gap = 6.0_f32;
        let btn_widths: Vec<f32> = btn_specs
            .iter()
            .map(|(_, label)| (measure(SettingsMeasure::SmallText(label)) + 20.0).ceil())
            .collect();
        let total_btns_w: f32 =
            btn_widths.iter().sum::<f32>() + btn_gap * btn_widths.len().saturating_sub(1) as f32;
        let right_edge = x + w - SETTINGS_INSET;
        let avail_inline = (inner_w - links_label_w - 16.0).max(0.0);
        let mut link_buttons = Vec::with_capacity(btn_specs.len());
        let links_row = if total_btns_w <= avail_inline {
            let row = Rect::new(x, y, w, 44.0);
            let mut bx = right_edge - total_btns_w;
            let by = row.y + (row.h - btn_h) / 2.0;
            for ((action, _), bw) in btn_specs.into_iter().zip(btn_widths) {
                link_buttons.push(AboutPill {
                    action,
                    rect: Rect::new(bx, by, bw, btn_h),
                });
                bx += bw + btn_gap;
            }
            y += row.h;
            row
        } else {
            // 窄窗口时自动换行到标签下方
            let mut by = y + 36.0;
            let mut bx = x + SETTINGS_INSET;
            let max_right = x + w - SETTINGS_INSET;
            for ((action, _), bw) in btn_specs.into_iter().zip(btn_widths) {
                if bx > x + SETTINGS_INSET && bx + bw > max_right {
                    bx = x + SETTINGS_INSET;
                    by += btn_h + 6.0;
                }
                link_buttons.push(AboutPill {
                    action,
                    rect: Rect::new(bx, by, bw, btn_h),
                });
                bx += bw + btn_gap;
            }
            let row_h = (by + btn_h + 12.0 - y).max(44.0);
            let row = Rect::new(x, y, w, row_h);
            y += row.h;
            row
        };

        // 4. 反馈行
        push_sep(&mut separators, y);
        let feedback_row = Rect::new(x, y, w, 44.0);
        y += feedback_row.h;

        // 5. 诊断信息行
        push_sep(&mut separators, y);
        let diagnostics_row = Rect::new(x, y, w, 44.0);
        y += diagnostics_row.h;

        // 6. 卡片末行版权与轻量链接
        push_sep(&mut separators, y);
        let footer_row = Rect::new(x, y, w, 42.0);
        let lic_text = t!("settings-about-copyright");
        let lic_w = (measure(SettingsMeasure::SmallText(lic_text)) + 8.0).ceil();
        let footer_license = Rect::new(
            x + SETTINGS_INSET - 4.0,
            footer_row.y + (footer_row.h - 24.0) / 2.0,
            lic_w.min((inner_w * 0.68).max(80.0)),
            24.0,
        );
        let contact_w =
            (measure(SettingsMeasure::SmallText(t!("settings-about-contact"))) + 12.0).ceil();
        let privacy_w = (measure(SettingsMeasure::SmallText(t!(
            "settings-about-privacy-short"
        ))) + 12.0)
            .ceil();
        let footer_contact = Rect::new(
            right_edge + 6.0 - contact_w,
            footer_row.y + (footer_row.h - 24.0) / 2.0,
            contact_w,
            24.0,
        );
        let footer_privacy = Rect::new(
            footer_contact.x - 4.0 - privacy_w,
            footer_row.y + (footer_row.h - 24.0) / 2.0,
            privacy_w,
            24.0,
        );
        y += footer_row.h;

        let main_card = Rect::new(x, card_y, w, y - card_y);

        let privacy = (!cfg!(target_arch = "wasm32")).then(|| {
            y += 16.0;
            let heading = Rect::new(x + SETTINGS_INSET, y, inner_w, SETTINGS_TITLE);
            let row =
                super::geometry::about_switch(Rect::new(x, heading.bottom(), w, 0.), view, measure);
            y = row.row.bottom();
            (heading, row)
        });

        // 7. 友情链接（Winc）
        y += 16.0;
        let friend_heading = Rect::new(x + SETTINGS_INSET, y, inner_w, SETTINGS_TITLE);
        y += SETTINGS_TITLE;
        let friend_card = Rect::new(x, y, w, 56.0);
        let winc_row = friend_card;
        y += friend_card.h;

        let content_h = (y + drawn - body.y + SETTINGS_BOTTOM).max(0.0);

        Self {
            body,
            main_card,
            version_row,
            icon,
            update_row,
            links_row,
            link_buttons,
            feedback_row,
            diagnostics_row,
            footer_row,
            footer_license,
            footer_privacy,
            footer_contact,
            separators,
            privacy,
            friend_heading,
            friend_card,
            winc_row,
            content_h,
        }
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.0)
    }

    #[cfg(test)]
    pub fn part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        if let Some((_, row)) = self.privacy
            && row.control.contains(x, y)
        {
            return Some(SettingsPart::Switch(row.setting));
        }
        if self.icon.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::Logo));
        }
        if self.version_row.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::Version));
        }
        if self.update_row.is_some_and(|r| r.contains(x, y)) {
            return Some(SettingsPart::About(AboutAction::CheckUpdates));
        }
        if let Some(btn) = self.link_buttons.iter().find(|b| b.rect.contains(x, y)) {
            return Some(SettingsPart::About(btn.action));
        }
        if self.feedback_row.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::Feedback));
        }
        if self.diagnostics_row.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::Diagnostics));
        }
        if self.footer_privacy.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::Privacy));
        }
        if self.footer_contact.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::Contact));
        }
        if self.footer_license.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::License));
        }
        if self.winc_row.contains(x, y) {
            return Some(SettingsPart::About(AboutAction::Winc));
        }
        None
    }

    #[cfg(test)]
    pub fn action_rect(&self, action: AboutAction) -> Option<Rect> {
        match action {
            AboutAction::Logo => Some(self.icon),
            AboutAction::Version => Some(Rect::new(
                self.version_row.x + self.version_row.w * 0.5,
                self.version_row.y,
                self.version_row.w * 0.5,
                self.version_row.h,
            )),
            AboutAction::CheckUpdates => self.update_row,
            AboutAction::Feedback => Some(self.feedback_row),
            AboutAction::Diagnostics => Some(self.diagnostics_row),
            AboutAction::License => Some(self.footer_license),
            AboutAction::Privacy => Some(self.footer_privacy),
            AboutAction::Contact => Some(self.footer_contact),
            AboutAction::Winc => Some(self.winc_row),
            other => self
                .link_buttons
                .iter()
                .find(|b| b.action == other)
                .map(|b| b.rect),
        }
    }
}

pub fn about_value(setting: Setting) -> Option<String> {
    let text = match setting {
        Setting::Version => return Some(display_version(&plinth_version::display_version())),
        Setting::ReleaseNotes => t!("settings-release-notes-view"),
        Setting::Website => env!("CARGO_PKG_HOMEPAGE").trim_start_matches("https://"),
        Setting::Documentation => t!("settings-documentation-open"),
        _ => return None,
    };
    Some(text.to_owned())
}

pub fn about_link(setting: Setting) -> Option<String> {
    Some(match setting {
        Setting::Website => website_url().to_owned(),
        Setting::Documentation => documentation_url().to_owned(),
        _ => return None,
    })
}

/// 返回链接实际占的区域：右缘与控件 `control` 对齐，宽为内容宽 `content` 加左右内边距，不超过
/// 控件；悬停底色和点击范围都取这一块。
pub fn value_area(control: Rect, content: f32) -> Rect {
    let w = (content + VALUE_PADDING).min(control.w);
    Rect::new(control.right() - w, control.y, w, control.h)
}

fn display_version(version: &str) -> String {
    match version.split_once("-beta.") {
        Some((base, number)) => format!("v{base} Beta {number}"),
        None => format!("v{version}"),
    }
}

/// 描述当前运行的构建，避免将 Intel 兼容版本误标成 Apple Silicon 版本。
pub fn platform_label() -> String {
    platform(std::env::consts::OS, std::env::consts::ARCH)
}

fn platform(os: &str, arch: &str) -> String {
    let system = match os {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        _ if arch == "wasm32" => return "Web".to_owned(),
        other => other,
    };
    let cpu = match (os, arch) {
        ("macos", "aarch64") => "Apple Silicon",
        ("macos", "x86_64") => "Intel",
        (_, "aarch64") => "ARM64",
        (_, "x86_64") => "x64",
        (_, other) => other,
    };
    format!("{system} · {cpu}")
}

/// 复制和诊断信息保留可直接查找发布记录的原始版本号。
pub fn version_label() -> String {
    format!(
        "v{} · {}",
        plinth_version::diagnostic_version(),
        platform_label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_labels_distinguish_builds_without_changing_release_ids() {
        assert_eq!(display_version("0.1.0-beta.5"), "v0.1.0 Beta 5");
        assert_eq!(display_version("1.2.0"), "v1.2.0");
        assert_eq!(
            display_version("0.1.0-beta.5 (424 · abc)"),
            "v0.1.0 Beta 5 (424 · abc)"
        );
        assert_eq!(
            about_value(Setting::Version),
            Some(display_version(&plinth_version::display_version()))
        );
        assert!(version_label().contains(&plinth_version::diagnostic_version()));
        assert_eq!(platform("macos", "aarch64"), "macOS · Apple Silicon");
        assert_eq!(platform("macos", "x86_64"), "macOS · Intel");
        assert_eq!(platform("windows", "x86_64"), "Windows · x64");
        assert_eq!(platform("linux", "aarch64"), "Linux · ARM64");
        assert!(version_label().contains(plinth_version::VERSION));
    }

    #[test]
    fn docs_url_follows_external_locale_language() {
        use plinth_i18n::Locale;
        assert!(use_zh_docs_for(Locale::ZhCn, None));
        assert!(!use_zh_docs_for(Locale::EnUs, None));
        assert!(!use_zh_docs_for(Locale::ZhCn, Some("ja-JP")));
        assert!(!use_zh_docs_for(Locale::ZhCn, Some("fr-FR")));
        assert!(use_zh_docs_for(Locale::EnUs, Some("zh-TW")));
        assert!(use_zh_docs_for(Locale::EnUs, Some("zh")));
        assert!(use_zh_docs_for(Locale::EnUs, Some("zh_Hant")));
        assert!(!use_zh_docs_for(Locale::EnUs, Some("zha")));
    }
}
