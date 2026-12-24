//! 联网的命令（`git`、`curl`、`wget`）跟随系统的代理设置。
//!
//! 这些命令只认代理的环境变量（`git` 还认 `http.proxy` 配置），不读系统设置里的代理；从图形界面
//! 启动的应用也常常没有这些环境变量。运行前读出系统的代理，命令的环境和本进程的环境里都没有代理
//! 变量时替它设上。

#![allow(
    clippy::disallowed_methods,
    reason = "local-only: reads local system proxy settings"
)]

use std::ffi::{OsStr, OsString};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use web_time::{Duration, Instant};

use crate::tools::shell::process;

/// 读取系统代理配置命令的超时时间（30 秒）。
const PROXY_TIMEOUT: Duration = Duration::from_secs(30);

/// 联网命令（检查更新、远程图片、Git）的代理策略。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ProxyMode {
    /// 跟随操作系统代理设置（环境变量已配置时优先尊重环境变量）。
    #[default]
    System,
    /// 直连，不读取也不注入系统代理。
    Direct,
    /// 使用指定的自定义代理地址（如 `127.0.0.1:7890`、`http://127.0.0.1:7890`、`socks5h://127.0.0.1:1080`）。
    Custom(String),
}

/// 当前生效的代理模式。
static MODE: Mutex<ProxyMode> = Mutex::new(ProxyMode::System);

/// 设定联网命令的代理策略。
pub fn set_proxy_mode(mode: ProxyMode) {
    *MODE.lock().unwrap_or_else(PoisonError::into_inner) = mode;
}

/// 返回当前生效的代理策略。
pub fn proxy_mode() -> ProxyMode {
    MODE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// 设定联网的命令是否跟随系统的代理设置（默认跟随）。
pub fn follow_system_proxy(follow: bool) {
    set_proxy_mode(if follow {
        ProxyMode::System
    } else {
        ProxyMode::Direct
    });
}

/// 按配置文件中的 `network.systemProxy` 与 `network.proxy` 推导出生效的代理模式。
pub fn mode_from_config(system_proxy: Option<bool>, custom_proxy: Option<&str>) -> ProxyMode {
    if let Some(raw) = custom_proxy.map(str::trim).filter(|s| !s.is_empty())
        && validate_custom_proxy(raw).is_some()
    {
        return ProxyMode::Custom(raw.to_owned());
    }
    if system_proxy == Some(false) {
        ProxyMode::Direct
    } else {
        ProxyMode::System
    }
}

/// 校验并规范化用户输入的自定义代理地址；不合法时返回 `None`。
///
/// 支持 `scheme://host[:port]`（协议限于 `http`、`https`、`socks4`、`socks4a`、`socks5`、`socks5h`）
/// 以及裸写的 `host:port`（如 `127.0.0.1:7890`，自动规范化为 `http://host:port`）。
pub fn validate_custom_proxy(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    if let Some((scheme, authority)) = trimmed.split_once("://") {
        let lower = scheme.to_ascii_lowercase();
        if !matches!(
            lower.as_str(),
            "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
        ) {
            return None;
        }
        let host_port = authority.split('/').next().unwrap_or("");
        let host_port = host_port.rsplit_once('@').map_or(host_port, |(_, h)| h);
        if !valid_authority(host_port, false) {
            return None;
        }
        return Some(trimmed.to_owned());
    }
    if !valid_authority(trimmed, true) {
        return None;
    }
    Some(format!("http://{trimmed}"))
}

fn valid_authority(authority: &str, require_port: bool) -> bool {
    if authority.is_empty() || authority.contains(['/', '\\', '?', '#']) {
        return false;
    }
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((host, tail)) = rest.split_once(']') else {
            return false;
        };
        if host.is_empty() {
            return false;
        }
        if tail.is_empty() {
            return !require_port;
        }
        let Some(port) = tail.strip_prefix(':') else {
            return false;
        };
        return port.parse::<u16>().is_ok_and(|p| p > 0);
    }
    if let Some((host, port)) = authority.split_once(':') {
        !host.is_empty() && !port.contains(':') && port.parse::<u16>().is_ok_and(|p| p > 0)
    } else {
        !require_port && !authority.is_empty()
    }
}

fn custom_proxy_vars(raw: &str) -> Vec<(&'static str, String)> {
    let Some(url) = validate_custom_proxy(raw) else {
        return Vec::new();
    };
    let is_socks = url
        .split_once("://")
        .is_some_and(|(scheme, _)| scheme.to_ascii_lowercase().starts_with("socks"));
    if is_socks {
        vec![("all_proxy", url.clone()), ("ALL_PROXY", url)]
    } else {
        vec![
            ("http_proxy", url.clone()),
            ("https_proxy", url.clone()),
            ("HTTP_PROXY", url.clone()),
            ("HTTPS_PROXY", url),
        ]
    }
}

/// 系统的代理设置中联网的命令用得上的部分。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct SystemProxy {
    /// 访问 `http://` 地址用的代理，写作 `主机:端口`。
    pub http: Option<String>,
    /// 访问 `https://` 地址用的代理，写作 `主机:端口`。
    pub https: Option<String>,
    /// SOCKS 代理，写作 `主机:端口`。
    pub socks: Option<String>,
    /// 不经过代理的主机。
    pub bypass: Vec<String>,
}

impl SystemProxy {
    /// 返回要为命令设上的环境变量；没有可用的代理时为空。
    ///
    /// 系统里的 HTTP、HTTPS 代理都是 HTTP 代理（只是分别用于两种地址），地址写 `http://`。只有
    /// SOCKS 代理时用 `socks5h://`，域名交给代理解析。
    pub fn vars(&self) -> Vec<(&'static str, String)> {
        let mut vars = Vec::new();
        if let Some(proxy) = &self.http {
            vars.push(("http_proxy", format!("http://{proxy}")));
        }
        if let Some(proxy) = &self.https {
            vars.push(("https_proxy", format!("http://{proxy}")));
        }
        if vars.is_empty()
            && let Some(proxy) = &self.socks
        {
            vars.push(("all_proxy", format!("socks5h://{proxy}")));
        }
        let bypass = no_proxy(&self.bypass);
        if !vars.is_empty() && !bypass.is_empty() {
            vars.push(("no_proxy", bypass));
        }
        vars
    }
}

/// 把系统的例外列表换成 `no_proxy` 的写法：逗号分隔的主机名、域名后缀或网段。
///
/// `*.example.com`、`*example.com` 去掉通配符成为后缀；地址前缀 `10.*`、`192.168.*` 和不完整的
/// 网段 `169.254/16` 补成完整的网段（见 [`network`]）。写不成 `no_proxy` 的条目（`172.2*`、
/// Windows 的 `<local>`）略去，这些地址仍经过代理。
fn no_proxy(bypass: &[String]) -> String {
    let hosts = bypass.iter().filter_map(|entry| {
        let entry = entry.trim();
        if let Some(network) = network(entry) {
            return Some(network);
        }
        let host = entry.trim_start_matches('*');
        let plain = !host.is_empty() && !host.contains(['*', '/', '<']);
        plain.then(|| host.to_owned())
    });
    hosts.collect::<Vec<_>>().join(",")
}

/// 把写成地址前缀的例外换成网段：`10.*` 是 `10.0.0.0/8`，`192.168.*` 是 `192.168.0.0/16`，
/// `169.254/16` 是 `169.254.0.0/16`。不是这两种写法时返回 `None`。
fn network(entry: &str) -> Option<String> {
    let (prefix, bits) = match entry.split_once('/') {
        Some((prefix, bits)) => (prefix, Some(bits.parse::<u8>().ok()?)),
        None => (entry.strip_suffix(".*")?, None),
    };
    let octets: Vec<u8> = (prefix.split('.').map(str::parse))
        .collect::<Result<_, _>>()
        .ok()?;
    if octets.is_empty() || octets.len() > 4 || (bits.is_none() && octets.len() == 4) {
        return None;
    }
    let bits = bits.unwrap_or(8 * octets.len() as u8);
    let mut address = [0u8; 4];
    address[..octets.len()].copy_from_slice(&octets);
    let [a, b, c, d] = address;
    Some(format!("{a}.{b}.{c}.{d}/{bits}"))
}

/// 解析 macOS `scutil --proxy` 的输出。
fn parse_scutil(text: &str) -> SystemProxy {
    let mut proxy = SystemProxy::default();
    let mut values = std::collections::HashMap::new();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once(" : ") else {
            continue;
        };
        // 例外列表的各项以序号为键。
        if key.parse::<u32>().is_ok() {
            proxy.bypass.push(value.to_owned());
        } else {
            values.insert(key, value);
        }
    }
    let read = |name: &str| {
        let on = values.get(format!("{name}Enable").as_str()) == Some(&"1");
        let host = values.get(format!("{name}Proxy").as_str()).filter(|_| on)?;
        let port = values.get(format!("{name}Port").as_str())?;
        Some(format!("{host}:{port}"))
    };
    proxy.http = read("HTTP");
    proxy.https = read("HTTPS");
    proxy.socks = read("SOCKS");
    proxy
}

/// 解析 Windows 注册表「Internet Settings」一项的 `reg query` 输出。
///
/// `ProxyServer` 写作 `主机:端口`（各种地址都用它），或者 `http=主机:端口;https=…;socks=…`。
fn parse_registry(text: &str) -> SystemProxy {
    let value = |name: &str| {
        text.lines().find_map(|line| {
            let mut parts = line.split_whitespace();
            (parts.next()? == name).then(|| parts.nth(1).unwrap_or_default().to_owned())
        })
    };
    let mut proxy = SystemProxy::default();
    let enabled = value("ProxyEnable").is_some_and(|v| v == "0x1");
    let Some(server) = value("ProxyServer").filter(|s| enabled && !s.is_empty()) else {
        return proxy;
    };
    if server.contains('=') {
        for part in server.split(';') {
            match part.split_once('=') {
                Some(("http", host)) => proxy.http = Some(host.to_owned()),
                Some(("https", host)) => proxy.https = Some(host.to_owned()),
                Some(("socks", host)) => proxy.socks = Some(host.to_owned()),
                _ => {}
            }
        }
    } else {
        proxy.http = Some(server.clone());
        proxy.https = Some(server);
    }
    let bypass = value("ProxyOverride").unwrap_or_default();
    proxy.bypass = bypass.split(';').map(str::to_owned).collect();
    proxy
}

/// 读出系统现在的代理设置；读不到时为 `None`。Linux 上没有统一的系统代理，约定用环境变量，
/// 不另外读取。
///
/// 经由 [`process::run`] 运行：Windows 上不弹出控制台窗口，卡住时与读取状态同样按时限结束，
/// 此时不设代理，命令照常运行。
fn system_proxy() -> Option<SystemProxy> {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("scutil");
        command.arg("--proxy");
        command
    } else if cfg!(windows) {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        let mut command = Command::new("reg");
        command.args(["query", key]);
        command
    } else {
        return None;
    };
    let cancel = process::Cancel::default();
    let output = process::run(&mut command, Vec::new(), PROXY_TIMEOUT, &cancel).ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    Some(if cfg!(windows) {
        parse_registry(&text)
    } else {
        parse_scutil(&text)
    })
}

/// 读到的系统代理保留多久：几个仓库依次推送、获取时只读一次；改了系统设置以后很快就用上。
const PROXY_FRESH: Duration = Duration::from_secs(10);

/// 最近一次读到的系统代理和读取的时刻。
static CACHED: Mutex<Option<(Instant, SystemProxy)>> = Mutex::new(None);

/// 系统的代理设置，[`PROXY_FRESH`] 之内复用上次读到的。
fn cached_proxy() -> SystemProxy {
    {
        let cached = CACHED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, proxy)) = cached.as_ref()
            && at.elapsed() < PROXY_FRESH
        {
            return proxy.clone();
        }
    }
    // 释放全局锁再调用外部命令，避免系统命令阻塞期间卡住其他并发线程。
    let proxy = system_proxy().unwrap_or_default();
    let mut cached = CACHED.lock().unwrap_or_else(PoisonError::into_inner);
    *cached = Some((Instant::now(), proxy.clone()));
    proxy
}

/// 代理的环境变量；这些命令大小写两种写法都认。
const PROXY_VARS: [&str; 6] = [
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
];

/// 给 `command` 设上代理环境变量，遵循当前的 [`proxy_mode()`] 策略。
///
/// - `System`：当命令自身和本进程环境中都没有代理变量时，读取并注入系统代理。
/// - `Direct`：不读取也不注入系统代理。
/// - `Custom`：当命令自身尚未显式设置代理变量时，注入自定义代理（覆盖环境中的代理变量）。
pub fn apply(command: &mut Command) {
    apply_with(command, |var| std::env::var_os(var));
}

/// `command` 运行时是否经过代理：开启了自定义代理，或命令／环境里已带有非空代理变量。
pub fn configured(command: &Command) -> bool {
    configured_with(command, |var| std::env::var_os(var))
}

fn command_has_proxy(command: &Command) -> bool {
    PROXY_VARS.iter().any(|var| {
        command
            .get_envs()
            .find(|(name, _)| name == var)
            .is_some_and(|(_, value)| value.is_some_and(|v| !v.is_empty()))
    })
}

/// 同 [`configured`]，本进程的环境变量由 `inherited` 给出。
fn configured_with(command: &Command, inherited: impl Fn(&str) -> Option<OsString>) -> bool {
    matches!(proxy_mode(), ProxyMode::Custom(_)) || env_configured(command, inherited)
}

fn env_configured(command: &Command, inherited: impl Fn(&str) -> Option<OsString>) -> bool {
    let set = |value: Option<&OsStr>| value.is_some_and(|value| !value.is_empty());
    PROXY_VARS.iter().any(
        |var| match command.get_envs().find(|(name, _)| name == var) {
            Some((_, value)) => set(value),
            None => set(inherited(var).as_deref()),
        },
    )
}

/// 同 [`apply`]，本进程的环境变量由 `inherited` 给出。
fn apply_with(command: &mut Command, inherited: impl Fn(&str) -> Option<OsString>) {
    apply_with_mode(command, inherited, &proxy_mode());
}

fn apply_with_mode(
    command: &mut Command,
    inherited: impl Fn(&str) -> Option<OsString>,
    mode: &ProxyMode,
) {
    match mode {
        ProxyMode::Direct => {}
        ProxyMode::System => {
            if env_configured(command, inherited) {
                return;
            }
            for (name, value) in cached_proxy().vars() {
                command.env(name, value);
            }
        }
        ProxyMode::Custom(raw) => {
            if command_has_proxy(command) {
                return;
            }
            for (name, value) in custom_proxy_vars(raw) {
                command.env(name, value);
            }
        }
    }
}

#[cfg(test)]
mod tests;
