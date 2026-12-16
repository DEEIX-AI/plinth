//! 从桌面的图标主题读取 MIME 类型图标。只访问图标主题文件。

use std::sync::LazyLock;

use plinth_preview::image::{self, Pixels};

static THEME: LazyLock<String> = LazyLock::new(|| {
    freedesktop_icons::default_theme_gtk().unwrap_or_else(|| "Adwaita".to_owned())
});

fn themed(name: &str) -> Option<Pixels> {
    let path = freedesktop_icons::lookup(name)
        .with_size(32)
        .with_theme(&THEME)
        .find()?;
    let meta = plinth_backend::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len > 1 << 20 {
        return None;
    }
    let bytes = plinth_backend::fs::read(&path).ok()?;
    let picture = if image::is_svg(&path) {
        image::load_svg(std::str::from_utf8(&bytes).ok()?, None, None).ok()?
    } else {
        image::load_bytes(&bytes).ok()?
    };
    let icon = picture.render(32, 32);
    icon.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[3] != 0)
        .then_some(icon)
}

pub(super) fn file_icon(extension: Option<&str>) -> Option<Pixels> {
    let Some(ext) = extension else {
        return themed("folder").or_else(|| themed("inode-directory"));
    };
    let kind = mime_guess::from_ext(ext).first_or_octet_stream();
    let name = kind.essence_str().replace('/', "-");
    themed(&name)
        .or_else(|| themed(&format!("{}-x-generic", kind.type_())))
        .or_else(|| themed("text-x-generic"))
}
