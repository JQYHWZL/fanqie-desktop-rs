# 番茄小说桌面版 · 纯 Rust 原生重写替代版

从 [MoYiC6/fanqie-desktop](https://github.com/MoYiC6/fanqie-desktop) fork 并彻底重写：**移除 Tauri / WebView2 / Chromium / Node / React / Vite**，界面改为 `eframe + egui` 纯 Rust 原生绘制，短剧使用 Windows 原生 `IMFMediaEngine` 播放。复用原项目已验证的 Rust 协议/签名/解密核心（`appapi`、`appsign`、`hgsign`、`cenc`、`crypto`、`hongguo`、`chapters`、`account`、`offline` 等）。整套项目只需要 Rust 工具链，由 GitHub Actions 云端构建。

## 为什么内存占用更低

| 组成 | 原版 / 上一版 | 本版 |
| --- | --- | --- |
| 界面渲染 | WebView2（Chromium 内核）+ React | egui + OpenGL（纯 Rust，无浏览器进程） |
| 短剧播放 | `drama://` 自定义协议 + WebView `<video>` | `127.0.0.1` CENC 解密代理 + 系统 `IMFMediaEngine` 子窗口 |
| 进程模型 | 主进程 + 多个 `msedgewebview2.exe` | 单进程（4 条异步 IO 线程） |
| 运行时依赖 | WebView2 运行时、前端 JS/CSS | 仅系统 OpenGL 与 Media Foundation |

## 直接替换原软件

1. 从 [Releases](../../releases) 下载 `fanqie-desktop-2.1.0-win-x64.exe`（单文件，内嵌图标与全部资源）。
2. 关闭原番茄小说客户端，把该 exe 直接覆盖到原程序位置（如 `E:\番茄小说\fanqie-desktop.exe`）后双击启动。
3. 应用沿用同一数据目录，原数据原地承接：
   - Windows：`%APPDATA%\com.fanqie.desktop\data`
   - macOS：`~/Library/Application Support/com.fanqie.desktop/data`
   - Linux：`~/.local/share/com.fanqie.desktop/data`
4. 启动时自动扫描并合并 Electron 旧版（`%APPDATA%\fanqie-desktop\data`）、便携版（exe 同级 `data`）、`LOCALAPPDATA` 等位置的书架、阅读进度、分组、书签、阅读设置、登录 Cookie、设备注册信息与离线书，按书号去重、进度取较新者，并生成 `data/migration-report.json`。设置页可直接查看数据目录与迁移报告，一键打开目录和日志。

## 相比原版修复的问题

| 原版问题 | 本版处理 |
| --- | --- |
| 短剧只能播弹幕、画面出不来 | 在 `127.0.0.1` 随机端口起标准 HTTP/1.1 CENC 解密代理（`drama_proxy.rs` + `hongguo.rs`），交给 Windows 原生 `IMFMediaEngine` 在窗口内子 HWND 渲染，画面与系统音频均由硬件/系统解码；支持清晰度、倍速、音量、选集、连播与弹幕。 |
| 搜索只能出前 10 本、无法加载更多 | 原版 `search_books` 写死 `offset=0&count=10`。本版支持 `offset/count/search_id/passback` 游标分页，按关键词缓存会话、去重累积，界面提供「加载更多」，可在设置调整每页条数；短剧搜索同样支持翻页。 |
| 「新上架 / 发现好书」空白且无提示 | `gate.rs` + `rank.rs` 把空 `cell_data`、登录错误码/文案统一识别为结构化 `requiresLogin`，界面直接显示「需要登录番茄账号」和扫码登录入口，不再静默空白。 |
| 没有直接下载本地小说 | `download.rs` 支持整本或指定章节区间导出为 **TXT / Markdown / EPUB**（含自研最小 ZIP/EPUB 打包），后台任务带进度与取消；拒绝写入网页试读残章。 |
| 没有 Agent | `agent.rs` 暴露搜索、详情、目录、读正文、书架、加书架、下载小说、搜短剧、查登录/数据目录等 10 个工具；配置 OpenAI 兼容 API Key 后多步工具调用；**不配置 Key 也有内置本地意图 Agent**，开箱即用。 |
| 不知道数据存在哪、没有设置 | 侧边栏常驻显示数据目录，设置页展示数据目录、迁移报告、下载目录、登录状态、Agent 配置、阅读字号、外观与打开目录/日志按钮。 |

## 功能

- 书架（本地 + 云同步）、书籍详情、章节目录、阅读器（字号调节、网页试读提示）
- 榜单与书城频道（经典 / 知识 / 听书 / 漫画 / 新上架 / 发现好书）、搜索（小说 + 短剧）
- 红果短剧（原生解密播放、弹幕、清晰度、倍速、选集、自动连播）
- 本地整本导出（TXT / MD / EPUB）+ 原版离线缓存兼容
- 内置 Agent（本地意图引擎 + OpenAI 兼容 function calling）
- 番茄账号扫码登录、登录门禁提示、明暗主题

## 云端构建

本项目**不需要本地 Rust / Node 环境**。推送代码或 tag `v*` 会触发 `.github/workflows/build.yml`：

- `check`：在 Windows 上执行无浏览器依赖校验、`cargo check --all-targets` 与 `cargo test --lib`
- `build`：在 Windows / macOS / Linux 云端执行 `cargo build --release`，并校验 Windows exe 不含 `WebView2Loader.dll`
- Windows 产物为可直接覆盖的独立 `fanqie-desktop-*-win-x64.exe`；打 tag 时自动创建 Release

## 数据文件说明

`<数据目录>/data/` 下：

- `bookshelf.json` / `shelf_groups.json` / `bookmarks.json` / `settings.json` / `app_settings.json`：书架与设置
- `account.json`：番茄登录 Cookie（仅当前用户可读）；`device.json`：设备注册信息
- `offline/`：原版离线书缓存；`downloads/`（或自定义下载目录）：本版导出的 TXT/MD/EPUB
- `migration-report.json`：每次启动的旧版数据合并报告
- `agent_history.json`：Agent 对话记录
- `<数据目录>/logs/app.log`：运行日志

## 免责声明

非官方第三方客户端，与番茄小说、红果短剧及北京字节跳动科技有限公司无任何关联；仅供个人学习与技术研究，严禁商用。详见 [DISCLAIMER.md](./DISCLAIMER.md) 与 [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md)。
