//! Markdown 英文拼写检查适配器：跨平台缓存检查结果，并在右键菜单中提供纠错建议与自定义词典。

use std::collections::HashMap;
use std::ops::Range;
use std::sync::mpsc;

use plinth_editor::DocumentId;
use plinth_richtext::spell;
use ropey::Rope;

use super::*;

/// 右键点击带有拼写波浪线标注的单词时收集的上下文，供菜单展示建议词与「添加到词典」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SpellContextMenu {
    /// 目标词在原文中的字节范围。
    pub range: Range<usize>,
    /// 原文中的拼写单词。
    pub word: String,
    /// 纠错建议列表（最多 5 条）。
    pub suggestions: Vec<String>,
}

/// 每个会话持有的单词级拼写结果缓存（以小写词形为键，自定义词典变更时清空）。
#[derive(Debug, Default)]
pub(crate) struct SpellCache {
    results: HashMap<String, bool>,
}

impl SpellCache {
    /// 清空已缓存的单词判断结果。
    pub(crate) fn clear(&mut self) {
        self.results.clear();
    }

    #[cfg(all(target_os = "macos", not(test)))]
    pub(in crate::app) fn is_correct(&mut self, word: &str, custom_dict: &[String]) -> bool {
        if spell::is_whitelisted_word(word, custom_dict) {
            return true;
        }
        let key = word.to_ascii_lowercase();
        if let Some(&cached) = self.results.get(&key) {
            return cached;
        }
        let ok = crate::macos::spell_is_word_correct(word);
        if self.results.len() >= 8192 {
            self.results.clear();
        }
        self.results.insert(key, ok);
        ok
    }
}

/// 后台拼写扫描结果：离线过滤内置词表与自定义词典后剩余的待确认单词区间。
pub(crate) struct SpellScanResult {
    pub(crate) key: (DocumentId, u64, u64, [u32; 4]),
    pub(crate) custom_dict: Vec<String>,
    pub(crate) candidates: Vec<(Range<usize>, String)>,
}

fn spell_key_parts(
    config: &plinth_config::Config,
    doc_id: DocumentId,
    doc_rev: u64,
    error_color: plinth_render::Color,
) -> (DocumentId, u64, u64, [u32; 4]) {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    if let Some(dict) = &config.markdown_spell_check_dictionary {
        dict.hash(&mut h);
    }
    let color = [
        error_color.r.to_bits(),
        error_color.g.to_bits(),
        error_color.b.to_bits(),
        error_color.a.to_bits(),
    ];
    (doc_id, doc_rev, h.finish(), color)
}

impl App {
    /// 立即对当前可编辑 Markdown 或纯文本文档触发一次英文拼写扫描并在完成后播报结果。
    pub(in crate::app) fn check_spelling_now(&mut self) {
        if !self.markdown_live() {
            if self.spell_checkable_document() {
                self.check_spelling_now_source();
            }
            return;
        }
        if self.config.markdown_spell_check != Some(true) {
            self.config.markdown_spell_check = Some(true);
            self.save_config();
        }
        self.preview.markdown.spell_cache.clear();
        self.preview.markdown.spell_deco_key = None;
        self.preview.markdown.spell_pending_key = None;
        self.preview.markdown.spell_rx = None;
        self.preview.markdown.spell_announce_result = true;

        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope().cloned() else {
            return;
        };
        let spell_key = spell_key_parts(&self.config, doc.id, doc.revision, self.palette.error);
        self.schedule_spell_scan(spell_key, rope);
        self.request_redraw();
    }

    pub(in crate::app) fn schedule_spell_scan(
        &mut self,
        key: (DocumentId, u64, u64, [u32; 4]),
        rope: Rope,
    ) {
        self.preview.markdown.spell_pending_key = Some(key);
        let custom_dict = self
            .config
            .markdown_spell_check_dictionary
            .clone()
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        self.preview.markdown.spell_rx = Some(rx);

        self.spawn_then(UserEvent::SpellScanned, move || {
            let source = rope.to_string();
            let mut candidates = Vec::new();
            for (range, word) in spell::extract_prose_words(&source) {
                if !spell::is_whitelisted_word(word, &custom_dict)
                    && !spell::is_known_english_word(word, &custom_dict)
                {
                    candidates.push((range, word.to_owned()));
                }
            }
            let _ = tx.send(SpellScanResult {
                key,
                custom_dict,
                candidates,
            });
        });
    }

    pub(in crate::app) fn poll_spell_scan(&mut self) {
        let Some(result) = self
            .preview
            .markdown
            .spell_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        else {
            return;
        };
        self.preview.markdown.spell_rx = None;
        if self.preview.markdown.spell_pending_key != Some(result.key) {
            return;
        }
        self.preview.markdown.spell_pending_key = None;

        if !(self.markdown_live() && self.config.markdown_spell_check == Some(true)) {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        if self.preview.markdown.doc != Some(doc.id) {
            return;
        }
        let current_key = spell_key_parts(&self.config, doc.id, doc.revision, self.palette.error);
        if current_key != result.key {
            return;
        }

        let color = self.palette.error.alpha(0.85);
        #[cfg(not(all(target_os = "macos", not(test))))]
        let _ = &result.custom_dict;
        let built: Vec<_> = result
            .candidates
            .into_iter()
            .filter(|(_, word)| {
                #[cfg(all(target_os = "macos", not(test)))]
                {
                    !self
                        .preview
                        .markdown
                        .spell_cache
                        .is_correct(word, &result.custom_dict)
                }
                #[cfg(not(all(target_os = "macos", not(test))))]
                {
                    let _ = word;
                    true
                }
            })
            .enumerate()
            .map(|(idx, (range, _))| {
                plinth_richtext::Decoration::mark(
                    plinth_richtext::DecorationId(super::decorations::SPELL_DECO_BASE + idx as u64),
                    plinth_richtext::DecorationLayer::SpellCheck,
                    plinth_richtext::ByteOffset::range(range),
                    plinth_richtext::MarkStyle::WavyUnderline(color),
                )
            })
            .collect();

        let issue_count = built.len();
        self.preview
            .markdown
            .session
            .decorations
            .replace_layer(plinth_richtext::DecorationLayer::SpellCheck, built);
        self.preview.markdown.spell_deco_key = Some(result.key);
        if std::mem::take(&mut self.preview.markdown.spell_announce_result) {
            if issue_count == 0 {
                self.flash(t!("spell-check-clean"));
            } else {
                self.flash(t!("spell-check-found", count = issue_count));
            }
        }
        self.request_redraw();
    }

    /// 为拼写错误单词返回至多 5 条纠正建议。
    pub(crate) fn spell_suggestions(&self, word: &str) -> Vec<String> {
        let custom_dict = self
            .config
            .markdown_spell_check_dictionary
            .as_deref()
            .unwrap_or(&[]);
        #[cfg(all(target_os = "macos", not(test)))]
        {
            let mac_guesses = crate::macos::spell_guesses(word, 5);
            if mac_guesses.is_empty() {
                spell::suggest_words(word, custom_dict, 5)
            } else {
                // 若自定义词典里有极相近的词，优先排在前面。
                let mut suggestions = spell::suggest_from_list(word, custom_dict, 5);
                for guess in mac_guesses {
                    if !suggestions.iter().any(|s| s.eq_ignore_ascii_case(&guess)) {
                        suggestions.push(guess);
                        if suggestions.len() >= 5 {
                            break;
                        }
                    }
                }
                suggestions.truncate(5);
                suggestions
            }
        }
        #[cfg(not(all(target_os = "macos", not(test))))]
        {
            spell::suggest_words(word, custom_dict, 5)
        }
    }

    /// 用建议词替换当前激活文档中 `range` 对应的拼写错误词，并请求刷新装饰层。
    pub(in crate::app) fn replace_misspelled_word(
        &mut self,
        range: Range<usize>,
        replacement: &str,
    ) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let len_bytes = rope.len_bytes();
        let start_b = range.start.min(len_bytes);
        let end_b = range.end.min(len_bytes).max(start_b);
        let start_c = rope.byte_to_char(start_b);
        let end_c = rope.byte_to_char(end_b);
        if !doc.fits_edit(start_c, end_c) {
            return;
        }
        let removed = rope.slice(start_c..end_c).to_string();
        let after = start_c + replacement.chars().count();
        let tx = plinth_core::Transaction::new(
            vec![plinth_core::Change {
                start: start_c,
                removed,
                inserted: replacement.to_owned(),
            }],
            doc.selection,
            plinth_core::Selection::point(after),
            plinth_core::EditKind::Other,
        );
        let live = self.markdown_live();
        if live {
            self.commit_live_transaction(tx, false);
            self.finish_live_edit();
        } else {
            if let Some(doc) = self.editor.active_mut() {
                doc.collapse_selections();
                doc.goal_cell = None;
                doc.apply(tx);
            }
            self.ensure_caret_visible();
        }
        self.preview.markdown.spell_deco_key = None;
        self.source_spell.cache_key = None;
        if !live {
            self.refresh_source_spell_issues(self.source_spell.visible_doc.is_some());
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 将单词加入用户拼写白名单词典、持久化配置并清除该词的拼写错误装饰。
    pub(in crate::app) fn add_spell_dictionary_word(&mut self, word: &str) {
        let trimmed = word.trim();
        if trimmed.is_empty() {
            return;
        }
        let dict = self
            .config
            .markdown_spell_check_dictionary
            .get_or_insert_with(Vec::new);
        if !dict.iter().any(|w| w.eq_ignore_ascii_case(trimmed)) {
            dict.push(trimmed.to_owned());
        }
        self.preview.markdown.spell_cache.clear();
        self.preview.markdown.spell_deco_key = None;
        self.source_spell.cache_key = None;
        if !self.markdown_live() && self.source_spell.visible_doc.is_some() {
            self.refresh_source_spell_issues(true);
        }
        self.save_config();
        self.request_redraw();
    }
}
