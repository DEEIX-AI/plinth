# Plinth brand assets · 品牌素材

![Plinth](plinth.svg)

The Plinth wordmark uses Fredoka at weight 610 and width 99. The dot on the **i** echoes the drop above Xi, the character peeking between the blue curves. All lettering is outlined, so the SVGs work without a font download.

横标采用 Fredoka，字重 610、宽度 99。字母 **i** 的点沿用小隙（Xi）头顶的水滴轮廓。文字已转曲，无需安装字体。

| Use · 用途 | SVG |
| --- | --- |
| Follows the viewer’s color scheme · 随系统明暗切换 | [Adaptive · 自适应](plinth.svg) |
| Fixed background · 固定底色 | [On light · 浅底深字](plinth-on-light.svg) · [On dark · 深底浅字](plinth-on-dark.svg) |
| Xi without lettering · 独立图形 | [Color · 透明彩色](mark.svg) · [Single color · 单色](mono.svg) (`currentColor`) |
| App and installer · 应用与安装包 | [App icon · 应用图标](../../../crates/plinth-app/assets/icon.svg) |

## Desktop icons · 桌面图标

Run from the repository root after changing the app icon. The Windows executable embeds the tracked ICO. Packaging generates the PNGs. A wordmark change alone needs no icon rebuild.

修改应用图标后，从仓库根目录运行下列命令。Windows 可执行文件嵌入随源码提交的 ICO，打包时生成 PNG。只更新横标时无需重新生成图标。

```sh
cargo xtask icons target/brand
cp target/brand/plinth.ico crates/plinth-app/assets/plinth.ico
cargo test --locked -p xtask icons::tests
```

On macOS, run `cargo xtask macos-icon target/brand/Plinth.icns` to inspect the Dock icon. Keep the 920 px tile centered on the 1024 px canvas.

macOS 可用 `cargo xtask macos-icon target/brand/Plinth.icns` 检查程序坞图标。保留 1024 像素画布和居中的 920 像素底板。

## Website · 官网

The separate `plinth-site` repository owns its copies of `public/plinth.svg`, `public/mark.svg`, `public/icon.svg` and `src/app/icon.svg`. The browser editor embeds the app icon at build time.

官网素材由独立的 `plinth-site` 仓库维护。在线编辑器在构建 WASM 时嵌入应用图标。
