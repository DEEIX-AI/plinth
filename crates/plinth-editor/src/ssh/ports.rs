//! 远端终端里的本机地址：打开 `http://localhost:5173` 这类链接时，先把远端的端口转发到本机，
//! 再在浏览器中打开本机的地址。远端的开发服务器只监听远端的回环地址，直接打开会连到本机。

use plinth_backend::Target;
use plinth_backend::remote;
/// 指向本机回环地址的网址：`http://localhost:5173/a?b`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loopback {
    /// `http` 或 `https`。
    scheme: String,
    /// 网址中的主机：`localhost`、`127.0.0.1`、`0.0.0.0`、`::1` 或 `::`（不带方括号）。
    host: String,
    /// 端口；网址没有写时按协议取 80 或 443。
    port: u16,
    /// 端口之后的部分（路径、查询和片段），可以为空。
    rest: String,
}

impl Loopback {
    /// 认出指向本机回环地址的 `http`、`https` 网址；其他网址返回 `None`。
    pub fn parse(url: &str) -> Option<Loopback> {
        let (scheme, rest) = url.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        let default = match scheme.as_str() {
            "http" => 80,
            "https" => 443,
            _ => return None,
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, rest) = rest.split_at(end);
        let (host, port) = match authority.strip_prefix('[') {
            Some(inner) => {
                let (host, after) = inner.split_once(']')?;
                if !matches!(host, "::" | "::1") || (!after.is_empty() && !after.starts_with(':')) {
                    return None;
                }
                (host, after.strip_prefix(':').unwrap_or(after))
            }
            None => authority.split_once(':').unwrap_or((authority, "")),
        };
        let port = match port {
            "" => default,
            port if port.bytes().all(|b| b.is_ascii_digit()) => {
                port.parse().ok().filter(|&p| p > 0)?
            }
            _ => return None,
        };
        let host = host.to_ascii_lowercase();
        remote::is_loopback(&host).then(|| Loopback {
            scheme,
            host,
            port,
            rest: rest.to_owned(),
        })
    }

    /// 经现有连接转发此网址，返回本机网址。断开时自动停止转发。
    ///
    /// # Errors
    /// 主机未连接、端口未监听或本机绑定失败。
    pub fn forward(&self, target: &Target) -> std::io::Result<String> {
        remote::forward_port(target, &self.host, self.port).map(|port| self.local_url(port))
    }

    /// 转发到本机端口 `local` 之后，浏览器打开的地址：主机不变，监听所有地址的写成
    /// `localhost`。
    pub fn local_url(&self, local: u16) -> String {
        let host = match self.host.as_str() {
            "0.0.0.0" | "::" => "localhost",
            "::1" => "[::1]",
            host => host,
        };
        format!("{}://{host}:{local}{}", self.scheme, self.rest)
    }
}

#[cfg(test)]
mod tests;
