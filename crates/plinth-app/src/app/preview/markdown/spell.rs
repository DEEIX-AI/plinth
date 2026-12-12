//! Markdown 英文拼写检查适配器：跨平台缓存检查结果，并在右键菜单中提供纠错建议与自定义词典。

use std::collections::HashMap;
use std::ops::Range;

use plinth_richtext::spell;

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

    fn is_correct(&mut self, word: &str, custom_dict: &[String]) -> bool {
        if spell::is_whitelisted_word(word, custom_dict) {
            return true;
        }
        let key = word.to_ascii_lowercase();
        if let Some(&cached) = self.results.get(&key) {
            return cached;
        }
        let ok = check_word_uncached(word, custom_dict);
        if self.results.len() >= 8192 {
            self.results.clear();
        }
        self.results.insert(key, ok);
        ok
    }
}

fn check_word_uncached(word: &str, custom_dict: &[String]) -> bool {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        if crate::macos::spell_is_word_correct(word) {
            return true;
        }
        spell::is_known_english_word(word, custom_dict)
    }
    #[cfg(not(all(target_os = "macos", not(test))))]
    {
        spell::is_known_english_word(word, custom_dict)
    }
}

impl App {
    /// 从源码提取拼写错误区间 `(字节范围, 原词)`，结果仅包含未通过校验的英文单词。
    pub(super) fn misspelled_ranges_in_source(&mut self, source: &str) -> Vec<Range<usize>> {
        let custom_dict = self
            .config
            .markdown_spell_check_dictionary
            .clone()
            .unwrap_or_default();
        let mut out = Vec::new();
        for (range, word) in spell::extract_prose_words(source) {
            if !self
                .preview
                .markdown
                .spell_cache
                .is_correct(word, &custom_dict)
            {
                out.push(range);
            }
        }
        out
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
        self.commit_live_transaction(tx, false);
        self.finish_live_edit();
        self.preview.markdown.spell_deco_key = None;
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
        self.save_config();
        self.request_redraw();
    }
}
