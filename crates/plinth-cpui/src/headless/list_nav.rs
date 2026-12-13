//! 列表键盘步进（单步、翻页、禁用项跳过、闭环/钳位）与连续键入跳转（Typeahead）原语。

/// 默认连续键入匹配重置间隔（毫秒）。
const DEFAULT_TYPEAHEAD_TIMEOUT_MS: u64 = 800;

/// 按步长 `delta` 在长度为 `len` 的列表中移动高亮索引，自动跳过所有 `is_disabled` 项。
///
/// - `loop_focus == true` 时越过首尾自动绕回（用于菜单、补全列表、对话框 Tab 环）；
/// - `loop_focus == false` 时在首尾可用项处停止（用于文件搜索列表、翻页跳转）；
/// - 若列表为空或全部条目均被禁用，返回 `None`。
pub fn step_index(
    current: Option<usize>,
    delta: isize,
    len: usize,
    loop_focus: bool,
    is_disabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let first_enabled = (0..len).find(|&i| !is_disabled(i))?;
    let last_enabled = (0..len).rfind(|&i| !is_disabled(i))?;

    if delta == 0 {
        return match current {
            Some(i) if i < len && !is_disabled(i) => Some(i),
            _ => Some(first_enabled),
        };
    }

    let forward = delta > 0;
    let abs = delta.unsigned_abs();

    if loop_focus {
        if abs == 1 {
            let start = match current {
                Some(c) if c < len => {
                    if forward {
                        (c + 1) % len
                    } else {
                        (c + len - 1) % len
                    }
                }
                _ if forward => 0,
                _ => len - 1,
            };
            return (0..len)
                .map(|k| {
                    if forward {
                        (start + k) % len
                    } else {
                        (start + len - (k % len)) % len
                    }
                })
                .find(|&i| !is_disabled(i));
        }
        let base = current.filter(|&c| c < len).unwrap_or(0) as isize;
        let target = (base + delta).rem_euclid(len as isize) as usize;
        return (0..len)
            .map(|k| {
                if forward {
                    (target + k) % len
                } else {
                    (target + len - (k % len)) % len
                }
            })
            .find(|&i| !is_disabled(i));
    }

    if abs == 1 {
        let Some(c) = current.filter(|&c| c < len) else {
            return Some(if forward { first_enabled } else { last_enabled });
        };
        let found = if forward {
            ((c + 1)..len).find(|&i| !is_disabled(i))
        } else {
            (0..c).rev().find(|&i| !is_disabled(i))
        };
        return found.or_else(|| {
            if !is_disabled(c) {
                Some(c)
            } else {
                Some(if forward { last_enabled } else { first_enabled })
            }
        });
    }

    let base = current.filter(|&c| c < len).unwrap_or(0);
    if forward {
        let target = base.saturating_add(abs).min(len - 1);
        (0..=target)
            .rev()
            .find(|&i| !is_disabled(i))
            .or(Some(first_enabled))
    } else {
        let target = base.saturating_sub(abs);
        (target..len)
            .find(|&i| !is_disabled(i))
            .or(Some(last_enabled))
    }
}

/// 按当前键入文本 `query` 从列表中查找下一个匹配项并跳过禁用条目。
///
/// - 当 `query` 为单个字符时，从当前索引的下一位开始绕回查找，实现连按同一字母循环切换；
/// - 当 `query` 为多字符前缀时，从当前索引开始绕回查找，使当前已高亮且仍匹配扩展前缀的行保持不变。
pub fn find_typeahead_match(
    current: Option<usize>,
    query: &str,
    len: usize,
    matches: impl Fn(usize, &str) -> bool,
    is_disabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    if len == 0 || query.is_empty() {
        return None;
    }
    let start = match current {
        Some(c) if c < len && query.chars().count() == 1 => (c + 1) % len,
        Some(c) if c < len => c,
        _ => 0,
    };
    (0..len)
        .map(|offset| (start + offset) % len)
        .find(|&i| !is_disabled(i) && matches(i, query))
}

/// 可在弹出菜单、选择器、命令面板与文件列表间共用的无渲染列表导航状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListNavState {
    /// 当前高亮条目下标。
    pub highlighted: Option<usize>,
    /// 最近一次连续键入累计的小写匹配前缀。
    pub query: String,
    /// 上次有效键入发生的时间戳（毫秒，由宿主单调时钟提供）。
    pub last_type_ms: u64,
    /// 两次键入相隔超过该毫秒数后自动重置 `query`。
    pub typeahead_timeout_ms: u64,
}

impl Default for ListNavState {
    fn default() -> Self {
        Self::new()
    }
}

impl ListNavState {
    /// 创建带默认 800ms 键入超时的空列表导航状态。
    pub fn new() -> Self {
        Self::with_timeout(DEFAULT_TYPEAHEAD_TIMEOUT_MS)
    }

    /// 创建指定键入超时间隔（毫秒）的列表导航状态。
    pub fn with_timeout(typeahead_timeout_ms: u64) -> Self {
        Self {
            highlighted: None,
            query: String::new(),
            last_type_ms: 0,
            typeahead_timeout_ms,
        }
    }

    /// 清空累计的连续键入前缀。
    pub fn reset_typeahead(&mut self) {
        self.query.clear();
    }

    /// 将当前高亮索引按 `delta` 步进并更新 `self.highlighted`。
    pub fn move_by(
        &mut self,
        delta: isize,
        len: usize,
        loop_focus: bool,
        is_disabled: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        self.highlighted = step_index(self.highlighted, delta, len, loop_focus, is_disabled);
        self.highlighted
    }

    /// 跳到列表首个或最后一个可用条目（`Home` / `End`）。
    pub fn move_edge(
        &mut self,
        to_end: bool,
        len: usize,
        is_disabled: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        self.highlighted = if len == 0 {
            None
        } else if to_end {
            (0..len).rfind(|&i| !is_disabled(i))
        } else {
            (0..len).find(|&i| !is_disabled(i))
        };
        self.highlighted
    }

    /// 列表长度或禁用集合变化后，将当前高亮钳位至有效索引。
    pub fn clamp(&mut self, len: usize, is_disabled: impl Fn(usize) -> bool) -> Option<usize> {
        self.highlighted = step_index(self.highlighted, 0, len, false, is_disabled);
        self.highlighted
    }

    /// 处理一次字符键入：累计前缀（超时则重开）、不区分大小写匹配并支持连按同一字符循环。
    pub fn on_char<'a>(
        &mut self,
        ch: char,
        now_ms: u64,
        len: usize,
        label_at: impl Fn(usize) -> &'a str,
        is_disabled: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        if ch.is_control() || len == 0 {
            return None;
        }
        if !self.query.is_empty()
            && now_ms.saturating_sub(self.last_type_ms) >= self.typeahead_timeout_ms
        {
            self.query.clear();
        }
        for lower in ch.to_lowercase() {
            self.query.push(lower);
        }
        self.last_type_ms = now_ms;

        let prefix_hit = find_typeahead_match(
            self.highlighted,
            &self.query,
            len,
            |i, q| label_at(i).to_lowercase().starts_with(q),
            &is_disabled,
        );
        if let Some(hit) = prefix_hit {
            self.highlighted = Some(hit);
            return Some(hit);
        }

        // 若连按同一个单字母（如 `b` -> `bb`）且没有双字母前缀条目，退回单字符循环匹配。
        let mut chars = self.query.chars();
        if let Some(first) = chars.next()
            && chars.next().is_some()
            && self.query.chars().all(|c| c == first)
        {
            let single = &self.query[..first.len_utf8()];
            if let Some(hit) = find_typeahead_match(
                self.highlighted,
                single,
                len,
                |i, q| label_at(i).to_lowercase().starts_with(q),
                &is_disabled,
            ) {
                self.query.truncate(first.len_utf8());
                self.highlighted = Some(hit);
                return Some(hit);
            }
        }
        None
    }
}
