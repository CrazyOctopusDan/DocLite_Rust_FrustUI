# Doc Lite（Rust 重写版）

Windows 端 Markdown 编辑器。原版是 Electron + ProseMirror（`D:\PC_DATA\workspace\md_editor`，0.47/0.4.7），
本仓库是用 Rust + egui 重写的原生实现，目标是在保持原版视觉与操作手感的前提下，把体积压到几 MB、启动瞬开、无控制台窗口。

## 技术栈

| 项 | 选型 |
| --- | --- |
| GUI | egui / eframe `=0.29.1`（glow 后端） |
| 语言 | Rust 2021 |
| 打包 | release：`opt-level = "z"`、LTO、`codegen-units = 1`、`panic = "abort"`、`strip`（单文件 exe ≈ 2.4 MB） |
| 依赖 | `serde_json`、`rfd`（文件对话框）、`png`、`winres`（图标资源） |

## 构建与运行

```powershell
cd app
cargo build --release
.\target\release\doclite.exe
cargo test --release
```

截图/回归取证时用 `--screenshot <path>`，配合环境变量钩子可复现任意界面状态
（`DOCLITE_DOC`、`DOCLITE_INLINE`、`DOCLITE_TYPE`、`DOCLITE_SHOT_FRAMES` 等，见 `app\src\ui.rs` 的 `App::new`）。

## 目录

```
app\src\        编辑器实现
  ui.rs         窗口、标题栏、功能区、菜单、对话框、纸面渲染与就地编辑
  render.rs     文档排版与绘制、命中区域（点击定位）
  markdown.rs   解析与序列化、表格源码重建
  icons.rs      图标（按 Lucide 原版描线重画）
  export.rs     HTML 导出 / 打印
  prefs.rs      偏好与最近文件
  theme.rs      主题与配色
  i18n.rs       中英文案
  source.rs     源码视图
  main.rs       入口（窗口、DPI、截图钩子）
app\assets\     图标与资源
app\shots\      各轮改动的验收截图与测试文档
app\MECHANICS.md  从 Electron 版逐项恢复的尺寸/行为参数与出处
reference\      对照用的原版界面截图
checks\         对照用的参考图集
```

## 现状

已对齐：标题栏与窗口按钮、四视图与分屏双轴同步滚动、功能区（剪贴板/编辑/查找/字体/段落/样式库）、
文件与功能区菜单、表格（渲染 + 单元格就地编辑 + 源码窗）、公式与 Mermaid、打印/预览/关于、退出确认。

就地编辑：标题/段落/引用/列表条目均可在纸面上直接改；回车拆分列表项、空条目删除、Ctrl+Z 文档级撤销；
方向键在整篇文档的可编辑行之间按「同列优先、缺列落到行尾」移动，Tab / Shift+Tab 增删制表符。