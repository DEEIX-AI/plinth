//! 手动生成的 Markdown 预览截图。

use super::*;

/// 截图：分栏（左侧源代码、右侧预览）和只看预览，浅色、深色各一张。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_markdown_preview() {
    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        for (mode, name) in [
            (PreviewMode::Split, "split"),
            (PreviewMode::Preview, "preview"),
        ] {
            let name = format!("md-{name}-{theme}");
            let (mut app, dir) = readme(&name, dark, mode);
            shoot(&mut app, &name);
            if mode == PreviewMode::Preview {
                let area = app.preview.markdown.area;
                app.pointer.mouse = (area.x + 50.0, area.y + 50.0);
                app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                    0.0, -700.0,
                )));
                settle(&mut app);
                shoot(&mut app, &format!("{name}-scrolled"));
                // 选中一段、查找「预览」。
                app.markdown_select_all();
                app.preview.markdown.selection = Some((10, 40));
                app.open_search(false);
                app.bars.find.input.set_text("预览");
                app.bars.search.set_query("预览");
                app.search_changed();
                settle(&mut app);
                shoot(&mut app, &format!("{name}-find"));
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_rich_markdown() {
    for dark in [false, true] {
        let dir = sample_folder("md-rich");
        let path = dir.join("RICH.md");
        std::fs::write(&path, RICH).unwrap();
        let mut app = app_with(&path, dark);
        paint(&mut app);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        shoot(
            &mut app,
            &format!("md-rich-{}", if dark { "dark" } else { "light" }),
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_more_mermaid_diagrams() {
    for dark in [false, true] {
        for (k, source) in MORE_DIAGRAMS.iter().enumerate() {
            let dir = sample_folder("md-mermaid-more");
            let path = dir.join("MERMAID.md");
            std::fs::write(&path, source).unwrap();
            let mut app = app_with(&path, dark);
            paint(&mut app);
            app.set_preview_mode(PreviewMode::Preview);
            settle(&mut app);
            let theme = if dark { "dark" } else { "light" };
            shoot(&mut app, &format!("md-mermaid-more-{k}-{theme}"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_mermaid_diagrams() {
    for dark in [false, true] {
        for (k, source) in DIAGRAMS.iter().enumerate() {
            let dir = sample_folder("md-mermaid");
            let path = dir.join("MERMAID.md");
            std::fs::write(&path, source).unwrap();
            let mut app = app_with(&path, dark);
            paint(&mut app);
            app.set_preview_mode(PreviewMode::Preview);
            settle(&mut app);
            let theme = if dark { "dark" } else { "light" };
            shoot(&mut app, &format!("md-mermaid-{k}-{theme}"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_diagram_view() {
    for dark in [false, true] {
        let (mut app, dir) = diagram_view_app("md-diagram-shot", 3, dark);
        let theme = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("md-diagram-view-{theme}"));
        // 关闭全屏查看后鼠标仍在图上，截取图右上角的全屏、复制按钮。
        app.close_diagram_view();
        let diagram = *app.hits.markdown_codes.first().unwrap();
        app.on_mouse_move(diagram.right() - 40.0, diagram.y + 20.0);
        shoot(&mut app, &format!("md-diagram-buttons-{theme}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 截图：可编辑的预览中光标位于粗体和链接中，只显示光标接触到的标记。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_markdown_reveal() {
    let (mut app, dir) = readme("md-reveal-shot", false, PreviewMode::Preview);
    for (needle, name) in [
        ("Rust", "bold"),
        ("GitHub", "link"),
        ("plinth 编辑器", "heading"),
        ("cargo xtask", "code"),
    ] {
        put_caret(&mut app, needle, false);
        app.run(plinth_editor::Command::MoveRight {
            extend: false,
            word: false,
        });
        app.run(plinth_editor::Command::MoveLeft {
            extend: false,
            word: false,
        });
        settle(&mut app);
        shoot(&mut app, &format!("md-reveal-{name}"));
    }
    // 标题中的输入法组字使用标题的字号和粗体。
    put_caret(&mut app, "编辑器", false);
    app.ime.preedit = "中文".into();
    shoot(&mut app, "md-reveal-preedit");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：可编辑的预览中光标分别位于代码、mermaid、公式、HTML、图片、表格中。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_markdown_blocks() {
    let text = "# 块\n\n```rust\nfn main() {}\n```\n\n```mermaid\ngraph TD\n  A --> B\n```\n\n\
                $$\nx^2 + y^2\n$$\n\n<div align=\"center\">\n<b>粗</b> 和 <i>斜</i>\n</div>\n\n\
                ![标志](logo.svg)\n\n| 名 | 值 |\n|---|---|\n| **甲** | `1` |\n| 乙 | 2 |\n\n尾\n";
    let (mut app, dir) = live_doc("md-blocks-shot", text);
    std::fs::write(dir.join("logo.svg"), LOGO).unwrap();
    settle(&mut app);
    for (needle, name) in [
        ("fn main", "code"),
        ("```rust", "code-fence"),
        ("A -->", "mermaid"),
        ("x^2", "math"),
        ("<b>", "html"),
        ("标志", "image"),
        ("甲", "table"),
    ] {
        put_caret(&mut app, needle, false);
        shoot(&mut app, &format!("md-block-{name}"));
    }
    // 删除表格的一行，过渡进行到一半：后文正在向上滑动。
    app.preview.markdown.frozen = Some(crate::app::animation::MARKDOWN_MOTION / 3);
    put_caret(&mut app, "乙", false);
    app.live_table_tool("delete-row");
    settle(&mut app);
    shoot(&mut app, "md-block-table-motion");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 截图：覆盖最新 YAML 嵌套属性、聚焦态、分组菜单、图片悬停浮条/灯箱、块级手柄与综合富文本视觉自检。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_rich_interactions() {
    use plinth_preview::markdown::properties::PROPERTY;

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="360" height="180" viewBox="0 0 360 180">
  <rect width="360" height="180" rx="12" fill="#1e293b"/>
  <rect x="24" y="24" width="312" height="132" rx="8" fill="#0f172a" stroke="#38bdf8" stroke-width="2"/>
  <circle cx="105" cy="90" r="34" fill="#38bdf8" fill-opacity="0.22" stroke="#38bdf8" stroke-width="2.5"/>
  <rect x="165" y="64" width="142" height="52" rx="8" fill="#334155"/>
  <text x="180" y="96" fill="#e2e8f0" font-size="16" font-family="sans-serif">Architecture</text>
</svg>"##;

    let yaml_doc = "\
---
title: Plinth Markdown 笔记
subtitle:
draft: false
version: 2
date: 2026-12-06 14:00
ref: \"[[设计文档]]\"
tags: [markdown, editor, rust]
toc: { levels: [2, 3], numbered: false }
package:
  name: plinth-app
  license: MIT
  exports:
    types: true
    targets: [macos, web]
links:
  - label: GitHub
    url: https://github.com/Loosand/plinth
  - label: Docs
    url: https://example.com/docs
---

# 文档正文

第一段文字支持 **粗体**、*斜体*、`行内代码` 与 ==高亮==。
";

    let composite_doc = "\
# 排版与富文本综合示例

> [!NOTE]
> 这是一个提示块，支持 **行内样式** 与实时编辑。

- [x] 已完成任务保留柔和删除线
- [ ] 待办任务保持完整对比度

| 模块 | 状态 | 说明 |
|:-----|:----:|-----:|
| 增量解析 | ✅ | 单一 `Rope` 真源 |
| 属性树 | ✅ | 6 种 YAML 原生类型 |

行内公式 $E = mc^2$ 光标悬停气泡：

$$
\\sum_{i=1}^n x_i^2 = \\int_0^1 f(t)\\,dt
$$

![架构示意图](diagram.svg)
";

    let click_link = |app: &mut App, target: &str| {
        let rect = app
            .hits
            .markdown_links
            .iter()
            .find(|(_, url)| url == target)
            .map(|(rect, _)| *rect)
            .unwrap_or_else(|| panic!("missing markdown link `{target}`"));
        super::click(app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
    };

    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };

        // 1. YAML 概览 + 聚焦输入 + 节点分组菜单
        let dir = sample_folder(&format!("qa-yaml-{theme}"));
        std::fs::write(dir.join("设计文档.md"), "# 设计文档\n").unwrap();
        let path = dir.join("yaml.md");
        std::fs::write(&path, yaml_doc).unwrap();
        let mut app = app_with(&path, dark);
        paint(&mut app);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        shoot(&mut app, &format!("qa-yaml-overview-{theme}"));

        // 聚焦第一个文本属性值框 (`title` 为第 0 项)
        click_link(&mut app, &format!("{PROPERTY}0"));
        paint(&mut app);
        shoot(&mut app, &format!("qa-yaml-focus-{theme}"));

        // 关闭输入后打开嵌套对象节点类型菜单 (`package` 是第 8 项)
        app.close_picker();
        paint(&mut app);
        click_link(&mut app, &format!("{PROPERTY}type:8"));
        paint(&mut app);
        shoot(&mut app, &format!("qa-yaml-menu-{theme}"));
        app.overlays.context_menu = None;
        paint(&mut app);

        // 切换到 YAML 源码分段视图
        click_link(&mut app, plinth_preview::markdown::properties::SOURCE);
        paint(&mut app);
        shoot(&mut app, &format!("qa-yaml-source-{theme}"));

        // 退出源码模式并折叠，展示单行摘要条
        click_link(&mut app, plinth_preview::markdown::properties::CANCEL);
        paint(&mut app);
        click_link(&mut app, plinth_preview::markdown::properties::COLLAPSE);
        paint(&mut app);
        shoot(&mut app, &format!("qa-yaml-collapsed-{theme}"));
        let _ = std::fs::remove_dir_all(&dir);

        // 2. 综合富文本 + 图片悬停浮条 + 全屏灯箱
        let dir = sample_folder(&format!("qa-comp-{theme}"));
        std::fs::write(dir.join("diagram.svg"), svg).unwrap();
        let path = dir.join("composite.md");
        std::fs::write(&path, composite_doc).unwrap();
        let mut app = app_with(&path, dark);
        paint(&mut app);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        put_caret(&mut app, "mc^2", false);
        paint(&mut app);
        shoot(&mut app, &format!("qa-full-composite-{theme}"));

        // 滚动到底部查看图片悬停浮条与全屏灯箱
        let area = app.preview.markdown.area;
        app.pointer.mouse = (area.x + 50.0, area.y + 50.0);
        app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0, -400.0,
        )));
        settle(&mut app);
        if let Some(&image_hit) = app.hits.markdown_images.first() {
            let cx = image_hit.rect.x + image_hit.rect.w * 0.5;
            let cy = image_hit.rect.y + image_hit.rect.h * 0.5;
            app.on_mouse_move(cx, cy);
            paint(&mut app);
            shoot(&mut app, &format!("qa-image-hover-{theme}"));

            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
            paint(&mut app);
            shoot(&mut app, &format!("qa-image-lightbox-{theme}"));
            app.close_diagram_view();
        }
        let _ = std::fs::remove_dir_all(&dir);

        // 3. 阶段 4 块级手柄悬停与块选区
        let dir = sample_folder(&format!("qa-blocks-{theme}"));
        let path = dir.join("blocks.md");
        std::fs::write(
            &path,
            "# 一级标题\n\n第一段普通文字内容，用于检查左侧块级手柄对齐与避让。\n\n1. 有序列表项一\n2. 有序列表项二\n\n> [!TIP]\n> 提示块整体作为单块。\n",
        )
        .unwrap();
        let mut app = app_with(&path, dark);
        paint(&mut app);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        if app.preview.markdown.blocks.hits.len() >= 2 {
            let para = app.preview.markdown.blocks.hits[1].clone();
            app.on_mouse_move(para.rect.x + 16.0, para.rect.y + para.rect.h * 0.5);
            paint(&mut app);
            shoot(&mut app, &format!("qa-blocks-handle-{theme}"));

            let handle_rect = para.handle;
            super::click(
                &mut app,
                (
                    handle_rect.x + handle_rect.w * 0.5,
                    handle_rect.y + handle_rect.h * 0.5,
                ),
            );
            paint(&mut app);
            shoot(&mut app, &format!("qa-blocks-selected-{theme}"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
