# 个人工具箱 MTool

Windows 单机离线个人工具箱。当前内置「打印中心」与「文件转换」，用于集中管理、预览、打印和改名发票，以及 PDF、Word、Excel、PPT、图片等常见格式互转。

## 功能

### 打印中心

- 扫描目录内的 PDF、OFD、XML、JPG、JPEG、PNG 文件。
- 显示文件类型、大小、页数、修改时间和处理状态。
- 点击文件名预览 PDF 和图片，支持滚轮缩放、拖动平移、重置和外部打开。
- 批量打印 PDF；OFD 通过本机 WPS 打印。
- 「选择打印发票」自动选择需要打印的 PDF/OFD，排除图片和个人登机凭证。
- 「勾选未打印」按打印历史只选未打印、已更新或失败的文件，避免重复打印。
- 列表显示识别金额，可手动修正；底部按已选文件汇总金额。切换目录立即列出文件，金额和页数在后台回填并缓存。
- 支持份数、单双面设置。
- 显示 Windows 打印队列状态，可清除队列。
- 每次打印写入本地日志，可在界面查看批次和逐文件结果。

### 智能改名

- PDF：使用 PDFium 提取文本，识别火车票、机票、行程单、电子发票、加油票、高速费、登机凭证等。
- 图片与扫描版 PDF：使用离线 PaddleOCR（PP-OCRv6 模型）识别票据类型和信息，失败时回退 Windows OCR；结果按文件缓存。
- OFD：读取内嵌 XML 和附件信息，支持票据改名。
- 登机凭证按 `机票_登机凭证_日期_姓名_航班_出发-到达` 命名；出租车票按 `出租车票_日期_金额` 命名；普通图片按类型和序号命名。
- 改名只在用户确认后执行，不改动文件内容，只修改文件名。

### 文件转换

- 文档转 PDF：Word、Excel、PowerPoint 及 RTF、TXT、ODT 等导出为 PDF（依赖本机 Microsoft Office）。
- PDF 转 Word：用本机 Word 打开 PDF，另存为可编辑的 `.docx`。
- PDF 转图片：按页导出为 PNG / JPG，默认 300 DPI（可调 72–600）。
- 图片转 PDF：PNG、JPG、BMP、GIF 多张图片合并为一个 PDF。
- PDF 转文本：提取 PDF 中的纯文字。
- 支持批量拖入、统一输出目录、记住上次设置；进度实时显示，完成后可直接打开结果文件或目录。
- 默认输出到「本地数据」目录下的 `convert` 子文件夹；点文件名或结果可在应用内预览（PDF、图片、文本等）。

### 设置

- 浅色、深色、跟随系统主题。
- 关闭到托盘、开机自启。
- 统一数据目录，可更改目录并迁移现有数据。
- 可配置运行日志保留天数，支持清理过期日志或清空日志。
- 每次启动自动检查更新；发现新版本直接弹出更新窗口，可在软件内下载安装并重启。支持 GitHub Release，并可用 Gitee 镜像作为备用源。

## 技术栈

- Tauri 2（Rust）
- Vue 3 + Vite + TypeScript
- Element Plus + Pinia + Vue Router（hash 模式）
- PDFium：PDF 文本提取和首页预览
- SumatraPDF：PDF 打印
- WPS：OFD 打印和外部预览
- PaddleOCR（rapidocr-core + onnxruntime）：图片与扫描版 PDF 离线 OCR；Windows.Media.Ocr 兜底
- Microsoft Office COM：Word / Excel / PowerPoint 文档与 PDF 互转
- pdfium：PDF 页面渲染与文字提取
- lopdf：图片合成 PDF

## 开发

### 环境

- Windows 10/11
- Node.js 20+
- pnpm
- Rust，Windows GNU 工具链 `x86_64-pc-windows-gnu`
- MinGW-w64

### 启动开发模式

```powershell
pnpm install
.\dev.ps1
```

`dev.ps1` 会在项目目录原地执行 `pnpm install` 并启动 `pnpm tauri dev`。项目须位于纯英文路径（GNU 工具链的 `windres`、`dlltool` 不兼容中文路径），构建产物输出到 `target/`。前端支持 Vite HMR，Rust 改动会重新编译并重启应用。

只调试前端时也可以直接运行：

```powershell
pnpm dev
```

### 构建前端

```powershell
pnpm build
```

会先执行 `vue-tsc --noEmit` 类型检查，再执行 Vite 构建。

## 打包

```powershell
.\build-release.ps1
```

脚本在原地构建 NSIS 安装包（输出到 `target/release/bundle`），并复制到 `release` 目录。安装包文件名跟随 `package.json` 中的版本号。

当前版本：`0.2.10`。

## 目录结构

```text
.
├─ src/                      Vue 前端
│  ├─ components/            通用组件，标题栏、侧栏、公告、更新
│  ├─ lib/                   配置、更新、公告解析
│  ├─ modules/               工具模块
│  │  ├─ print/              打印中心
│  │  ├─ convert/            文件转换
│  │  └─ settings/           设置
│  └─ stores/                Pinia 状态
├─ src-tauri/                Tauri / Rust
│  ├─ bin/                   SumatraPDF、PDFium
│  ├─ icons/                 应用图标
│  └─ src/cmds/              打印、改名、转换、应用命令
├─ CHANGELOG.md              版本更新记录，也是应用内公告的数据源
├─ dev.ps1                   开发模式
└─ build-release.ps1         发布打包
```

## 数据目录

默认目录：`%APPDATA%\MTool`

```text
%APPDATA%\MTool\
├─ config.json               配置
├─ data\                     模块数据，例如打印历史
├─ logs\                     运行日志
└─ location.json            自定义数据目录位置
```

数据目录可在设置页更改，现有配置、打印历史和日志会复制到新目录。

## 更新与公告

- 版本更新记录统一写在 `CHANGELOG.md`。
- 应用内「公告」直接读取 `CHANGELOG.md`，展示当前版本和过往更新记录，离线可用。
- 发布前先更新 `CHANGELOG.md` 和版本号，再提交、打 tag 并发布 Release。
- 「检查更新」使用 Tauri Updater：读取 Gitee 的 `update/latest.json`，失败后回退 GitHub Release。
- 更新包使用 Minisign 签名校验，下载完成后在软件内静默安装并重启。

## 相关文档

- [CHANGELOG.md](CHANGELOG.md)：版本更新记录
