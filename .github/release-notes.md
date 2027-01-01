## 番茄小说桌面版 · 纯 Rust 原生版 v2.2.0

### 本轮新增与修复

- **全页面可上下滚动**：发现、搜索、书架、短剧、本地下载、Agent、设置统一加上垂直滚动；搜索支持「加载更多」游标分页（小说与短剧）。
- **阅读器完整工具栏**：目录、书签 / 书签夹、书内搜索、Aa 排版面板、上一章 / 下一章、深浅色切换；滚动模式滑到底自动接下一章。
- **Aa 排版面板（照原版）**：滚动 / 翻页、字号、行距、段距、缩进、宽度、字体、阅读主题（跟随应用 / 象牙 / 纸张 / 羊皮纸 / 护眼绿 / 雾蓝 / 夜间 / 墨黑）。
- **书签与书内搜索**：章节书签增删改与一键跳转；按章节标题与当前章节正文搜索并高亮。
- **扩充设置页**：外观、搜索每页条数、默认下载格式与目录、下载记住目录、阅读排版默认值、Agent 接口配置、MCP 服务开关与端口、数据目录与迁移报告、日志入口。
- **修复短剧播放失败**：`0xC00D36E6 (MF_E_ATTRIBUTENOTFOUND)` 根因是缺少 `MF_MEDIA_ENGINE_CALLBACK` 事件回调属性，已补齐 COM 回调，媒体引擎初始化日志确认为 `OK`。
- **对外 MCP 服务**：支持 `--mcp` stdio 模式（供 Claude Desktop / WorkBuddy 等直接拉起）与设置页开启的本地 HTTP `http://127.0.0.1:<port>/mcp`（Streamable HTTP / JSON-RPC 2.0），暴露 10 个工具：`search_books`、`book_detail`、`book_chapters`、`read_chapter`、`get_bookshelf`、`add_to_bookshelf`、`download_novel`、`search_dramas`、`drama_episodes`、`login_status`。

### 直接覆盖安装（Windows）

下载 `fanqie-desktop-2.2.0-win-x64.exe`（单文件，内嵌图标与全部资源），关闭旧版后直接覆盖原 exe 即可，书架、阅读进度、登录态、离线书自动沿用与合并。未做代码签名，SmartScreen 点「更多信息 → 仍要运行」。

### 免责声明

非官方第三方客户端，仅供个人学习与技术研究，严禁商用。详见 DISCLAIMER.md。
