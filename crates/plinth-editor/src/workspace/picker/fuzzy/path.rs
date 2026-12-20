//! 文件名、扩展名和目录的组合匹配。高亮位置统一转换为相对路径中的字符下标。

use super::{IndexedFile, MatchKind, MatchRank, Pattern, Scratch, Terms, fold};

impl Pattern {
    pub(super) fn file(
        &self,
        file: IndexedFile<'_>,
        title_only: bool,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        let query = &self.whole.phrase.text;
        if query.is_empty() || (title_only && query.contains('/')) {
            return None;
        }
        let prefix = file.path.strip_suffix(file.name)?;
        let parts = file
            .name
            .rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty());
        let name = self.basename.as_ref().unwrap_or(&self.whole);
        let mut title = parts.map_or(file.name, |(stem, _)| stem);
        let mut suffix = 0;
        if let Some(ext) = &self.extension {
            // 保留版本号和多重后缀的字面查询，如 foo.tar 命中 foo.tar.gz。
            if let Some((_, actual)) = parts
                && actual.chars().map(fold).eq(ext.chars())
            {
                suffix = ext.chars().count() + 1;
            } else if self.directories.is_empty() {
                return self.literal_name(file, prefix, scratch);
            } else {
                return None;
            }
        } else if name.phrase.text.contains('.') {
            title = file.name;
        }
        if !self.directories.is_empty() {
            return self.explicit_path(prefix, title, name, suffix, scratch);
        }
        if let Some(rank) = name.score(title, scratch) {
            mark_title(scratch, prefix, title, suffix);
            return Some(rank);
        }
        if title_only {
            return None;
        }
        scratch.marks.clear();
        if !name.words.is_empty() {
            return Self::path_words(prefix, title, name, suffix, scratch);
        }
        if parts.is_some_and(|(_, ext)| ext.eq_ignore_ascii_case(query)) {
            let end = file.path.chars().count();
            scratch.marks.extend(end - query.chars().count()..end);
            return Some(MatchRank {
                kind: MatchKind::Extension,
                cost: 0,
            });
        }
        // 单个词只有完整命中目录名才列出其下的文件，避免短拼音命中整棵目录。
        let mut offset = 0;
        for dir in prefix.split_terminator('/') {
            if dir.chars().map(fold).eq(query.chars()) {
                let at = prefix[..offset].chars().count();
                scratch.marks.extend(at..at + dir.chars().count());
                return Some(MatchRank {
                    kind: MatchKind::Path,
                    cost: at as u32,
                });
            }
            offset += dir.len() + 1;
        }
        None
    }

    fn path_words(
        prefix: &str,
        title: &str,
        name: &Terms,
        suffix: usize,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        // 空格分开的词不限定先后，可以分别落在目录与文件名上。
        let mut rank = MatchRank {
            kind: MatchKind::Words,
            cost: 0,
        };
        let mut in_name = false;
        for word in &name.words {
            let part = if let Some(r) = scratch.segment(word, title, prefix) {
                in_name = true;
                r
            } else {
                let mut dir = prefix.trim_end_matches('/');
                loop {
                    if dir.is_empty() {
                        return None;
                    }
                    let (parent, last) = dir.rsplit_once('/').unwrap_or(("", dir));
                    if let Some(r) = scratch.segment(word, last, &dir[..dir.len() - last.len()]) {
                        break r;
                    }
                    dir = parent;
                }
            };
            rank.include(part);
        }
        if !in_name {
            rank.kind = MatchKind::Path;
        }
        mark_suffix(scratch, prefix, title, suffix);
        scratch.finish_marks();
        Some(rank)
    }

    fn literal_name(
        &self,
        file: IndexedFile<'_>,
        prefix: &str,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        scratch.prepare(file.name);
        let query = &self.whole.phrase.text;
        let at = scratch.lower.find(query)?;
        let start = prefix.chars().count() + scratch.lower[..at].chars().count();
        scratch.marks.clear();
        scratch.marks.extend(start..start + query.chars().count());
        Some(MatchRank {
            kind: MatchKind::Contains,
            cost: at as u32,
        })
    }

    fn explicit_path(
        &self,
        prefix: &str,
        title: &str,
        name: &Terms,
        suffix: usize,
        scratch: &mut Scratch,
    ) -> Option<MatchRank> {
        let mut rank = if name.phrase.text.is_empty() {
            scratch.marks.clear();
            MatchRank {
                kind: MatchKind::Path,
                cost: 0,
            }
        } else {
            let result = name.score(title, scratch)?;
            mark_title(scratch, prefix, title, suffix);
            result
        };
        // 用斜杠时目录必须相邻、顺序一致，并且紧贴文件名。
        let mut dir = prefix.trim_end_matches('/');
        for term in self.directories.iter().rev() {
            let (parent, last) = dir.rsplit_once('/').unwrap_or(("", dir));
            let part = scratch.segment(term, last, &dir[..dir.len() - last.len()])?;
            rank.include(part);
            dir = parent;
        }
        scratch.finish_marks();
        Some(rank)
    }
}

fn mark_title(scratch: &mut Scratch, prefix: &str, title: &str, suffix: usize) {
    let offset = prefix.chars().count();
    for pos in &mut scratch.marks {
        *pos += offset;
    }
    mark_suffix(scratch, prefix, title, suffix);
}

fn mark_suffix(scratch: &mut Scratch, prefix: &str, title: &str, suffix: usize) {
    if suffix > 0 {
        let at = prefix.chars().count() + title.chars().count();
        scratch.marks.extend(at..at + suffix);
    }
}
