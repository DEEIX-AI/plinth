# Plinth

![Plinth](plinth.svg)

Plinth 的品牌角色叫小隙（Xi）。它从两层蓝色弧面之间探出眼睛，头顶橙色水滴的形状也藏在字母 i 的点里。

| 素材 | 用途 |
| --- | --- |
| [应用图标](../../crates/plinth-app/assets/icon.svg) | 启动页、关于页、安装包和系统图标。1024 像素画布上的圆角底板宽 920 像素，macOS 打包时会再留出系统阴影空间。 |
| [横版标志](plinth.svg) | 品牌页和导航。文字已转曲，深色模式下变为暖白色。 |
| [透明图形](mark.svg) | 与原生文字并排使用，保留橙色水滴上方的留白。 |
| [单色图形](mono.svg) | 单色印刷或在界面中内联，颜色跟随 currentColor。 |

## 生成桌面图标

在仓库根目录运行以下命令。Windows 可执行文件嵌入的 ICO 随源码提交，PNG 在打包时生成。

```sh
cargo xtask icons target/brand
cp target/brand/plinth.ico crates/plinth-app/assets/plinth.ico
cargo test -p xtask icons::tests
```

在 macOS 上可用 `cargo xtask macos-icon target/brand/Plinth.icns` 检查程序坞图标。

官网在独立的 `plinth-site` 仓库中。`public/icon.svg` 和 `src/app/icon.svg` 对应应用图标，`public/plinth.svg` 和 `public/mark.svg` 对应这里的横版标志和透明图形。在线编辑器也会把应用图标编译进 WASM，更新演示时用与该演示相同的源码版本重新构建。
