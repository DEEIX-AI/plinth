//! 图片预览的复制像素测试。

use super::*;

/// 打开一张 8 × 8 的位图：按原大小显示，远小于预览区域。
fn small_image(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("image.jpg");
    std::fs::write(
        &path,
        include_bytes!("../../../../plinth-preview/testdata/red-8x8.jpg"),
    )
    .unwrap();
    let mut app = app_with(&path, false);
    app.wait_for_images();
    paint(&mut app);
    (app, dir)
}

/// 返回图片当前的位置和预览区域。
fn placed(app: &App) -> (Rect, Rect) {
    let (picture, area) = app.shown_picture().expect("正在显示图片");
    (app.preview.picture_view.rect(picture, area).unwrap(), area)
}

#[test]
fn copying_from_an_image_tab_or_tree_stores_picture_pixels() {
    use crate::app::input::context_menu::MenuCommand;
    let (mut app, dir) = small_image("picture-copy-pixels");
    let (rect, _) = placed(&app);
    app.context_click(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.run_menu_command(MenuCommand::CopyImagePixels);
    let preview_png = app.clipboard.copied_image.take().unwrap();
    assert!(preview_png.starts_with(b"\x89PNG"));

    let mut tree = app_with(&dir, false);
    let path = plinth_editor::canonical_path(&dir.join("image.jpg"));
    tree.open_context_menu(
        crate::app::input::context_menu::MenuTarget::Tree(Some(path)),
        (40.0, 80.0),
    );
    tree.run_menu_command(MenuCommand::CopyImagePixels);
    assert_eq!(tree.clipboard.copied_image.unwrap(), preview_png);
    std::fs::remove_dir_all(dir).unwrap();
}
