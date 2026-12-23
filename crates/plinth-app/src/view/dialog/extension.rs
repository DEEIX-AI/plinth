//! Read-only catalog preview inside the standard settings dialog.
use super::*;
use crate::app::{
    CatalogView,
    dialog::{ExtensionPreview, PreviewSample},
};
use plinth_render::{Faux, FontKind};

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &DialogLayout,
    preview: &ExtensionPreview,
) -> ui::HitMap<DialogPart> {
    let p = &app.palette;
    let release = &preview.release;
    let x = layout.card.x + SETTINGS_PAD;
    let width = (layout.card.w - 2. * SETTINGS_PAD).max(0.);
    let close_x = layout.header.right() - 12. - BUTTON;
    let title = ellipsize(
        frame,
        &release.name,
        app.fonts.ui + 3.,
        (close_x - x - 12.).max(0.),
    );
    let header_hits = render_dialog_header(app, frame, layout.header, "");
    let title_row = Rect::new(
        x,
        layout.header.y + 6.,
        (close_x - x).max(0.),
        layout.header.h,
    );
    bold(app, frame, title_row, app.fonts.ui + 3., &title);

    let meta = Rect::new(x, layout.header.bottom() - 5., width, SETTINGS_DESC_LINE);
    let metadata = CatalogView::metadata(release);
    let text = ellipsize(frame, &metadata, app.fonts.ui_small, width);
    ui_text_small(frame, app, x, meta, &text, p.text_muted, meta);

    let source = Rect::new(x, layout.footer.y - 53., width, SETTINGS_DESC_LINE);
    for (i, value) in [&release.repository, &release.id].into_iter().enumerate() {
        let r = Rect::new(
            x,
            source.y + i as f32 * SETTINGS_DESC_LINE,
            width,
            SETTINGS_DESC_LINE,
        );
        let text = ellipsize(frame, value, app.fonts.ui_small, width);
        ui_text_small(frame, app, x, r, &text, p.text_muted, r);
    }
    let mut y = meta.bottom() + 12.;
    for line in &layout.body_lines {
        if y + SETTINGS_DESC_LINE > source.y {
            break;
        }
        let row = Rect::new(x, y, width, SETTINGS_DESC_LINE);
        ui_text(frame, app, x, row, line, p.text, row);
        y = row.bottom();
    }
    y += 14.;
    let room = source.y - y - 10.;
    match &preview.sample {
        Some(PreviewSample::Colors(colors)) if room >= 20. => {
            let w = ((width + 4.) / colors.len() as f32 - 4.).max(0.);
            for (i, color) in colors.iter().enumerate() {
                let swatch = Rect::new(x + i as f32 * (w + 4.), y, w, room.min(40.));
                frame.rounded(swatch, plinth_theme::Rgba::hex(*color), 5.);
            }
        }
        _ => {}
    }
    header_hits
}

fn bold(app: &App, frame: &mut Frame<'_>, rect: Rect, size: f32, text: &str) {
    let bold = Faux {
        bold: true,
        italic: false,
        weight: None,
    };
    frame.text_faux(
        FontKind::Ui,
        bold,
        size,
        rect.x,
        ui_baseline(app, rect, size),
        text,
        app.palette.text,
        rect,
    );
}
