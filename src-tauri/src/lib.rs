//! 番茄小说桌面客户端（纯 Rust 原生版）
//!
//! 全部后端协议、解密、书架、下载、Agent 与数据迁移均为 Rust；
//! 界面使用 eframe/egui 原生绘制，不嵌入 WebView2 / Chromium / Node / React。

#![recursion_limit = "512"]

pub mod account;
pub mod agent;
pub mod appapi;
pub mod booksearch;
pub mod applog;
pub mod appsign;
pub mod cenc;
pub mod chapters;
pub mod crypto;
pub mod download;
pub mod drama_proxy;
pub mod fontdecode;
pub mod fonts;
pub mod gate;
pub mod gui;
pub mod hgsign;
pub mod intent;
pub mod hongguo;
pub mod migrate;
pub mod mcp;
pub mod offline;
pub mod rank;
pub mod search;
pub mod settings;
pub mod store;
pub mod util;
pub mod webapi;

use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use appapi::AppApi;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
static APP_API: OnceLock<Arc<AppApi>> = OnceLock::new();

pub fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(4)
            .thread_name("fanqie-io")
            .build()
            .expect("无法创建异步运行时")
    })
}

pub fn spawn_bg<F>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(future)
}

pub fn runtime_block_on<F: Future>(future: F) -> F::Output {
    runtime().block_on(future)
}

pub fn api() -> Arc<AppApi> {
    APP_API
        .get_or_init(|| Arc::new(AppApi::new()))
        .clone()
}

/// 在图形界面初始化之前推断数据根目录，使最早期失败也能写入 logs/app.log。
/// 与原版保持同一个 identifier，确保旧数据原地承接。
pub fn early_root() -> Option<PathBuf> {
    let id = "com.fanqie.desktop";
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    base.map(|p| p.join(id))
}

/// 启动初始化：日志、panic 落盘、旧版/便携版数据自动承接、短剧本地解密代理。
pub fn startup() -> PathBuf {
    let root = early_root().unwrap_or_else(|| PathBuf::from("."));
    util::init_root(root.clone());
    crate::applog!(
        "进程启动 v{} {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        crate::applog!("发生 panic：{info}");
        default_hook(info);
    }));

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let report = migrate::run(&root, exe_dir);
    crate::applog!(
        "数据目录 {}；迁移来源 {} 个，合并 {} 本书",
        root.display(),
        report.sources.len(),
        report.books_merged
    );

    match drama_proxy::start() {
        Ok(p) => crate::applog!("短剧本地解密代理已启动，端口 {p}"),
        Err(e) => crate::applog!("短剧本地解密代理启动失败：{e}"),
    }

    let warm = api();
    spawn_bg(async move { warm.warm().await });
    mcp::start_http_if_enabled();
    root
}

pub fn run() {
    startup();
    gui::run();
}
