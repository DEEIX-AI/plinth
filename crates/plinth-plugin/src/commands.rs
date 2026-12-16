//! 手动执行的本机命令。只接受能直接表示为程序和参数数组的声明。
use crate::{
    Package,
    fields::{Schema, Values, supports_input, supports_setting},
};
use plinth_config::plugin::{
    Command, CommandOutput, CommandSave, CommandStdin, ContextVariable as C, Platform, Reference,
    permits_direct, references, substitute,
};
use plinth_config::plugin::{When, whole_reference};
use plinth_ext::{ExtensionsState, PermissionGrant, Tier};
use std::path::{Path, PathBuf};

/// 从磁盘读取用户实际授权的状态。格式损坏、版本不兼容或链接均拒绝。
///
/// # Errors
/// 读取或解析失败时返回错误，文件不存在则按未授权处理。
pub fn read_state(path: &Path) -> std::io::Result<ExtensionsState> {
    let m = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ExtensionsState::default()),
        other => other?,
    };
    if !m.is_file() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let state: ExtensionsState = serde_json::from_slice(&std::fs::read(path)?)?;
    if state.schema_version != ExtensionsState::default().schema_version {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(state)
}

/// 在磁盘仍与本窗口一致时保存授权，避免覆盖其它窗口的撤销。
///
/// # Errors
/// 无法写入时返回错误。文件已变更则返回 `false`。
pub fn save_state(
    path: &Path,
    before: &ExtensionsState,
    after: &ExtensionsState,
) -> std::io::Result<bool> {
    // 原子替换只能防止半份文件。桌面窗口和 CLI 还必须串行检查并提交同一份快照。
    let Some(_lock) =
        plinth_config::WorkspaceLayout::try_acquire_lock_at(&path.with_extension("json.lock"))?
    else {
        return Ok(false);
    };
    let data = after.to_json_pretty()?;
    plinth_config::files::write_atomic_bytes_if(path, data.as_bytes(), || {
        read_state(path).is_ok_and(|s| s == *before)
    })
}

/// 调用现场。由宿主先排除远端路径。
#[derive(Clone, Copy, Default)]
pub struct Context<'a> {
    /// 本机工作区。
    pub project: Option<&'a Path>,
    /// 当前本机文档。
    pub file: Option<&'a Path>,
    /// 当前语言标识。
    pub language: Option<&'a str>,
    /// 主光标行号，从一开始。
    pub line: Option<usize>,
    /// 主选区不为空。
    pub selected: bool,
}

/// 展开后供用户确认的调用。参数逐项传递，不拼成命令行。
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Invocation {
    /// 在宿主 PATH 中查找的程序名。
    pub program: String,
    /// 每项均为独立参数。
    pub args: Vec<String>,
    /// 本机工作目录。
    pub cwd: PathBuf,
}

impl Package {
    /// 可以在本机手动调用的命令。无法完整执行的声明留给后续宿主。
    pub fn local_commands(&self) -> impl Iterator<Item = &Command> {
        let m = &self.manifest;
        m.commands.iter().filter(|cmd| {
            let w = &cmd.when;
            let program = &cmd.run.command;
            let args = &cmd.run.args;
            self.supported()
                && self.tier() == Tier::L1
                && cmd.platforms.contains(Platform::LOCAL)
                && crate::tools::valid_program(program)
                && permits_direct(&m.permissions, program, args, cfg!(windows))
                && cmd.run.env.is_empty()
                && cmd.save == CommandSave::None
                && cmd.problem_patterns.is_empty()
                && cmd.requires.is_empty()
                && m.requires.is_empty()
                && matches!(
                    cmd.output,
                    CommandOutput::Notify
                        | CommandOutput::NotifyPlain
                        | CommandOutput::ReplaceSelection
                        | CommandOutput::Insert
                        | CommandOutput::ReplaceDocument
                )
                && w.settings.iter().flatten().all(|(k, _)| {
                    m.settings
                        .iter()
                        .any(|s| s.key == *k && supports_setting(s))
                })
                && w.values.is_none()
                && w.git_hosts.is_none()
                && w.remote != Some(true)
                && w.platforms.is_none_or(|p| p.contains(Platform::LOCAL))
                && w.project_files.iter().flatten().all(|s| !s.contains('*'))
                && cmd.fields().flat_map(references).all(|(_, r)| match r {
                    Some(Reference::Setting(k)) => {
                        m.settings.iter().any(|s| s.key == k && supports_setting(s))
                    }
                    Some(Reference::Input(k)) => {
                        m.inputs.iter().any(|i| i.key == k && supports_input(i))
                    }
                    r => matches!(
                        r,
                        None | Some(Reference::Context(
                            C::FilePath
                                | C::FileDir
                                | C::FileName
                                | C::FileStem
                                | C::FileLine
                                | C::ProjectRoot
                                | C::HostOs
                                | C::HostArch
                        ))
                    ),
                })
        })
    }

    /// 安装默认不授权 L1。停用或换包后不能复用旧授权。
    pub fn enabled(&self, state: &ExtensionsState) -> bool {
        self.can_activate()
            && match &self.grant {
                Some(hash) => state.is_l1_enabled(&self.manifest.id, hash),
                None => state.is_l0_enabled(&self.manifest.id),
            }
    }

    /// 启停当前包，授权指纹必须来自用户实际审阅的版本。
    ///
    /// # Errors
    /// 宿主不支持、缺少授权或审阅时的包与当前版本不同时拒绝启用。
    pub fn set_enabled(
        &self,
        state: &mut ExtensionsState,
        on: bool,
        reviewed: Option<&str>,
    ) -> Result<(), String> {
        let id = &self.manifest.id;
        if on && (!self.can_activate() || self.grant.as_deref() != reviewed) {
            return Err(format!("plugin {id} unavailable or grant required"));
        }
        state.grants.remove(id);
        if on && let Some(hash) = &self.grant {
            state.grants.insert(
                id.clone(),
                PermissionGrant {
                    permissions_hash: hash.clone(),
                },
            );
        }
        state.set_enabled(id, on);
        Ok(())
    }
}

/// 计算当前宿主能够判断的所有可见性条件，不能判断的条件不放行。
pub fn matches_when(when: &When, ctx: Context<'_>, values: &Values) -> bool {
    let file = ctx.file;
    let name = file.and_then(Path::file_name).and_then(|f| f.to_str());
    let ext = file.and_then(Path::extension).and_then(|s| s.to_str());
    if when.remote == Some(true)
        || when.git_hosts.is_some()
        || when.platforms.is_some_and(|p| !p.contains(Platform::LOCAL))
        || !when.settings_hold(|k| values.settings.get(k))
        || !when.values_hold(|k| {
            values
                .inputs
                .get(k)
                .or_else(|| values.settings.get(k))
                .cloned()
        })
    {
        return false;
    }
    if when
        .languages
        .as_ref()
        .is_some_and(|list| !list.iter().any(|s| Some(s.as_str()) == ctx.language))
        || when.extensions.as_ref().is_some_and(|list| {
            !list
                .iter()
                .any(|s| ext.is_some_and(|e| s.eq_ignore_ascii_case(e)))
        })
        || when.file_names.as_ref().is_some_and(|list| {
            !list.iter().any(|s| {
                name.is_some_and(|n| {
                    if cfg!(windows) {
                        s.eq_ignore_ascii_case(n)
                    } else {
                        s == n
                    }
                })
            })
        })
    {
        return false;
    }
    when.project_files.as_ref().is_none_or(|files| {
        ctx.project.is_some_and(|root| {
            files
                .iter()
                .any(|p| !p.contains('*') && root.join(p).exists())
        })
    })
}

/// 展开当前文档、设置和已验证的输入。变量永远只能提供数据。
pub fn expand(text: &str, ctx: Context<'_>, values: &Values) -> Option<String> {
    let file = ctx.file;
    let name = file.and_then(Path::file_name).and_then(|f| f.to_str());
    substitute(text, |r| {
        Some(match r {
            Reference::Context(C::FileName) => name?.into(),
            Reference::Context(C::FilePath) => file?.to_str()?.into(),
            Reference::Context(C::FileDir) => file?.parent()?.to_str()?.into(),
            Reference::Context(C::FileStem) => file?.file_stem()?.to_str()?.into(),
            Reference::Context(C::FileLine) => ctx.line?.to_string(),
            Reference::Context(C::ProjectRoot) => ctx.project?.to_str()?.into(),
            Reference::Context(C::HostOs) => std::env::consts::OS.to_owned(),
            Reference::Context(C::HostArch) => std::env::consts::ARCH.to_owned(),
            other => values.text(other)?,
        })
    })
}

/// 无设置或输入的普通命令。
pub fn resolve(cmd: &Command, ctx: Context<'_>) -> Option<Invocation> {
    resolve_with(cmd, ctx, &Schema::default(), &Values::default())
}

/// 在显示确认之前逐项展开参数。任一必需输入缺失即放弃。
pub fn resolve_with(
    cmd: &Command,
    ctx: Context<'_>,
    schema: &Schema,
    values: &Values,
) -> Option<Invocation> {
    if !matches_when(&cmd.when, ctx, values)
        || (cmd.stdin == CommandStdin::Selection || cmd.output == CommandOutput::ReplaceSelection)
            && !ctx.selected
    {
        return None;
    }
    let file = ctx.file;
    let expand = |s: &str| expand(s, ctx, values);
    let base = ctx.project.or_else(|| file?.parent())?;
    let cwd = match &cmd.run.cwd {
        Some(dir) => base.join(expand(dir)?),
        None => base.to_path_buf(),
    };
    if !cwd.is_absolute() {
        return None;
    }
    let mut args = Vec::new();
    for arg in &cmd.run.args {
        let expanded = match whole_reference(arg) {
            Some(Reference::Setting(k)) => schema.setting(k)?.arguments(values.settings.get(k)?),
            Some(Reference::Input(k)) => schema.input(k)?.arguments(values.inputs.get(k)?),
            _ => None,
        };
        if let Some(items) = expanded {
            args.extend(items)
        } else {
            args.push(expand(arg)?)
        }
    }
    Some(Invocation {
        program: cmd.run.command.clone(),
        args,
        cwd,
    })
}
