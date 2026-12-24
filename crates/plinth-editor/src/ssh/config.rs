//! 只读枚举本机 OpenSSH 配置中的主机名。实际连接由 OpenSSH 自行解释配置。
use super::Target;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 用户的 `ssh` 配置文件（`~/.ssh/config`）的路径；不知道主目录时为 `None`。
pub fn ssh_config() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join(".ssh").join("config"))
}

/// 枚举本机配置文件中可连接的别名。相对 Include 以初始配置所在的目录为基准。
/// 仅解析 Host 和 Include，跳过无法读取的文件、重复和循环引用。
pub fn hosts_from(path: &Path) -> Vec<String> {
    let mut hosts = Vec::new();
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    hosts_in(path, base, 0, &mut HashSet::new(), &mut hosts);
    hosts
}

/// `Include` 嵌套的最大层数（层），同 OpenSSH 读取配置时的上限。
const INCLUDE_DEPTH: usize = 16;

/// 返回 `ssh` 配置文件 `path` 及其 `Include` 引入的各个文件中 `Host` 行列出的主机，不重复。
///
/// `Include` 的路径相对于配置文件所在的目录（`~/.ssh`），开头的 `~/` 是用户的主目录，最后
/// 一段可以带通配符；嵌套不超过 [`INCLUDE_DEPTH`] 层。读不到的文件略过。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: reads ssh config from the user home directory"
)]
fn hosts_in(
    path: &Path,
    base: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    hosts: &mut Vec<String>,
) {
    if plinth_backend::ensure_local(path).is_err()
        || !visited.insert(path.to_owned())
        || !path.is_file()
    {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    for host in config_hosts(&text) {
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    if depth == INCLUDE_DEPTH {
        return;
    }
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    for included in arguments(&text, "include") {
        let pattern = match (included.strip_prefix("~/"), &home) {
            (Some(rest), Some(home)) => home.join(rest),
            (None, _) => base.join(&included),
            _ => continue,
        };
        if plinth_backend::ensure_local(&pattern).is_err() {
            continue;
        }
        for file in matching_files(&pattern) {
            hosts_in(&file, base, depth + 1, visited, hosts);
        }
    }
}

/// 返回与 `pattern` 相符的文件，按名字排序：最后一段不带通配符时就是它本身，带 `*`、`?` 时
/// 是所在目录中名字相符的各个文件。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: reads ssh config from the user home directory"
)]
fn matching_files(pattern: &Path) -> Vec<PathBuf> {
    let name = pattern.file_name().and_then(|name| name.to_str());
    let (Some(name), Some(dir)) = (name, pattern.parent()) else {
        return Vec::new();
    };
    if !name.contains(['*', '?']) {
        return vec![pattern.to_path_buf()];
    }
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<PathBuf> = entries
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|found| wild(name, found))
        })
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files
}

/// 是否名字 `name` 与通配的写法 `pattern` 相符：`*` 是任意多个字符，`?` 是一个字符。
fn wild(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) =
        (pattern.chars().collect(), name.chars().collect());
    // `reach[i]`：写法的当前前缀能否与名字的前 `i` 个字符相符。
    let mut reach = vec![false; name.len() + 1];
    reach[0] = true;
    for symbol in pattern {
        let mut next = vec![false; name.len() + 1];
        next[0] = reach[0] && symbol == '*';
        for i in 1..=name.len() {
            next[i] = match symbol {
                '*' => reach[i] || next[i - 1],
                '?' => reach[i - 1],
                other => reach[i - 1] && other == name[i - 1],
            };
        }
        reach = next;
    }
    reach[name.len()]
}

/// 返回 `ssh` 配置 `text` 中关键字为 `keyword`（小写）的各行的参数，按出现的顺序。
fn arguments(text: &str, keyword: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        // 关键字与参数之间是空白，或一个 `=`（两侧可有空白）。
        let line = line.trim();
        let split = line.find(|c: char| c.is_whitespace() || c == '=');
        let (word, rest) = line.split_at(split.unwrap_or(line.len()));
        if !word.eq_ignore_ascii_case(keyword) {
            continue;
        }
        let rest = rest.trim_start().strip_prefix('=').unwrap_or(rest);
        // 参数以空白分隔，含空白的参数写在双引号内。
        let mut quoted = false;
        let words = rest.split(|c: char| {
            quoted ^= c == '"';
            !quoted && c.is_whitespace()
        });
        found.extend(
            words
                .take_while(|word| !word.starts_with('#'))
                .map(|word| word.trim_matches('"'))
                .filter(|word| !word.is_empty())
                .map(str::to_owned),
        );
    }
    found
}

/// 返回 `ssh` 配置 `text` 中 `Host` 行列出的主机，按出现的顺序，不重复。
///
/// 只取可以直接连接的名字：带通配符（`*`、`?`）和取反（`!`）的是匹配规则，不是主机；不符合
/// [`Target`] 要求的名字也略过。
pub fn config_hosts(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for name in arguments(text, "host") {
        let pattern = name.contains(['*', '?', '!']);
        if !pattern && Target::new(&name).is_some() && !hosts.contains(&name) {
            hosts.push(name);
        }
    }
    hosts
}

/// 把用户输入的 `主机`、`主机:端口`、`主机:目录` 或 `主机:端口:目录` 拆成连接目标和目录；没有
/// 目录时目录为空。主机之后全是数字的一段是端口。主机或端口不符合 [`Target`] 的要求时返回
/// `None`。IPv6 地址写在方括号中。
pub fn parse_destination(input: &str) -> Option<(Target, &str)> {
    let input = input.trim();
    if let Some(target) = Target::with_port(input, None) {
        return Some((target, ""));
    }
    // 主机的方括号中的 `:` 不拆分。
    let open = input
        .find('[')
        .filter(|&open| input.find(':').is_some_and(|colon| open < colon));
    let bracket = open.and_then(|_| input.find(']')).map_or(0, |at| at + 1);
    let (host, rest) = input[bracket..]
        .split_once(':')
        .map(|(tail, rest)| (&input[..bracket + tail.len()], rest))?;
    let (port, folder) = match rest.split_once(':') {
        Some((port, folder)) if is_port(port) => (Some(port), folder),
        None if is_port(rest) => (Some(rest), ""),
        _ => (None, rest),
    };
    let target = match port {
        Some(port) => Target::new(&format!("{host}:{port}"))?,
        None => Target::new(host)?,
    };
    Some((target, folder.trim()))
}

/// `text` 是否像端口：非空，全是数字。数值是否有效由 [`Target`] 判断。
fn is_port(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_in_included_files_are_listed_once() {
        let dir = crate::test_util::scratch("ssh-includes");
        std::fs::create_dir_all(dir.join("d")).unwrap();
        std::fs::write(
            dir.join("config"),
            "Host first\nInclude d/*.conf gone\nHost last\n",
        )
        .unwrap();
        std::fs::write(dir.join("d/b.conf"), "Host beta first\n").unwrap();
        std::fs::write(dir.join("d/a.conf"), "Host alpha\n").unwrap();
        std::fs::write(dir.join("d/skipped.txt"), "Host hidden\n").unwrap();
        std::fs::write(dir.join("d/c.conf"), "Host loop\nInclude config d/*.conf\n").unwrap();
        assert_eq!(
            hosts_from(&dir.join("config")),
            ["first", "last", "alpha", "beta", "loop"]
        );
    }
    #[test]
    fn destinations_split_into_a_host_and_a_folder() {
        let parsed = |input| {
            parse_destination(input).map(|(target, folder)| (target.as_str().to_owned(), folder))
        };
        let host = "me@devbox".to_owned();
        assert_eq!(
            parsed("me@devbox:/srv/app"),
            Some((host.clone(), "/srv/app"))
        );
        assert_eq!(parsed("  me@devbox:~/x y  "), Some((host.clone(), "~/x y")));
        assert_eq!(parsed("me@devbox"), Some((host.clone(), "")));
        assert_eq!(parsed("me@devbox:"), Some((host, "")));
        // 主机之后的内容原样作为目录，其中的 `:` 不再拆分。
        assert_eq!(parsed("box:/a:b"), Some(("box".to_owned(), "/a:b")));
        // IPv6 地址。
        let ipv6 = "me@[2001:db8::1]".to_owned();
        assert_eq!(parsed("me@2001:db8::1"), Some((ipv6.clone(), "")));
        assert_eq!(parsed("me@[2001:db8::1]"), Some((ipv6.clone(), "")));
        assert_eq!(parsed("me@[2001:db8::1]:~/app"), Some((ipv6, "~/app")));
        assert_eq!(
            parsed("[::1]:22022:/srv/a[1]:b"),
            Some(("[::1]:22022".to_owned(), "/srv/a[1]:b"))
        );
        assert_eq!(
            parsed("box:/srv/a[1]:b"),
            Some(("box".to_owned(), "/srv/a[1]:b"))
        );
        assert_eq!(parsed("[::1]x:/srv"), None);
        // 主机之后全是数字的一段是端口，其后才是目录。
        assert_eq!(
            parsed("me@box:22022"),
            Some(("me@box:22022".to_owned(), ""))
        );
        assert_eq!(
            parsed("me@box:22022:"),
            Some(("me@box:22022".to_owned(), ""))
        );
        assert_eq!(
            parsed("me@box:22022:~/app"),
            Some(("me@box:22022".to_owned(), "~/app"))
        );
        assert_eq!(
            parsed("box:22:/srv:x"),
            Some(("box:22".to_owned(), "/srv:x"))
        );
        assert_eq!(parsed("box:~/2024"), Some(("box".to_owned(), "~/2024")));
        // 不是有效的端口：不当作目录去连接。
        assert_eq!(parsed("box:0"), None);
        assert_eq!(parsed("box:99999"), None);
        // 不能作为 `ssh` 主机参数的输入被拒绝：选项、空白和 shell 的特殊字符。
        for input in [
            "",
            ":/srv",
            "-oProxyCommand=x:/",
            "a b:/",
            "a;b:/",
            "$(x):/",
        ] {
            assert_eq!(parsed(input), None, "{input:?}");
        }
    }

    #[test]
    fn hosts_come_from_the_host_lines_of_the_ssh_configuration() {
        let config = "\
# comment
Host devbox # ignore this comment
  HostName 10.0.0.5
  User me
host = staging  \"build box\" *.internal !bastion
Host *
  ServerAliveInterval 30
HOST=prod devbox
Match host other
Hostname not-a-host
Include extra
Host -oProxyCommand=x a;b
";
        // 通配和取反的规则、重复的名字、不能作为 `ssh` 主机参数的名字都不列出。
        assert_eq!(config_hosts(config), ["devbox", "staging", "prod"]);
        assert!(config_hosts("").is_empty());
        // `Include` 的参数和通配的文件名。
        let config = "Include config.d/* \"~/My Hosts/extra\"\ninclude=one # ignored\nHost x\n";
        assert_eq!(
            arguments(config, "include"),
            ["config.d/*", "~/My Hosts/extra", "one"]
        );
        assert!(wild("*.conf", "work.conf") && wild("*", "anything") && wild("a?c", "abc"));
        assert!(!wild("*.conf", "work.conf.bak") && !wild("a?c", "ac") && !wild("", "x"));
        assert!(wild("", "") && wild("**", ""));
    }
}
