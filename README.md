# 番茄小说桌面版 · Rust 重写替代版

从 [MoYiC6/fanqie-desktop](https://github.com/MoYiC6/fanqie-desktop) fork 并重写的应用层，保留并复用原项目已验证的 Rust 协议/签名/解密核心（`appapi`、`appsign`、`hgsign`、`cenc`、`crypto`、`hongguo`、`chapters`、`account`、`offline` 等），**移除 React / TypeScript / Node / Vite**，界面全部由 Rust 渲染，前端只剩一层约 200 行的 IPC 桥。整套项目只需要 Rust 工具链，**由 GitHub Actions 云端构建**。

## 直接替换原软件

1. 从 [Releases](../../releases) 或 [Actions](../../actions) 下载 `fanqie-desktop-*-win-x64.exe`（单文件便携版，已内嵌全部界面资源）。
2. 关闭原番茄小说客户端，把该 exe 改名/覆盖到原程序位置后直接启动；也可以运行 `fanqie-desktop-*-win-x64-setup.exe` 安装。
3. 应用仍使用同一 Tauri identifier `com.fanqie.desktop`，数据目录不变：
   - Windows：`%APPDATA%\com.fanqie.desktop\data`
   - macOS：`~/Library/Application Support/com.fanqie.desktop/data`
   - Linux：`~/.local/share/com.fanqie.desktop/data`
4. 启动时自动扫描并合并 Electron 旧版（`%APPDATA%\fanqie-desktop\data`）、便携版（exe 同级 `data`）、`LOCALAPPDATA` 等位置的书架、阅读进度、分组、书签、阅读设置、登录 Cookie、设备注册信息与离线书，按书号去重、进度取较新者，并生成 `data/migration-report.json`。设置页可直接查看数据目录与迁移报告，一键打开目录和日志。

## 相比原版修复的问题

| 原版问题 | 本版处理 |
| --- | --- |
| 短剧只能播弹幕、画面出不来 | 原版依赖 WebView 自定义协议 `drama://` 解密输出，Windows WebView2 的 Range/CORS 不稳定。本版在 `127.0.0.1` 随机端口启动标准 HTTP/1.1 解密代理（`drama_proxy.rs`），复用原 CENC 解密与 Range 分片逻辑，交给 `<video>` 直接播放，支持清晰度、倍速、选集、连播与弹幕。 |
| 搜索只能出前 10 本 | 原版 `search_books` 写死 `offset=0&count=10` 且命令忽略 `page`。本版 `appapi.rs` + `search.rs` 支持 `offset/count/search_id/passback` 游标分页，按关键词缓存会话、去重累积，界面提供「加载更多」，可在设置调整每页条数与最大页数；短剧搜索同样支持翻页。 |
| 「新上架 / 发现好书」空白且无提示 | `gate.rs` + `rank.rs` 把空 `cell_data`、登录错误码/文案统一识别为结构化 `requiresLogin`，界面直接显示「需要登录番茄账号」和扫码登录入口，不再静默空白。 |
| 没有直接下载本地小说 | `download.rs` 支持整本或指定章节区间导出为 **TXT / Markdown / EPUB**（含自研最小 ZIP/EPUB 打包），保存到可配置目录，后台任务带进度与取消；拒绝写入网页试读残章；也可在书籍详情页一键下载。 |
| 没有 Agent | `agent.rs` 把搜索、详情、目录、读正文、书架、加书架、下载小说、搜短剧、查登录/数据目录等暴露为 OpenAI 兼容工具；设置里填入兼容 API Key（OpenAI / DeepSeek / 通义 / Ollama 等）即可多步工具调用；**不配置 Key 也有内置本地意图 Agent**，开箱即用。 |
| 不知道数据存在哪、没有设置 | 侧边栏常驻显示数据目录，设置页展示数据目录、迁移报告、下载目录、登录状态、Agent 模型配置、阅读字号、外观与老板键，并提供打开按钮。 |

## 功能

- 书架（本地 + 云同步）、书籍详情、章节目录、阅读器（字号调节、漫画图片章节、网页试读提示）
- 发现好书榜单、书城频道（经典 / 知识 / 听书 / 新上架 / 漫画）、搜索（小说 + 短剧）
- 红果短剧（本地解密播放、弹幕、清晰度、倍速、选集、自动连播）
- 本地整本导出（TXT / MD / EPUB）+ 原版离线缓存命令兼容
- 内置 Agent（本地意图引擎 + OpenAI 兼容 function calling）
- 番茄账号扫码登录、登录门禁提示、老板键 `Alt+Q`、明暗主题
- 保留部分原版 IPC 命令名（`api_search` / `api_book_detail` / `api_chapters` / `api_chapter_content` / `offline_start` 等）便于平滑过渡

## 云端构建

本项目**不需要本地 Rust / Node 环境**。推送代码或 tag `v*` 会触发 `.github/workflows/build.yml`：

- `check`：在 Windows 上执行 `cargo check --all-targets` 与 `cargo test --lib`
- `build`：在 Windows / macOS / Linux 云端安装 `tauri-cli` 并打包
- Windows 产物包含可直接覆盖的独立 `fanqie-desktop-*-win-x64.exe` 与 NSIS 安装包；打 tag 时自动创建 Release

本地若有 Rust 工具链，也可执行 `cargo tauri build --manifest-path src-tauri/Cargo.toml` 复现。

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
