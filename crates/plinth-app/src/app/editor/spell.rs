//! 源码模式拼写检查与输入时自动更正常见英文拼写错误。

use std::ops::Range;

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_i18n::t;
use plinth_richtext::{InputRulePlan, spell};

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceSpellIssue {
    pub(crate) start_char: usize,
    pub(crate) end_char: usize,
    pub(crate) start_byte: usize,
    pub(crate) end_byte: usize,
    pub(crate) word: String,
}

#[derive(Default)]
pub(crate) struct SourceSpellState {
    pub(crate) cache_key: Option<(DocumentId, u64, u64)>,
    pub(crate) visible_doc: Option<DocumentId>,
    pub(crate) issues: Vec<SourceSpellIssue>,
}

const COMMON_TYPOS: &[(&str, &str)] = &[
    ("accomodate", "accommodate"),
    ("acheive", "achieve"),
    ("acknowledgement", "acknowledgment"),
    ("acquiantance", "acquaintance"),
    ("adn", "and"),
    ("adress", "address"),
    ("allready", "already"),
    ("alot", "a lot"),
    ("amature", "amateur"),
    ("appartment", "apartment"),
    ("apparantly", "apparently"),
    ("appearence", "appearance"),
    ("arguement", "argument"),
    ("assasination", "assassination"),
    ("basicly", "basically"),
    ("beacuse", "because"),
    ("becuase", "because"),
    ("begining", "beginning"),
    ("beleive", "believe"),
    ("belive", "believe"),
    ("bizzare", "bizarre"),
    ("buisness", "business"),
    ("calender", "calendar"),
    ("catagory", "category"),
    ("cemetary", "cemetery"),
    ("changable", "changeable"),
    ("cheif", "chief"),
    ("collegue", "colleague"),
    ("comming", "coming"),
    ("commitee", "committee"),
    ("completly", "completely"),
    ("concensus", "consensus"),
    ("copywrite", "copyright"),
    ("definate", "definite"),
    ("definately", "definitely"),
    ("desparate", "desperate"),
    ("develope", "develop"),
    ("differance", "difference"),
    ("dilema", "dilemma"),
    ("disapear", "disappear"),
    ("docuemnt", "document"),
    ("documnet", "document"),
    ("ediotr", "editor"),
    ("embarass", "embarrass"),
    ("enviroment", "environment"),
    ("existance", "existence"),
    ("exmaple", "example"),
    ("experiance", "experience"),
    ("familar", "familiar"),
    ("finaly", "finally"),
    ("florescent", "fluorescent"),
    ("foriegn", "foreign"),
    ("foward", "forward"),
    ("freind", "friend"),
    ("fucntion", "function"),
    ("funciton", "function"),
    ("glamourous", "glamorous"),
    ("goverment", "government"),
    ("grammer", "grammar"),
    ("gratefull", "grateful"),
    ("gaurd", "guard"),
    ("happend", "happened"),
    ("helo", "hello"),
    ("hllo", "hello"),
    ("hte", "the"),
    ("humourous", "humorous"),
    ("idiosyncracy", "idiosyncrasy"),
    ("immediatly", "immediately"),
    ("incidently", "incidentally"),
    ("independant", "independent"),
    ("indispensible", "indispensable"),
    ("intresting", "interesting"),
    ("irresistable", "irresistible"),
    ("keybaord", "keyboard"),
    ("knowlege", "knowledge"),
    ("langauge", "language"),
    ("liason", "liaison"),
    ("libary", "library"),
    ("lisence", "license"),
    ("maintenence", "maintenance"),
    ("manuever", "maneuver"),
    ("markdwon", "markdown"),
    ("millenium", "millennium"),
    ("miniscule", "minuscule"),
    ("mispell", "misspell"),
    ("mispelled", "misspelled"),
    ("neccessary", "necessary"),
    ("necesary", "necessary"),
    ("nieghbor", "neighbor"),
    ("noticable", "noticeable"),
    ("occurence", "occurrence"),
    ("occured", "occurred"),
    ("occuring", "occurring"),
    ("omision", "omission"),
    ("orignal", "original"),
    ("parrallel", "parallel"),
    ("passtime", "pastime"),
    ("pavillion", "pavilion"),
    ("persistant", "persistent"),
    ("posession", "possession"),
    ("prefered", "preferred"),
    ("priviledge", "privilege"),
    ("proccess", "process"),
    ("profesional", "professional"),
    ("programing", "programming"),
    ("promiss", "promise"),
    ("publically", "publicly"),
    ("realy", "really"),
    ("recieve", "receive"),
    ("recieved", "received"),
    ("reccommend", "recommend"),
    ("refered", "referred"),
    ("relavant", "relevant"),
    ("relevent", "relevant"),
    ("rememeber", "remember"),
    ("repitition", "repetition"),
    ("resistence", "resistance"),
    ("restaraunt", "restaurant"),
    ("rythm", "rhythm"),
    ("scedule", "schedule"),
    ("sentance", "sentence"),
    ("seperate", "separate"),
    ("seperated", "separated"),
    ("sieze", "seize"),
    ("similiar", "similar"),
    ("sincerly", "sincerely"),
    ("speach", "speech"),
    ("speling", "spelling"),
    ("spellign", "spelling"),
    ("succesful", "successful"),
    ("sucess", "success"),
    ("supercede", "supersede"),
    ("suprise", "surprise"),
    ("taht", "that"),
    ("teh", "the"),
    ("tendancy", "tendency"),
    ("therefor", "therefore"),
    ("thier", "their"),
    ("tommorow", "tomorrow"),
    ("tounge", "tongue"),
    ("truely", "truly"),
    ("tyop", "typo"),
    ("unfortunatly", "unfortunately"),
    ("untill", "until"),
    ("wierd", "weird"),
    ("wiht", "with"),
    ("windwo", "window"),
    ("wrold", "world"),
    ("writting", "writing"),
];

fn lookup_common_typo(word: &str) -> Option<&'static str> {
    let lower = word.to_ascii_lowercase();
    COMMON_TYPOS
        .iter()
        .find(|&&(typo, fix)| typo == lower && fix != typo)
        .map(|&(_, fix)| fix)
}

fn match_case(original: &str, correction: &str) -> String {
    let mut orig_chars = original.chars();
    let Some(first_orig) = orig_chars.next() else {
        return correction.to_owned();
    };
    if first_orig.is_ascii_uppercase() && orig_chars.any(|c| c.is_ascii_lowercase()) {
        let mut corr_chars = correction.chars();
        if let Some(first_corr) = corr_chars.next() {
            let mut out = String::with_capacity(correction.len());
            out.push(first_corr.to_ascii_uppercase());
            out.push_str(corr_chars.as_str());
            return out;
        }
    }
    correction.to_owned()
}

fn should_skip_auto_correct(word: &str, custom_dict: &[String]) -> bool {
    if word.len() < 2 {
        return true;
    }
    if word.chars().all(|c| !c.is_ascii_lowercase()) {
        return true;
    }
    if word.chars().skip(1).any(|c| c.is_ascii_uppercase()) {
        return true;
    }
    spell::is_whitelisted_word(word, custom_dict)
}

fn auto_correct_word(word: &str, custom_dict: &[String]) -> Option<String> {
    if should_skip_auto_correct(word, custom_dict) {
        return None;
    }
    lookup_common_typo(word).map(|fix| match_case(word, fix))
}

fn dict_hash(config: &plinth_config::Config) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    if let Some(dict) = &config.markdown_spell_check_dictionary {
        dict.hash(&mut h);
    }
    h.finish()
}

impl App {
    /// 当前激活文档是否支持源码/排版英文拼写检查（仅可编辑 Markdown 或纯文本文档，且非超大文件）。
    pub(in crate::app) fn spell_checkable_document(&self) -> bool {
        self.editor.active().is_some_and(|doc| {
            doc.edits_text()
                && !doc.is_large()
                && doc.readonly_reason().is_none()
                && (doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                    || matches!(doc.highlighter.language().id, "markdown" | "text"))
        })
    }

    pub(in crate::app) fn clear_source_spell_issues(&mut self) {
        self.source_spell.cache_key = None;
        self.source_spell.visible_doc = None;
        self.source_spell.issues.clear();
    }

    pub(crate) fn refresh_source_spell_issues(&mut self, force_visible: bool) {
        if self.markdown_live() || !self.spell_checkable_document() {
            if self.source_spell.visible_doc.is_some() {
                self.clear_source_spell_issues();
            }
            return;
        }
        let enabled = self.config.markdown_spell_check == Some(true);
        if !force_visible && !enabled {
            if self.source_spell.visible_doc.is_some() {
                self.clear_source_spell_issues();
            }
            return;
        }
        let Some(doc) = self.editor.active() else {
            self.clear_source_spell_issues();
            return;
        };
        let key = (doc.id, doc.revision, dict_hash(&self.config));
        if self.source_spell.cache_key == Some(key) && self.source_spell.visible_doc == Some(doc.id)
        {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            self.clear_source_spell_issues();
            return;
        };
        let source = rope.to_string();
        let custom_dict = self
            .config
            .markdown_spell_check_dictionary
            .clone()
            .unwrap_or_default();
        let mut issues = Vec::new();
        for (range, word) in spell::extract_prose_words(&source) {
            if spell::is_whitelisted_word(word, &custom_dict)
                || spell::is_known_english_word(word, &custom_dict)
            {
                continue;
            }
            #[cfg(all(target_os = "macos", not(test)))]
            if self
                .preview
                .markdown
                .spell_cache
                .is_correct(word, &custom_dict)
            {
                continue;
            }
            let start_char = rope.byte_to_char(range.start.min(rope.len_bytes()));
            let end_char = rope.byte_to_char(range.end.min(rope.len_bytes()));
            issues.push(SourceSpellIssue {
                start_char,
                end_char,
                start_byte: range.start,
                end_byte: range.end,
                word: word.to_owned(),
            });
        }
        self.source_spell.cache_key = Some(key);
        self.source_spell.visible_doc = Some(doc.id);
        self.source_spell.issues = issues;
    }

    pub(in crate::app) fn check_spelling_now_source(&mut self) {
        if !self.spell_checkable_document() {
            return;
        }
        if self.config.markdown_spell_check != Some(true) {
            self.config.markdown_spell_check = Some(true);
            self.save_config();
        }
        self.source_spell.cache_key = None;
        self.refresh_source_spell_issues(true);
        let count = self.source_spell.issues.len();
        if count == 0 {
            self.flash(t!("spell-check-clean"));
            self.request_redraw();
            return;
        }
        let caret = self.editor.active().map_or(0, |d| d.selection.head);
        let target_start = self
            .source_spell
            .issues
            .iter()
            .find(|issue| issue.start_char > caret)
            .or_else(|| self.source_spell.issues.first())
            .map(|issue| issue.start_char);
        if let Some(pos) = target_start
            && let Some(doc) = self.editor.active_mut()
        {
            doc.collapse_selections();
            doc.goal_cell = None;
            doc.selection = Selection::point(pos);
        }
        self.ensure_caret_visible();
        self.flash(t!("spell-check-found", count = count));
        self.request_redraw();
    }

    pub(in crate::app) fn source_spell_issue_at_caret(
        &self,
        doc_id: DocumentId,
    ) -> Option<(Range<usize>, String)> {
        if self.source_spell.visible_doc != Some(doc_id) {
            return None;
        }
        let doc = self.editor.document(doc_id)?;
        let caret = doc.selection.head;
        self.source_spell
            .issues
            .iter()
            .find(|issue| issue.start_char <= caret && caret <= issue.end_char)
            .map(|issue| (issue.start_byte..issue.end_byte, issue.word.clone()))
    }

    /// 当用户键入词尾分隔符时，规划两步可撤销的自动更正拼写事务。
    pub(in crate::app) fn plan_auto_correct_rule(
        &self,
        rope: &ropey::Rope,
        selection: Selection,
        leaf: Option<&plinth_richtext::LiveLeaf>,
        boundary: &str,
    ) -> Option<InputRulePlan> {
        if !self.spell_auto_correct() {
            return None;
        }
        Self::plan_dictionary_correction(
            rope,
            selection,
            leaf,
            boundary,
            self.config
                .markdown_spell_check_dictionary
                .as_deref()
                .unwrap_or(&[]),
        )
    }

    /// 只使用传入的词典，不读取活动文档或应用设置。
    pub(in crate::app) fn plan_dictionary_correction(
        rope: &ropey::Rope,
        selection: Selection,
        leaf: Option<&plinth_richtext::LiveLeaf>,
        boundary: &str,
        custom_dict: &[String],
    ) -> Option<InputRulePlan> {
        if !selection.is_empty() || !matches!(boundary, " " | "." | "," | "!" | "?" | ";" | ":") {
            return None;
        }
        if leaf.is_some_and(|l| !l.kind.uses_text_position()) {
            return None;
        }
        let caret_char = selection.head.min(rope.len_chars());
        if caret_char == 0 {
            return None;
        }
        let line_idx = rope.char_to_line(caret_char);
        let line_start_char = rope.line_to_char(line_idx);
        let mut word_start = caret_char;
        while word_start > line_start_char {
            let ch = rope.char(word_start - 1);
            if ch.is_ascii_alphabetic() {
                word_start -= 1;
            } else {
                break;
            }
        }
        if caret_char - word_start < 2 {
            return None;
        }
        if word_start > line_start_char {
            let prev = rope.char(word_start - 1);
            if prev == '_' || prev.is_ascii_digit() || prev == '\\' {
                return None;
            }
        }
        let caret_byte = rope.char_to_byte(caret_char);
        let word_start_byte = rope.char_to_byte(word_start);
        let line_start_byte = rope.char_to_byte(line_start_char);
        let doc_text = rope.to_string();
        let line_end_byte = doc_text[line_start_byte..]
            .find('\n')
            .map_or(doc_text.len(), |rel| line_start_byte + rel);
        let line_str = doc_text[line_start_byte..line_end_byte].trim_end_matches('\r');
        let rel_caret = (caret_byte - line_start_byte).min(line_str.len());
        if !plinth_richtext::inline_context(line_str, rel_caret).is_prose() {
            return None;
        }
        let ranges = plinth_richtext::cjk::protected_ranges(&doc_text);
        if ranges
            .iter()
            .any(|r| word_start_byte < r.end && r.start < caret_byte)
        {
            return None;
        }
        let word = rope.slice(word_start..caret_char).to_string();
        let corrected = auto_correct_word(&word, custom_dict)?;
        if corrected == word {
            return None;
        }

        let boundary_chars = boundary.chars().count();
        let after_raw = caret_char + boundary_chars;
        let raw = Transaction::new(
            vec![Change {
                start: caret_char,
                removed: String::new(),
                inserted: boundary.to_owned(),
            }],
            selection,
            Selection::point(after_raw),
            EditKind::Typing,
        );
        let removed = format!("{word}{boundary}");
        let inserted = format!("{corrected}{boundary}");
        let after_transform = word_start + inserted.chars().count();
        let transform = Transaction::new(
            vec![Change {
                start: word_start,
                removed,
                inserted,
            }],
            Selection::point(after_raw),
            Selection::point(after_transform),
            EditKind::Other,
        );
        Some(InputRulePlan { raw, transform })
    }
}
