//! Render a diagram with the same layout and static painter as the viewer.
//! One instance belongs to a single document. Plain notes load no fonts here.
use crate::{Colors, Cx, Env, Memo, TextDirection, paint};
use plinth_render::{Color, FontSet, FontSystem, Rect, Renderer};
use std::collections::{HashMap, HashSet};

/// Per-document font cache and raster budgets for static readers.
#[derive(Default)]
pub struct DiagramRenderer {
    fonts: std::cell::OnceCell<Option<FontSystem>>,
    attempts: usize,
    pixels: usize,
}

impl DiagramRenderer {
    /// Return RGBA8, or let the reader keep the source when fonts, diagram
    /// support or resource budgets do not allow a useful image.
    pub fn render(&mut self, source: &str) -> Option<(u32, u32, Vec<u8>)> {
        if self.attempts >= 8 || source.len() > 4096 || source.lines().count() > 96 {
            return None;
        }
        self.attempts += 1;
        let fonts = self
            .fonts
            .get_or_init(|| FontSystem::new(FontSet::default(), 0).ok())
            .as_ref()?;
        let surface = Color::hex(0xffffff);
        let ink = Color::hex(0x242629);
        let accent = Color::hex(0x1665ad);
        let (items, w, h) = {
            let mut cx = Cx {
                fonts: &mut fonts.measurer(),
                base: 16.,
                line_height: 1.5,
                paragraph_gap: 0.,
                first_line_indent: 0.,
                letter_spacing: 0.,
                body_weight: None,
                text_direction: TextDirection::Auto,
                token: &|_| ink,
                token_style: None,
                surface,
                accent,
                colors: Colors::new(ink, Color::hex(0x606c77), accent, false),
                style: &plinth_theme::TypesetStyle::BUILTIN,
                dark: false,
                images: &(),
                image_path: &|_| None,
                missing_image: None,
                wanted: Vec::new(),
                memo: &mut Memo::default(),
                toggled: &HashSet::new(),
                text: String::new(),
                chars: 0,
                raw: None,
                drawer: None,
                in_property_panel: false,
                cell: None,
                preedit: false,
                line_numbers: false,
                code_tab_width: 4,
                tall: f32::INFINITY,
                horizontal_scroll: false,
                repeat: 0,
                table_widths: None,
                base_embeds: None,
                toggles: HashMap::new(),
                mermaid_toggle_override: None,
            };
            let env = Env {
                color: ink,
                depth: 0,
                strike: false,
                allow_first_line_indent: false,
                in_list: false,
            };
            cx.diagram_alone(source, 1., false, env)?
        };
        if !(0.0..=2048.).contains(&w) || !(0.0..=2048.).contains(&h) {
            return None;
        }
        let (width, height) = (w.ceil() + 24., h.ceil() + 24.);
        let pixels = width as usize * height as usize * 4;
        if pixels > 4_000_000 || self.pixels + pixels > 8_000_000 {
            return None;
        }
        self.pixels += pixels;
        let mut renderer =
            Renderer::offscreen_with_font_system(width, height, 2., surface, fonts.clone());
        renderer.draw(|frame| {
            let clip = Rect::new(0., 0., width, height);
            frame.rect(clip, surface);
            paint::paint_static_items(
                frame,
                &items,
                (12., 12.),
                clip,
                paint::StaticPaintOptions {
                    cull_y: false,
                    cull_pad: 0.,
                    draw_vectors: true,
                    checkbox: None,
                },
                |_, _, _, _| {},
            );
        });
        let image = renderer.image()?;
        let mut rgba = Vec::new();
        image.write_rgba(&mut rgba);
        Some((image.width, image.height, rgba))
    }
}
