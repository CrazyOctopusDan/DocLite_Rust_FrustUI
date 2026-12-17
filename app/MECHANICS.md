# Doc Lite 0.4.7 — mechanics recovered from the supplied implementation

The supplied `DocLite-Portable-0.4.7.exe` is an NSIS portable wrapper around an Electron
application; its visible logic is JavaScript, not native code. The complete original
implementation is available at `D:\PC_DATA\workspace\md_editor\app` and is therefore the
authoritative evidence used here. Values below cite the exact source file and line.

## Window and shell

| Value | Value used | Source |
| --- | --- | --- |
| Default window | original 1440 × min(width,900), min 960 × 640, frameless; rebuild uses 1280 × 672 logical so it captures at the reference's 1920 × 1008 (1.5 DPR) | `electron/main.js:186-193`; `src/main.rs` |
| Title bar height | 38 px | `src/styles.css:151-153` |
| Title quick buttons | 28 × 28, gap 2, divider 1 × 18 | `styles.css:187-209` |
| App badge | 30 × 30 | `styles.css:170-177` |
| Document tab | height 30, min width 96, max 218, radius 6/6/0/0 | `styles.css:265-298` |
| Tab actions box | height 26, border 1, radius 6; new 28, menu 20 | `styles.css:354-392` |
| Ribbon tab row | 32 px, tab padding 0 15, active underline 2 px accent | `styles.css:484-515` |
| Ribbon panel | min-height 78, padding 3 8 0, horizontal scroll | `styles.css:632-640` |
| Ribbon button | 48 × min 52, icon 18, label 10.5, gap 2 | `styles.css:894-929`; App.tsx:488-512 |
| Ribbon group | padding 2 7 0, label 10.5 muted, right border 1 | `styles.css:779-888` |
| Ribbon hint | max-width 235, font 11.5, line 1.45 | `styles.css:993-1002` |
| Status bar | 26 px, font 11, gap 15, padding 0 13 | `styles.css:3015-3028` |
| Library font sizes | title 12.5, tab 12, status 11, body 13 | `styles.css` |
| Default language preference | system locale, Greater China → zh | `src/i18n.ts:7-15,40-43` |
| Theme default / order | light; light → dark → eye → system | `App.tsx:605-608,1293-1297` |
| Zoom | 50…250 %, step 5, Ctrl+wheel ±10 | `App.tsx:227-244`, styles |
| Compare split | 46 %, clamp 28…72, min 2 % steps | `App.tsx:467-475,1303` |

## Colours (light / dark / eye)

| Token | Light | Dark | Eye |
| --- | --- | --- | --- |
| bg | #eef1f5 | #1c1f24 | #c6dcc8 |
| panel | #ffffff | #25292f | #ffffff |
| paper | #ffffff | #2a2f36 | #cfe8cc |
| text | #1f2328 | #e6e8eb | #1f2328 |
| muted | #5f6b7a | #a3acb8 | #5f6b7a |
| border | #dfe3e8 | #3a4049 | #dfe3e8 |
| hover | #f2f4f7 | #323842 | #f2f4f7 |
| accent | #2b579a | #6ea8fe | #2b579a |
| accent-weak | #e8f0fe | #2f3b4e | #e8f0fe |
| code bg | #f6f8fa | #1f2329 | #f6f8fa |
| table head | #f1f4f9 | #313843 | #f1f4f9 |
| page break | #7b8492 | #a6afbc | #7b8492 |
| shadow | rgba(15,23,42,.12) + ring .05 | 0 2px 16px rgba(0,0,0,.4) | same as light |

Source: `src/styles.css:1-64`. Eye care changes only workspace/paper backgrounds; all
foreground tokens stay light (`styles.css:43-52`).

## Paper, pages and pagination

| Value | Value used | Source |
| --- | --- | --- |
| Continuous paper | 820 px wide, padding 72 88 88, radius 2, min-height calc(100vh - 190px) | `styles.css:1804-1812` |
| Workspace | padding 26 18 52, centred, bg=workspace | `styles.css:1793-1801` |
| Page sizes (mm) | A4 210 × 297; A5 148 × 210; Letter 215.9 × 279.4 | `pageSetup.ts:49-53` |
| Default page setup | A4 portrait, margins 25.4 mm all sides | `pageSetup.ts:55-62` |
| mm→px | 96 / 25.4 | `pageSetup.ts:30` |
| Page gap | 22 px | `pageSetup.ts:33` |
| Hidden gap band | 3 mm each side, 8 px click strip; 3 px page-break rule | `pageSetup.ts:35-36`; `styles.css:2118-2130` |
| Page label | A4 content bottom offset 30 px (12 px when gap hidden); centred | `RenderPages.tsx:542-552`; `styles.css:2084-2097` |
| Margin marks | L-shaped 1 px lines at all four content corners, accent 58 % + muted, opacity .78 | `PageMarginMarks.tsx`; `styles.css:1880-1906` |
| Page count estimate (source mode) | lines/page = floor(contentHeight / (13 × 1.65)); pages = ceil(lines / linesPerPage) | `App.tsx:163-172` |
| Page setup label | “A4 纵向 / A4 横向” (en: A4 Portrait / Landscape) | `pageSetup.ts:197-200` |

## Document typography (render view)

| Element | Value | Source |
| --- | --- | --- |
| Body | 15.5 px, line-height 1.72, Microsoft YaHei first | `styles.css:2272-2281` |
| Paragraph | margin 0 0 13 | `styles.css:2287-2289` |
| Heading 1 | 30 px / 1.35, weight 700, margin 4 0 16 | `styles.css:2291-2297` |
| Heading 2 | 23 px / 1.4, 600, margin 24 0 12 | `styles.css:2299-2304` |
| Heading 3 | 19 px / 1.4, 600, margin 20 0 10 | `styles.css:2306-2311` |
| Heading 4–6 | 16 px / 1.45, 600, margin 16 0 8 | `styles.css:2313-2320` |
| Lists | padding-left 30, margin-bottom 14, marker accent; li > p margin-bottom 5 | `styles.css:2322-2338` |
| Quote | left border 3 accent, padding 9 16, bg quote, muted text, radius 0 3 3 0 | `styles.css:2340-2351` |
| Inline code | mono 0.87 em, bg code, border 1, radius 3, padding 1 4 | `styles.css:2353-2360` |
| Code block | mono 12.5 / 1.6, padding 13 15, radius 6, bg+border, margin 4 0 16 | `styles.css:2362-2374` |
| Rule | 1 px border, margin 20 0 | `styles.css:2383-2387` |
| Links | #1a5fb4 underline, offset 2 (dark #7fb3ff) | `styles.css:2588-2596` |
| Table | border-collapse, fixed layout, 100 %, font 14; cells 1 px border, padding 7 10, min 70 | `styles.css:2598-2630` |
| Table header | bg table-head, weight 600 | `styles.css:2622-2625` |
| Table styles | grid; three-line (2 px top/bottom, 1 px inner); striped (even rows accent 7 %); compact (3 6, 12.5 px) | `styles.css:2661-2693` |
| Cell align | GFM colon alignment, per column | `markdown.ts` (table token align) |
| Table metadata | `<!-- doclite-table: style=…; align=…; width=… -->` before table | `tableStyle.ts:21,54-76` |
| Paragraph alignment | `<!-- align:left|center|right|justify -->` before paragraph; left is implicit | `markdown.ts:579` |
| Lists/table/code page splitting | list items, table body rows, code lines may cross pages; table repeats header | `RenderPages.tsx`; `pagination.ts` |
| Word count | CJK chars counted one each + whitespace-separated Latin words; chars exclude whitespace | `App.tsx:156-161` |

## Ribbon content (zh / en)

Home: 剪贴板 (`Paste mode` select: 保留格式 / 纯文本 / Markdown / 图片), 编辑 (撤销/重做),
查找 (查找/替换), 字体 (加粗/斜体/删除线/行内代码/上标/下标), 段落 (项目符号/编号/减少缩进/
增加缩进/左对齐/居中/右对齐/两端对齐/引用), 样式 (正文/标题 1–6).

Insert: 链接/图片/表格(菜单 8×10 grid, custom 1–50, styles 网格/三线/斑马/紧凑, primary
“插入 N × M”)/Mermaid/公式/代码块/分割线, plus hint text.

View: 模式 渲染/源码/对照/阅读; 页面 分页/页面设置; 分屏 分屏/垂直/水平/同步/差异; 显示
浅色/深色/跟随系统/护眼; 输出 导出/打印预览/打印; 缩放 缩小/百分比/放大.

Table tools (contextual): size card N × M, 表格属性, 删除表格; 上方行/下方行/删除行/
左侧列/右侧列/删除列; 整列 左对齐/居中/右对齐; 升序/降序; 选择行/选择列/整张表格;
样式 网格/三线表/斑马纹/紧凑.

Help: 快捷键/关于小文; version card “小文 Doc Lite v0.4.7 · 多文件版”.

Source: `App.tsx:2270-2510`, `TableRibbon.tsx`, `TableMenu.tsx`, `i18n.ts`.

## Behavioural rules

- Four modes: render (editable), source (syntax-highlighted textarea), compare (source left +
  rendered right, per-document choices, diff toggle, scroll-sync toggle), reading (read-only,
  paginated option). `App.tsx:192-197,638`.
- New document: blank “未命名N.md” tab; open files append tabs; single untouched sample tab
  is replaced by opened files. `App.tsx:1441-1484`.
- Closing the last tab creates a fresh blank tab; dirty close asks for confirmation.
- Ctrl+Tab cycles tabs; Ctrl+S/O/N/W/P/F/H shortcuts (`App.tsx:1665-1711`).
- Export formats: DOCX (OOXML), DOC/WPS (RTF), PDF (Chromium print), standalone HTML, TXT.
  `App.tsx:1922-1969`.
- Find: case-sensitive / whole-word toggles, next/previous, replace, replace-all, max 5000
  matches; compare-side switch. `FindBar.tsx`.
- Compare panes sync proportionally in both directions while the Sync toggle is on; scrolling
  either pane scrolls the other to the same fraction of its scrollable range.
- Paste modes: rich / plain / markdown / image. `App.tsx:425-430`.
- Language menu labels intentionally reverse: Chinese UI shows “Languange”, English UI shows
  “语言”. `App.tsx:2200`.
- About: version 0.4.7, author 王冠 / Wang Guan, © 2026, attribution reserved.
  `App.tsx:3291-3316`; `package.json`.
- Mermaid label in render: “Mermaid 图 · 点击图形编辑”; reading: “Mermaid 图”.
- Invalid Mermaid/formula shows a red card: 【Mermaid 语法错误，点击修正】 /
  【公式语法错误，点击修正】, border #dc2626, bg #fff5f5. `styles.css:2446-2475`.

## Approximations in the Rust rebuild

- DOCX is written as a minimal OOXML package; DOC/WPS use RTF. PDF export uses Microsoft Edge
  headless printing of the generated standalone HTML when Edge is present, otherwise HTML is
  saved and the app says so.
- Mermaid diagram rendering supports flowcharts (`graph TD` / `flowchart`); other diagram
  families are shown as a framed source card. No external renderer is bundled.
- LaTeX rendering covers common atoms (fractions, integrals, sums, greek letters, super/
  subscript); arbitrary TeX layouts are approximated.
- Render mode is a WYSIWYG-lite inline editor: double-clicking a heading, paragraph, quote,
  list or code block hides that block and places a real multi-line editor at its exact page
  coordinates, with matching font size, alignment, line height and a light-blue edit tint
  plus an accent caret bar. Every keystroke rebuilds the affected Markdown block live and
  reflows the rest of the page; existing bold/italic/strike/code/sup/sub/math runs are
  preserved around their surviving text. Escape, clicking outside, another tab/view or close
  commits the buffer. Table cells keep the cell editor; images and rules use the block dialog.

## Deep-mode verification of the packaged 0.4.7 executable

The supplied portable EXE is an NSIS-3 Unicode wrapper, not the editor itself. 7-Zip lists
`$PLUGINSDIR\app-64.7z` (78,836,075 bytes) inside it; extracting that yields the Electron
runtime and `resources/app.asar` (sha256
`c0e8632f35d9ace2dbab27b329d80a7865ed07b355e1d18b187f19bc437bec66`, 16,000,361 bytes,
1,972 files). `js_app_map` reports Electron app 0.4.7, 49 source files, 21 paired IPC
channels, one BrowserWindow, bundled with Vite — the shipped artifact matches the supplied
`md_editor/app` source tree.

### Native layer (Ghidra; original EXE sha256 e4b52d958ad2d1c57f38f272229cbdc84182be45250f5f1bd7564f4135184635)

| Function / address | What it does | Evidence |
| --- | --- | --- |
| `entry` @ `0x40338f` (75 blocks, 410 instructions) | NSIS bootstrap: `SetErrorMode(0x8001)`, `InitCommonControls`, `OleInitialize`, reads the command line (including `/S`, `/NCRC` tokens), selects a temp folder, copies the installer, then `ExitProcess`. | `native_function_pseudocode` ev_146d2151663e8f2390c2edaeb0c81d06f77c8e49897ab960cee8a9726e1d59cb |
| `FUN_004039aa` @ `0x4039aa` (35 blocks, 215 instructions) | NSIS installer UI: `LoadImageW`, registers a RichEdit window class, `ShowWindow`, `CreateWindowExW`, `DialogBoxParamW`. No document, ribbon, Markdown or page-setting code. | ev_e6330d9899a0b8b80bd2e9b997e5bc14bbfb0e9e1aed95b558809687dbbc7f75 |
| String @ `0x52d7b6` (`.rsrc`) | `"Doc Lite - "` installer/version resource; no references in native code. | ev_83df0089fe018e3b163954033eaf51656aae9a4b856319174ff3a902a6c1d7b0 |
| String `app-64.7z` | absent from native strings; the archiver reads the NSIS data block instead. | ev_3ced8391a785ef6e09ee0a7cece307ff0c7c91901f9b5fa32f6ffa9bdd94aeb2 |

Only 92 native functions and 2,792 native strings exist; the editor's functions are
JavaScript inside `app.asar`, so they have file/byte offsets rather than virtual addresses.
The following shipped functions were read from the extracted bundle
`dist/assets/index-BNBj8Eod.js` and are the functions behind the rebuilt features:

| Shipped JS function | Offset in bundle | Rule implemented in the rebuild |
| --- | --- | --- |
| page-label `ON(t,e)` | 1,297,720 | `en → "Page N"`, `zh → "第 N 页"`. |
| constants `_l`, `fg`, `woe`, `Aw` | 1,297,780 | `_l = 96/25.4`, `fg = 22` page gap, `woe = 3` mm hidden band, `Aw = 3*_l`; mirrored in `render.rs` (`MM_TO_PX`, page gap, hidden band). |
| page sizes `Mw` | 1,297,860 | A4 210×297, A5 148×210, Letter 215.9×279.4 mm; `PageSetup::metrics`. |
| defaults `Ri` | 1,297,930 | A4 portrait, 25.4 mm on all four sides; `PageSetup::default`. |
| normaliser `_o(t,e)` | 1,298,010 | clamp 0…60 mm, round to 0.1 (`Math.round(v*10)/10`); implemented in `PageSetup::normalized` after this verification. |
| metrics `Wn(t)` | 1,298,120 | width/height swapped for landscape, mm→px = 96/25.4, `contentWidthPx = widthPx - left - right`, `contentHeightPx = heightPx - top - bottom`; `PageSetup::metrics`. |
| hidden-band `zN(t)` | 1,298,430 | band = `min(3 mm, margin)` per side; `build_page_layouts`. |
| page layouts `Ew` / `q3` | 1,298,470 | full: `top = i*(heightPx+22)`; hidden: first `heightPx - marginBottom + band.bottom`, middle `contentHeight + band.top + band.bottom`, last `contentHeight + band.top + marginBottom`; mirrored in `render.rs::build_page_layouts`. |
| document name `P0(t,e)` | 1,298,920 | `A4 纵向 / A4 横向` (en `Portrait/Landscape`). |

Shipped CSS `dist/assets/index-DTngTRrr.css` also confirms: `width:820px` @55,181,
`padding:72px 88px` @55,306, body `font-size:15.5px` @61,995, `h1 font-size:30px` @62,246,
titlebar `height:38px` @32,173, ribbon panel `min-height:78px` @38,841, statusbar
`height:26px` @34,872, ribbon button `width:48px` @39,306.

**Verification result:** every constant read from the shipped bundle matches the Rust build
(A4 sizes/margins, 96/25.4 conversion, 22 px gap, 3 mm hidden band, page-label wording,
margin clamping); the only code change needed was adding the missing 0.1-mm rounding to
`PageSetup::normalized`, which is now compiled. No document/ribbon logic exists in native
code, so no other native formula could be applied.
