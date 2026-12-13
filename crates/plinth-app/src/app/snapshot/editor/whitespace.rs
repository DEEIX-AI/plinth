//! 空白符的测试：四个选项在编辑区的绘制结果、设置菜单与切换命令。

use plinth_config::RenderWhitespace;

use super::*;
use crate::keymap::Action;

#[test]
fn the_command_toggles_whitespace_option() {
    let dir = search_folder("whitespace-setting");
    let mut app = app_with(&dir, false);
    assert_eq!(app.config.render_whitespace, None);

    app.config.render_whitespace = Some(RenderWhitespace::Trailing);
    // 命令在「全部」和「不显示」之间切换，其他选项先切到「全部」。
    app.run_action(Action::ToggleWhitespace);
    assert_eq!(app.config.render_whitespace, Some(RenderWhitespace::All));
    app.run_action(Action::ToggleWhitespace);
    assert_eq!(app.config.render_whitespace, Some(RenderWhitespace::None));

    let _ = std::fs::remove_dir_all(&dir);
}
