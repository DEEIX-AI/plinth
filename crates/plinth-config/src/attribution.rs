//! AI 归属 sidecar（`.plinth/attribution/<doc-id>.json`）与本机基线缓存的持久化。
//!
//! JSON 格式对齐 `docs/specs/workspace-spec.md` 与 `Agent Trace` 语义，读写过程限制单文件体积，
//! 解析失败或越界一律静默降级返回 `None`，绝不阻断正常打开或编辑 `.md` 文档。

use std::io::ErrorKind;
use std::path::Path;

use plinth_core::attribution::{
    AttributionMap, AttributionSpan, Contributor, ContributorKind, TextQuote,
};

use crate::files::write_atomic;
use crate::json::Json;
use crate::workspace::{MAX_SIDECAR_BYTES, WORKSPACE_SPEC_VERSION, WorkspaceLayout};

/// 单个文档在 `.plinth/attribution/` 中的 sidecar 持久化记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributionDocument {
    /// Sidecar 格式版本号（当前为 `1`）。
    pub version: u32,
    /// 相对于工作区根目录的 POSIX 路径。
    pub file: String,
    /// 对应 `.md` 正文内容的 64 位 `FNV-1a` 指纹（16 位小写十六进制）。
    pub fingerprint: String,
    /// 文档的归属区间映射表。
    pub map: AttributionMap,
}

impl AttributionDocument {
    /// 构建指定相对路径、正文内容与归属映射的文档记录。
    pub fn new(file: impl Into<String>, text: &str, map: AttributionMap) -> Self {
        Self {
            version: WORKSPACE_SPEC_VERSION,
            file: file.into(),
            fingerprint: AttributionMap::fingerprint(text),
            map,
        }
    }

    /// 序列化为对齐 `Agent Trace` 语义的 [`Json`] 对象。
    pub fn to_json(&self) -> Json {
        let spans = self.map.spans().iter().map(span_to_json).collect();
        Json::object([
            ("version", Json::Number(f64::from(self.version))),
            ("file", Json::String(self.file.clone())),
            ("fingerprint", Json::String(self.fingerprint.clone())),
            ("spans", Json::Array(spans)),
        ])
    }

    /// 从 [`Json`] 解析 sidecar 记录；格式无效或缺少必要字段时返回 `None`。
    pub fn from_json(value: &Json) -> Option<Self> {
        let root = value.as_object()?;
        let version = root
            .get("version")
            .and_then(Json::as_number)
            .and_then(to_u32)
            .filter(|&v| v == WORKSPACE_SPEC_VERSION)?;
        let file = root.get("file").and_then(Json::as_str)?.to_owned();
        let fingerprint = root.get("fingerprint").and_then(Json::as_str)?.to_owned();
        let spans_json = root.get("spans").and_then(Json::as_array)?;

        let mut spans = Vec::with_capacity(spans_json.len());
        for item in spans_json {
            if let Some(span) = span_from_json(item) {
                spans.push(span);
            }
        }

        Some(Self {
            version,
            file,
            fingerprint,
            map: AttributionMap::new(spans),
        })
    }

    /// 从工作区读取指定相对路径文档的归属记录；若磁盘正文已被外部工具修改，则自动通过
    /// `.plinth/cache/baselines/` 或 `TextQuote` 锚点重映射到 `current_text`。
    ///
    /// 文件不存在、超过 [`MAX_SIDECAR_BYTES`]、路径非法或内容损坏时返回 `None`。
    pub fn load_for_file(
        layout: &WorkspaceLayout,
        relative: &str,
        current_text: &str,
    ) -> Option<Self> {
        let norm = layout.normalize_relative(Path::new(relative))?;
        let sidecar_path = layout.attribution_path(&norm)?;
        let text = read_bounded_text(&sidecar_path)?;
        let json = Json::parse(&text)?;
        let mut doc = Self::from_json(&json)?;
        doc.file = norm.clone();

        let current_fp = AttributionMap::fingerprint(current_text);
        if doc.fingerprint != current_fp {
            if let Some(baseline) = Self::load_baseline(layout, &norm) {
                doc.map.remap_from_baseline(&baseline, current_text);
            } else {
                doc.map.remap_with_quotes(current_text);
            }
            doc.fingerprint = current_fp;
        }
        Some(doc)
    }

    /// 将归属映射与当前基线原子写入 `.plinth/attribution/` 与 `.plinth/cache/baselines/`。
    ///
    /// 当 `map` 为空时，自动清理已有 sidecar 与基线缓存，不保留空元数据文件。
    ///
    /// # Errors
    ///
    /// 路径非法/越界或磁盘写入失败时返回 `std::io::Error`。
    pub fn save_for_file(
        layout: &WorkspaceLayout,
        relative: &str,
        current_text: &str,
        map: &AttributionMap,
    ) -> std::io::Result<()> {
        let Some(norm) = layout.normalize_relative(Path::new(relative)) else {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "invalid workspace-relative path for attribution",
            ));
        };
        let Some(sidecar_path) = layout.attribution_path(&norm) else {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "invalid attribution sidecar path",
            ));
        };
        let Some(baseline_path) = layout.baseline_path(&norm) else {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "invalid attribution baseline path",
            ));
        };

        if map.is_empty() {
            remove_if_exists(&sidecar_path)?;
            remove_if_exists(&baseline_path)?;
            return Ok(());
        }

        layout.ensure_initialized()?;
        let mut normalized_map = map.clone();
        normalized_map.refresh_quotes(current_text);
        let doc = Self::new(norm, current_text, normalized_map);
        let mut encoded = doc.to_json().write(0);
        encoded.push('\n');
        write_atomic(&sidecar_path, &encoded)?;
        write_atomic(&baseline_path, current_text)?;
        Ok(())
    }

    /// 读取指定文档的本机基线缓存；不存在、越界或超限时返回 `None`。
    pub fn load_baseline(layout: &WorkspaceLayout, relative: &str) -> Option<String> {
        let baseline_path = layout.baseline_path(relative)?;
        read_bounded_text(&baseline_path)
    }

    /// 原子写入指定文档的本机基线缓存（供外部 Hook 在修改前快照）。
    ///
    /// # Errors
    ///
    /// 路径非法/越界或磁盘写入失败时返回 `std::io::Error`。
    pub fn save_baseline(
        layout: &WorkspaceLayout,
        relative: &str,
        text: &str,
    ) -> std::io::Result<()> {
        let Some(baseline_path) = layout.baseline_path(relative) else {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "invalid attribution baseline path",
            ));
        };
        layout.ensure_initialized()?;
        write_atomic(&baseline_path, text)
    }

    /// Migrates AI attribution sidecars and cached baselines when `from_rel` (file or folder)
    /// moves or is renamed to `to_rel`. Returns the number of migrated sidecar records.
    ///
    /// # Errors
    ///
    /// Returns an `std::io::Error` if writing the relocated sidecar or baseline fails.
    pub fn relocate_path(
        layout: &WorkspaceLayout,
        from_rel: &str,
        to_rel: &str,
    ) -> std::io::Result<usize> {
        let Some(from_norm) = layout.normalize_relative(Path::new(from_rel)) else {
            return Ok(0);
        };
        let Some(to_norm) = layout.normalize_relative(Path::new(to_rel)) else {
            return Ok(0);
        };
        if from_norm == to_norm {
            return Ok(0);
        }
        let attr_dir = layout.attribution_dir();
        let Ok(entries) = plinth_backend::fs::read_dir(&attr_dir) else {
            return Ok(0);
        };
        let from_prefix = format!("{from_norm}/");
        let mut migrated = 0usize;

        for entry in entries.flatten() {
            let old_sidecar = entry.path();
            if old_sidecar.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(raw) = read_bounded_text(&old_sidecar) else {
                continue;
            };
            let Some(json) = Json::parse(&raw) else {
                continue;
            };
            let Some(mut doc) = Self::from_json(&json) else {
                continue;
            };
            let Some(old_rel) = layout.normalize_relative(Path::new(&doc.file)) else {
                continue;
            };
            let new_rel = if old_rel == from_norm {
                to_norm.clone()
            } else if let Some(rest) = old_rel.strip_prefix(&from_prefix) {
                format!("{to_norm}/{rest}")
            } else {
                continue;
            };

            let Some(new_sidecar) = layout.attribution_path(&new_rel) else {
                continue;
            };
            doc.file = new_rel.clone();
            let mut encoded = doc.to_json().write(0);
            encoded.push('\n');
            layout.ensure_initialized()?;
            write_atomic(&new_sidecar, &encoded)?;
            if old_sidecar != new_sidecar {
                remove_if_exists(&old_sidecar)?;
            }

            if let (Some(old_base), Some(new_base)) = (
                layout.baseline_path(&old_rel),
                layout.baseline_path(&new_rel),
            ) && let Some(text) = read_bounded_text(&old_base)
            {
                write_atomic(&new_base, &text)?;
                if old_base != new_base {
                    remove_if_exists(&old_base)?;
                }
            }
            migrated += 1;
        }

        Ok(migrated)
    }
}

fn span_to_json(span: &AttributionSpan) -> Json {
    let mut contributor = vec![(
        "type",
        Json::String(span.contributor.kind.as_str().to_owned()),
    )];
    if let Some(agent) = &span.contributor.agent {
        contributor.push(("agent", Json::String(agent.clone())));
    }
    if let Some(model) = &span.contributor.model {
        contributor.push(("model", Json::String(model.clone())));
    }
    if let Some(vendor) = &span.contributor.vendor {
        contributor.push(("vendor", Json::String(vendor.clone())));
    }

    let mut fields = vec![
        ("start", Json::Number(span.start as f64)),
        ("end", Json::Number(span.end as f64)),
        ("contributor", Json::object(contributor)),
    ];
    if let Some(quote) = &span.quote {
        fields.push((
            "quote",
            Json::object([
                ("exact", Json::String(quote.exact.clone())),
                ("prefix", Json::String(quote.prefix.clone())),
                ("suffix", Json::String(quote.suffix.clone())),
            ]),
        ));
    }
    if let Some(conversation_id) = &span.conversation_id {
        fields.push(("conversationId", Json::String(conversation_id.clone())));
    }
    if let Some(updated_at) = &span.updated_at {
        fields.push(("updatedAt", Json::String(updated_at.clone())));
    }
    Json::object(fields)
}

fn span_from_json(value: &Json) -> Option<AttributionSpan> {
    let obj = value.as_object()?;
    let start = obj
        .get("start")
        .and_then(Json::as_number)
        .and_then(to_usize)?;
    let end = obj
        .get("end")
        .and_then(Json::as_number)
        .and_then(to_usize)?;
    if start >= end {
        return None;
    }

    let contrib_obj = obj.get("contributor").and_then(Json::as_object)?;
    let kind = contrib_obj
        .get("type")
        .and_then(Json::as_str)
        .and_then(ContributorKind::parse)?;
    let contributor = Contributor {
        kind,
        agent: contrib_obj
            .get("agent")
            .and_then(Json::as_str)
            .map(str::to_owned),
        model: contrib_obj
            .get("model")
            .and_then(Json::as_str)
            .map(str::to_owned),
        vendor: contrib_obj
            .get("vendor")
            .and_then(Json::as_str)
            .map(str::to_owned),
    }
    .with_inferred_vendor();

    let quote = obj.get("quote").and_then(Json::as_object).and_then(|q| {
        let exact = q.get("exact").and_then(Json::as_str)?.to_owned();
        if exact.is_empty() {
            return None;
        }
        let prefix = q
            .get("prefix")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned();
        let suffix = q
            .get("suffix")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned();
        Some(TextQuote {
            exact,
            prefix,
            suffix,
        })
    });

    let conversation_id = obj
        .get("conversationId")
        .and_then(Json::as_str)
        .map(str::to_owned);
    let updated_at = obj
        .get("updatedAt")
        .and_then(Json::as_str)
        .map(str::to_owned);

    Some(AttributionSpan {
        start,
        end,
        contributor,
        quote,
        conversation_id,
        updated_at,
    })
}

fn to_u32(value: f64) -> Option<u32> {
    (value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= f64::from(u32::MAX))
        .then_some(value as u32)
}

fn to_usize(value: f64) -> Option<usize> {
    (value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= usize::MAX as f64)
        .then_some(value as usize)
}

fn read_bounded_text(path: &Path) -> Option<String> {
    let meta = plinth_backend::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len > MAX_SIDECAR_BYTES as u64 {
        return None;
    }
    plinth_backend::fs::read_to_string(path).ok()
}

fn remove_if_exists(path: &Path) -> std::io::Result<()> {
    match plinth_backend::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests;
