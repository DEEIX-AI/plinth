//! View-specific decoration and context menu adapters for shared diagnoses.
use super::*;
use crate::app::editor::spell::{Key, suggestions};
use plinth_richtext::DecorationLayer;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpellContextMenu {
    key: Key,
    pub range: Range<usize>,
    pub word: String,
    pub suggestions: Vec<String>,
}

impl App {
    pub(in crate::app) fn clear_spell_layer(&mut self) {
        if self.preview.markdown.spell_deco_key.take().is_some() {
            self.preview
                .markdown
                .session
                .decorations
                .clear_layer(DecorationLayer::SpellCheck);
        }
    }

    pub(super) fn sync_spell_layer(&mut self, color: [u32; 4]) {
        if !self.markdown_live() || !self.spell_ready() {
            self.clear_spell_layer();
            return;
        }
        let Some((id, rev, generation)) = self.source_spell.cache_key else {
            return;
        };
        let key = (id, rev, generation, color);
        if self.preview.markdown.spell_deco_key == Some(key) {
            return;
        }
        let style = plinth_richtext::MarkStyle::WavyUnderline(self.palette.error.alpha(0.85));
        let marks: Vec<_> = self
            .source_spell
            .issues
            .iter()
            .enumerate()
            .map(|(idx, i)| {
                plinth_richtext::Decoration::mark(
                    plinth_richtext::DecorationId(super::decorations::SPELL_DECO_BASE + idx as u64),
                    DecorationLayer::SpellCheck,
                    plinth_richtext::ByteOffset::range(i.start_byte..i.end_byte),
                    style.clone(),
                )
            })
            .collect();
        self.preview
            .markdown
            .session
            .decorations
            .replace_layer(DecorationLayer::SpellCheck, marks);
        self.preview.markdown.spell_deco_key = Some(key);
    }

    pub(in crate::app) fn spell_menu(
        &self,
        range: Range<usize>,
        word: String,
    ) -> Option<SpellContextMenu> {
        Some(SpellContextMenu {
            key: self.source_spell.cache_key?,
            range,
            suggestions: suggestions(&word),
            word,
        })
    }

    pub(in crate::app) fn valid_spell_menu(&self, menu: &SpellContextMenu) -> bool {
        self.spell_ready()
            && self.spell_key() == Some(menu.key)
            && self
                .editor
                .active()
                .and_then(|doc| doc.text().rope())
                .and_then(|r| r.get_byte_slice(menu.range.clone()))
                .is_some_and(|s| s == menu.word.as_str())
    }

    pub(in crate::app) fn replace_misspelled_word(
        &mut self,
        menu: &SpellContextMenu,
        replacement: &str,
    ) {
        if !self.valid_spell_menu(menu) {
            self.refresh_source_spell_issues(false);
            return;
        }
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return;
        };
        let range = rope.byte_to_char(menu.range.start)..rope.byte_to_char(menu.range.end);
        let live = self.markdown_live();
        if !self.replace_markdown_source(
            plinth_richtext::CharOffset::range(range),
            replacement,
            None,
            false,
        ) {
            return;
        }
        if live {
            self.finish_live_edit();
        }
        self.refresh_source_spell_issues(false);
        self.reset_blink();
        self.request_redraw();
    }

    pub(in crate::app) fn add_spell_dictionary_word(&mut self, word: &str) {
        let trimmed = word.trim();
        if trimmed.is_empty() {
            return;
        }
        let previous = self.config.markdown_spell_check_dictionary.clone();
        let dict = self
            .config
            .markdown_spell_check_dictionary
            .get_or_insert_with(Vec::new);
        if dict.iter().any(|w| w.eq_ignore_ascii_case(trimmed)) {
            return;
        }
        dict.push(trimmed.to_owned());
        if !self.try_save_config() {
            self.config.markdown_spell_check_dictionary = previous;
            return;
        }
        self.invalidate_spelling();
        self.refresh_source_spell_issues(false);
        self.request_redraw();
    }
}
