//! 首次设置与普通开始页共用命中表和窗口布局。
use super::*;
use crate::app::{SetupAction, SetupPage};
use crate::layout::settings::{THEME_CHOICES, language_label};
use plinth_i18n::LocaleChoice;

type Hits = plinth_cpui::HitMap<StartAction>;

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, page: SetupPage) -> Hits {
    let mut hits = Hits::new();
    let clip = app.layout.editor;
    let width = (clip.w - 32.).min(WIDTH);
    if width < 36. || clip.h < 40. {
        return hits;
    }
    let x = (clip.x + (clip.w - width) * 0.5).round();
    let appearance = page == SetupPage::Appearance;
    let rows = if appearance { 10.25 } else { 8. };
    let preview = appearance && clip.h >= 402.;
    let header = clip.h >= rows * 32. + (if preview { 96. } else { 0. }) + 68.;
    let extra = (if preview { 96. } else { 0. }) + if header { 68. } else { 0. };
    let h = ((clip.h - extra) / rows).min(32.);
    let mut y = (clip.y + (clip.h - rows * h - extra) * 0.42).round();
    if header {
        draw_brand_header(app, frame, x, y, width, clip);
        y += 68.;
    }
    let p = &app.palette;
    let mut button =
        |frame: &mut Frame<'_>, row: Rect, label: &str, action: SetupAction, primary: bool| {
            let hovered = app.shell_hovered(row, clip);
            let selected = primary && !matches!(action, SetupAction::Next | SetupAction::Personal);
            let fill = if selected {
                p.tint_accent(if hovered {
                    TintTier::Hover
                } else {
                    TintTier::Soft
                })
            } else if primary {
                p.accent_fill
            } else {
                p.tint_neutral(if hovered {
                    TintTier::Hover
                } else {
                    TintTier::Subtle
                })
            };
            frame.rect_clipped(row, fill, p.bar_radius, clip);
            let text = ellipsize(frame, label, app.fonts.ui, (row.w - 8.).max(0.));
            let left = row.x + (row.w - frame.measure(FontKind::Ui, app.fonts.ui, &text)) * 0.5;
            ui_text(
                frame,
                app,
                left,
                row,
                &text,
                if selected {
                    p.accent
                } else if primary {
                    p.text_on_accent
                } else {
                    p.text
                },
                row.intersect(clip),
            );
            hits.push(row.intersect(clip), StartAction::Setup(action));
        };
    use SetupAction::*;
    match page {
        SetupPage::Appearance => {
            let size = app.markdown_base_size();
            if preview {
                let card = Rect::new(x, y, width, 80.);
                frame.rect_clipped(card, p.tint_neutral(TintTier::Subtle), p.bar_radius, clip);
                let inner = Rect::new(x + 14., y, width - 28., 80.).intersect(clip);
                frame.text_faux(
                    FontKind::Body,
                    Faux {
                        bold: true,
                        italic: false,
                        weight: Some(600),
                    },
                    size * 1.23,
                    x + 14.,
                    y + 31.,
                    t!("workspace-setup-sample"),
                    p.text,
                    inner,
                );
                frame.text(
                    FontKind::Body,
                    size,
                    x + 14.,
                    y + 60.,
                    t!("workspace-setup-body"),
                    p.text,
                    inner,
                );
                y += 96.;
            }
            let mut group = |title: &str, choices: &[(&str, SetupAction, bool)]| {
                ui_text_small(
                    frame,
                    app,
                    x,
                    Rect::new(x, y, width, h * 0.8),
                    title,
                    p.text_muted,
                    clip,
                );
                y += h * 0.8;
                let step = (width + 4.) / choices.len().max(1) as f32;
                for (i, &(label, action, selected)) in choices.iter().enumerate() {
                    button(
                        frame,
                        Rect::new(x + i as f32 * step, y, step - 4., h),
                        label,
                        action,
                        selected,
                    );
                }
                y += h * 1.45;
            };
            group(
                t!("settings-language"),
                &LocaleChoice::ALL.map(|choice| {
                    (
                        language_label(choice),
                        Language(choice),
                        app.config.language.unwrap_or_default() == choice,
                    )
                }),
            );
            group(
                t!("settings-theme"),
                &THEME_CHOICES
                    .map(|(choice, label)| (label(), Theme(choice), app.theme.choice == choice)),
            );
            let themes = plinth_theme::builtin_themes()
                .iter()
                .enumerate()
                .filter(|(_, theme)| theme.variant(p.dark).is_some())
                .map(|(index, theme)| {
                    (
                        theme.meta.name.as_str(),
                        Style(index),
                        app.theme.active.meta.id == theme.meta.id,
                    )
                })
                .collect::<Vec<_>>();
            group(t!("settings-section-theme"), &themes);
            let auto = app.config.markdown_custom_font_size == Some(false)
                || app.config.markdown_font_size.is_none();
            group(
                t!("settings-markdown-font-size"),
                &[
                    (None, t!("settings-theme-auto")),
                    (Some(14), "14"),
                    (Some(16), "16"),
                    (Some(18), "18"),
                ]
                .map(|(px, label)| {
                    (
                        label,
                        Size(px),
                        px.map_or(auto, |px| !auto && size == f32::from(px)),
                    )
                }),
            );
            let w = (width - 8.) * 0.5;
            button(
                frame,
                Rect::new(x, y, w, h),
                t!("workspace-setup-skip"),
                Skip,
                false,
            );
            button(
                frame,
                Rect::new(x + w + 8., y, w, h),
                t!("workspace-setup-next"),
                Next,
                true,
            );
        }
        SetupPage::Workspace => {
            ui_text(
                frame,
                app,
                x,
                Rect::new(x, y, width, h),
                t!("workspace-setup-where"),
                p.text,
                clip,
            );
            y += h * 1.45;
            for (label, action) in [
                (t!("workspace-setup-personal"), Personal),
                (t!("workspace-setup-folder"), Folder),
                (t!("workspace-setup-write"), Write),
            ] {
                button(
                    frame,
                    Rect::new(x, y, width, h * 1.2),
                    label,
                    action,
                    action == Personal,
                );
                y += h * 1.55;
            }
            button(
                frame,
                Rect::new(x, y + h * 0.5, width.min(112.), h),
                t!("workspace-setup-back"),
                Back,
                false,
            );
        }
    }
    hits
}
