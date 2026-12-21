//! 跨来源排序。文件索引负责文件内部的相关性，面板负责不同结果的优先级与数量。

use super::{LIMIT, QuickHit};
use plinth_editor::{MatchKind, MatchRank};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Source {
    File,
    Metadata(super::names::Label),
    Recent,
    Workspace,
    Setting,
    Command,
}

#[derive(Clone, Copy)]
pub(super) struct Candidate {
    pub hit: QuickHit,
    pub rank: MatchRank,
    pub source: Source,
    pub recency: usize,
}

impl Candidate {
    // 命令始终排在文件名之后。其余结果先比较命中类型，再比较来源、代价和访问顺序。
    fn order(&self) -> (bool, MatchKind, Source, u32, usize) {
        (
            self.source == Source::Command,
            self.rank.kind,
            self.source,
            self.rank.cost,
            self.recency,
        )
    }
}

#[derive(Default)]
pub(super) struct RankedHits {
    pub primary: Vec<QuickHit>,
    pub paths: Vec<QuickHit>,
    pub extensions: Vec<QuickHit>,
}

impl RankedHits {
    pub fn select(mut candidates: Vec<Candidate>) -> Self {
        // 相同分数保留文件索引或历史记录的原始顺序。
        candidates.sort_by_key(Candidate::order);
        let mut result = Self::default();
        let mut settings = 3;
        let mut commands = 2;
        let mut workspaces = 3;
        for candidate in candidates {
            let remaining = match candidate.source {
                Source::Command => Some(&mut commands),
                Source::Setting => Some(&mut settings),
                Source::Workspace => Some(&mut workspaces),
                Source::File | Source::Recent | Source::Metadata(_) => None,
            };
            if let Some(slots) = remaining {
                if *slots == 0 {
                    continue;
                }
                *slots -= 1;
            }
            match candidate.rank.kind {
                MatchKind::Path => result.paths.push(candidate.hit),
                MatchKind::Extension => result.extensions.push(candidate.hit),
                _ => result.primary.push(candidate.hit),
            }
            if result.primary.len() == LIMIT {
                break;
            }
        }
        result
    }
}
