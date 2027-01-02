//! 创建本地插件工程。仅由用户主动发起，不会注册或安装扩展。
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

use plinth_config::plugin::{authoring::MANIFEST_FILE, valid_id};
use serde_json::json;

/// 可由桌面端与开发工具共同创建的扩展类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Starter {
    /// 配色主题。
    Theme,
    /// 样式覆盖层。
    Overlay,
    /// 文件图标。
    Icons,
    /// 可从命令面板和侧栏使用的写作模板。
    Templates,
}

impl Starter {
    /// 新建项目，不覆盖现有目录或文件。
    ///
    /// # Errors
    /// ID 无效、路径已存在或写入失败。
    pub fn create(self, dir: &Path, id: &str) -> io::Result<()> {
        if !valid_id(id)
            || id.starts_with('.')
            || id.len() > 128
            || (matches!(self, Self::Theme | Self::Overlay) && !plinth_theme::valid_id(id))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid plugin id",
            ));
        }
        fs::create_dir(dir)?;
        let write = |name: &str, data: &[u8]| fs::File::create_new(dir.join(name))?.write_all(data);
        let contributes = match self {
            Self::Theme => {
                write(
                    "theme.toml",
                    format!(
                        r##"schema_version = 2
id = "{id}"
name = "{id}"
version = "1.0.0"
color_scheme = "light"

[palette]
frame = "#f4f4f4"
card = "#ffffff"
popup = "#ffffff"
text = "#282828"
text_muted = "#626262"
accent = "#305b98"
"##
                    )
                    .as_bytes(),
                )?;
                json!({"themes": ["theme.toml"]})
            }
            Self::Overlay => {
                write(
                    "overlay.toml",
                    format!(
                        r#"schema_version = 1
id = "{id}"
name = "{id}"

[elements.blockquote]
bar_color = "$accent"
"#
                    )
                    .as_bytes(),
                )?;
                json!({"styleOverlays": ["overlay.toml"]})
            }
            Self::Icons => {
                write(
                    "theme.json",
                    br#"{
  "defaults": { "fileExtensions": { "md": "paper.svg", "markdown": "paper.svg" } }
}
"#,
                )?;
                write("paper.svg", br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24">
  <path fill="#537cc0" d="M4 2H14L20 8V22H4Z"/>
  <path fill="#a4c7ff" d="M14 2V8H20Z"/>
  <path fill="#ffffff" d="M7 11H17V13H7ZM7 16H14V18H7Z"/>
</svg>
"##)?;
                json!({"iconThemes": [{"id": "paper", "label": "Paper", "path": "theme.json"}]})
            }
            Self::Templates => {
                fs::create_dir(dir.join("templates"))?;
                write("templates/note.md", b"## {{date}}\n\n{{cursor}}\n")?;
                json!({
                    "templates": [{"id":"note", "title":"Insert note", "path":"templates/note.md"}],
                    "panels": [{"id":"notes", "title":"Notes", "actions":["note"]}]
                })
            }
        };
        let manifest =
            json!({"id": id, "name": id, "version": "1.0.0", "contributes": contributes});
        write(MANIFEST_FILE, format!("{manifest:#}\n").as_bytes())
    }
}
