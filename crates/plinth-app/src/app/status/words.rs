//! 状态栏上 Markdown 文档的字数：整篇的字数，有选区时另有选中部分的字数。
//!
//! 在后台数（`plinth_preview::markdown::words`），按文档、版本和选区缓存：打字时不在界面线程上
//! 读整篇，结果出来之前显示上一次的数。

use std::sync::mpsc;

use super::*;

/// 数字数的依据：文档、版本和选区（字符位置，没有选区时为 0..0）。
type Key = (DocumentId, u64, usize, usize);
/// 数完的结果：依据、整篇的字数、选中部分的字数。
type Counted = (Key, usize, usize);
/// 后台字数统计通道消息：`(显示口径结果, 标准阅读词数)`。
type WordResult = (Counted, usize);

/// 大文档连续编辑时限制全篇统计的频率，停笔后也会在约定时间统计最终版本。
const RECOUNT_BYTES: usize = 128 * 1024;
const RECOUNT_INTERVAL: Duration = Duration::from_millis(120);

/// 字数的缓存和正在进行的计数。
pub(crate) struct Words {
    /// 最近一次数完的结果。
    pub(in crate::app) done: Option<Counted>,
    /// 用于估算阅读时长的标准词数缓存 `(文档, 版本, 词数)`（始终按 `Unit::Words` 统计）。
    pub(in crate::app) read_done: Option<(DocumentId, u64, usize)>,
    /// 正在数的依据。
    running: Option<Key>,
    /// 此文档下一次允许全篇统计的时间。只改选区时无需等待。
    next_full: Option<(DocumentId, Instant)>,
    /// 有新版本在等待统计时才唤醒事件循环。
    pending: Option<Instant>,
    /// 当前计数使用的统计口径；变更时清空旧缓存。
    unit: plinth_config::WordCountUnit,
    results: (mpsc::Sender<WordResult>, mpsc::Receiver<WordResult>),
}

/// 根据标准词数统一估算预计阅读分钟数（状态栏与文档信息弹窗共用）。
pub(crate) fn reading_minutes(words: usize) -> usize {
    words.div_ceil(300).max(1)
}

impl Default for Words {
    fn default() -> Self {
        Self {
            done: None,
            read_done: None,
            running: None,
            next_full: None,
            pending: None,
            unit: plinth_config::WordCountUnit::default(),
            results: mpsc::channel(),
        }
    }
}

impl App {
    /// 当前生效的字数统计口径。
    pub(crate) fn word_count_unit(&self) -> plinth_config::WordCountUnit {
        self.config.ui_word_count_unit.unwrap_or_default()
    }

    /// 将配置的统计口径转换为 Markdown 计数单元。
    pub(crate) fn markdown_word_unit(&self) -> plinth_preview::markdown::words::Unit {
        match self.word_count_unit() {
            plinth_config::WordCountUnit::Words => plinth_preview::markdown::words::Unit::Words,
            plinth_config::WordCountUnit::Characters => {
                plinth_preview::markdown::words::Unit::Characters
            }
            plinth_config::WordCountUnit::CharactersWithSpaces => {
                plinth_preview::markdown::words::Unit::CharactersWithSpaces
            }
        }
    }

    /// 设置状态栏和文档统计的字数统计单位并写回配置。
    pub(in crate::app) fn set_word_count_unit(&mut self, unit: plinth_config::WordCountUnit) {
        self.config.ui_word_count_unit = Some(unit);
        self.save_config();
        self.track_words();
        self.request_redraw();
    }

    /// 当前文档要数字数时的依据：Markdown 文本文档，不是按需读取的大文件。
    fn words_key(&self) -> Option<Key> {
        let doc = self.editor.active()?;
        if doc.preview_kind() != Some(plinth_editor::PreviewKind::Markdown)
            || !doc.holds_file_text()
            || doc.is_large()
        {
            return None;
        }
        let (from, to) = match doc.selection.is_empty() {
            true => (0, 0),
            false => (doc.selection.from(), doc.selection.to()),
        };
        Some((doc.id, doc.revision, from, to))
    }

    /// 每帧绘制之前调用：当前文档的字数过期、又没有在数时交给后台数。
    pub(in crate::app) fn track_words(&mut self) {
        self.track_words_at(Instant::now());
    }

    /// 到期时重新读取当前文档、版本和选区。即使停笔后没有重绘也会统计最后一次修改。
    pub(in crate::app) fn word_count_tick(&mut self, now: Instant) -> Option<Instant> {
        if self.status.words.pending.is_some_and(|at| at <= now) {
            self.track_words_at(now);
        }
        self.status.words.pending
    }

    pub(in crate::app) fn track_words_at(&mut self, now: Instant) {
        let unit = self.word_count_unit();
        if self.status.words.unit != unit {
            // 同时更换结果通道，避免旧口径的在途结果覆盖当前口径。
            self.status.words = Words {
                unit,
                read_done: self.status.words.read_done,
                ..Words::default()
            };
        }
        self.status.words.pending = None;
        let Some(key) = self.words_key() else {
            return;
        };
        let words = &mut self.status.words;
        if words.done.is_some_and(|(k, ..)| k == key) || words.running.is_some() {
            return;
        }
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()).cloned() else {
            return;
        };
        // 同一版本只换了选区时沿用整篇的字数。
        let known = (words.done)
            .filter(|((id, revision, ..), ..)| (*id, *revision) == (key.0, key.1))
            .map(|(_, total, _)| total);
        if known.is_none() {
            // 从上次开始统计时起算。连续输入不会不断延后截止时间。
            if rope.len_bytes() >= RECOUNT_BYTES {
                if let Some((id, at)) = words.next_full
                    && id == key.0
                    && now < at
                {
                    words.pending = Some(at);
                    return;
                }
                words.next_full = Some((key.0, now + RECOUNT_INTERVAL));
            } else {
                words.next_full = None;
            }
        }
        let known_read = (words.read_done)
            .filter(|(id, revision, _)| (*id, *revision) == (key.0, key.1))
            .map(|(_, _, read_words)| read_words);
        words.running = Some(key);
        let sender = words.results.0.clone();
        let md_unit = self.markdown_word_unit();
        self.spawn_then(BackgroundJob::Counted, move || {
            let (_, _, from, to) = key;
            let len = rope.len_chars();
            let total = known.unwrap_or_else(|| {
                plinth_preview::markdown::words::count_unit(rope.chunks(), md_unit)
            });
            let read_words = known_read.unwrap_or_else(|| {
                if md_unit == plinth_preview::markdown::words::Unit::Words {
                    total
                } else {
                    plinth_preview::markdown::words::count(rope.chunks())
                }
            });
            let selected = match (from.min(len), to.min(len)) {
                (a, b) if a < b => {
                    plinth_preview::markdown::words::count_unit(rope.slice(a..b).chunks(), md_unit)
                }
                _ => 0,
            };
            let _ = sender.send(((key, total, selected), read_words));
        });
    }

    /// 收下后台数好的字数；当前文档又变了时接着数。
    pub(in crate::app) fn poll_words(&mut self) {
        while let Ok((result, read_words)) = self.status.words.results.1.try_recv() {
            if self.status.words.running == Some(result.0) {
                self.status.words.running = None;
            }
            self.status.words.read_done = Some((result.0.0, result.0.1, read_words));
            self.status.words.done = Some(result);
        }
        self.track_words();
        self.request_redraw();
    }

    /// 状态栏上的字数：当前 Markdown 文档数过时为 `Some`，内容是（整篇，选中部分）。
    ///
    /// 新的结果出来之前显示这个文档上一次的结果。
    pub(crate) fn word_count(&self) -> Option<(usize, usize)> {
        let (id, ..) = self.words_key()?;
        let ((done, ..), total, selected) = self.status.words.done?;
        (done == id).then_some((total, selected))
    }

    /// 当前 Markdown 文档按标准词数统计的总量（供阅读时长计算使用）。
    pub(crate) fn read_word_count(&self) -> Option<usize> {
        let (id, ..) = self.words_key()?;
        let (done, _, read_words) = self.status.words.read_done?;
        (done == id).then_some(read_words)
    }
}
