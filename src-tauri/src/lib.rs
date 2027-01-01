#![recursion_limit = "512"]

mod account;
mod agent;
mod applog;
mod appapi;
mod appsign;
mod bosskey;
mod cenc;
mod chapters;
mod crypto;
mod download;
mod drama_proxy;
mod fontdecode;
mod fonts;
mod gate;
mod hgsign;
mod hongguo;
mod migrate;
mod moyu;
mod offline;
mod rank;
mod search;
mod settings;
mod store;
mod ui;
mod util;
mod webapi;

use std::future::Future;
use std::sync::Arc;

use serde_json::{json, Value};
use tauri::{Manager, State, Theme, WebviewWindow, WindowEvent};
use tauri_plugin_opener::OpenerExt;

use appapi::AppApi;
use util::{str_of, R};

type Api<'a> = State<'a, Arc<AppApi>>;

/// 在同步的 UI 渲染命令里驱动异步后端请求
pub fn runtime_block_on<F: Future>(f: F) -> F::Output {
    tauri::async_runtime::block_on(f)
}

fn app_state() -> Value {
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "dataDir": util::data_dir().to_string_lossy(),
        "downloadDir": settings::download_dir().to_string_lossy(),
        "loggedIn": gate::logged_in(),
        "proxyPort": drama_proxy::port(),
        "migration": settings::migration_report(),
        "agentMode": if str_of(&settings::get()["agentApiKey"]).is_empty() { "local" } else { "llm" },
    })
}

// ---------------------------------------------------------------- UI 外壳与视图
#[tauri::command]
fn ui_boot() -> R<Value> {
    let state = app_state();
    Ok(json!({
        "shell": ui::shell(&state),
        "view": ui::view_shelf(),
        "state": state,
    }))
}

#[tauri::command]
fn ui_view(view: String, param: Option<String>, book: Option<String>) -> R<String> {
    let p = param.unwrap_or_default();
    let html = match view.as_str() {
        "shelf" => ui::view_shelf(),
        "home" => ui::view_home(&p),
        "channel" => {
            let tab: i64 = p.parse().unwrap_or(3);
            ui::view_channel(tab)
        }
        "book" => ui::view_book(&p),
        "reader" => {
            let (bid, cid) = match p.split_once('|') {
                Some((a, b)) => (a.to_string(), b.to_string()),
                None => (p.clone(), String::new()),
            };
            ui::view_reader(&bid, &cid)
        }
        "toc" => ui::view_toc(&p, book.as_deref().unwrap_or("")),
        "drama" => {
            let (sid, vid) = match p.split_once('|') {
                Some((a, b)) => (a.to_string(), b.to_string()),
                None => (p.clone(), String::new()),
            };
            ui::view_drama(&sid, &vid)
        }
        "search" => ui::view_search(&p, 0, "book", None),
        "downloads" => ui::view_downloads(book.as_deref().unwrap_or("")),
        "agent" => ui::view_agent(),
        "settings" => ui::view_settings(),
        _ => "<div class='empty'>未知的页面</div>".into(),
    };
    Ok(html)
}

#[tauri::command]
fn ui_modal(kind: String, param: String) -> R<String> {
    Ok(match kind.as_str() {
        "login" => ui::login_gate(&param, "请用番茄 App 扫码登录，解锁「新上架」「发现好书」及完整正文。"),
        _ => String::new(),
    })
}

#[tauri::command]
fn app_state_cmd() -> R<Value> {
    Ok(app_state())
}

#[tauri::command]
fn home_board(id: String) -> R<String> {
    Ok(ui::view_home(&id))
}

#[tauri::command]
fn channel_rank(api: Api<'_>, tab: i64, cell: String, algo: i64) -> R<String> {
    let data = runtime_block_on(rank::get_channel_rank_paged(api.inner().as_ref(), tab, &cell, algo, 0, 30))?;
    let books = data["books"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    Ok(books.iter().map(ui_book_card).collect())
}

#[tauri::command]
fn open_book(id: String) -> R<String> {
    Ok(ui::view_book(&id))
}

#[tauri::command]
fn read_book(id: String) -> R<String> {
    let mut chapters = runtime_block_on(webapi::get_chapters(&id));
    if chapters.as_array().map_or(true, |a| a.is_empty()) {
        chapters = offline::catalog(&id).unwrap_or(chapters);
    }
    let first = chapters.as_array().and_then(|a| a.first()).map(|c| str_of(&c["id"])).unwrap_or_default();
    let shelf = store::get_bookshelf();
    let last = shelf.as_array().and_then(|a| a.iter()
        .find(|i| str_of(&i["book"]["id"]) == id)
        .and_then(|i| {
            let lid = str_of(&i["lastReadChapterId"]);
            (!lid.is_empty()).then_some(lid)
        })).unwrap_or(first);
    let ids: Vec<String> = chapters.as_array().map(|a| a.iter().map(|c| str_of(&c["id"])).collect()).unwrap_or_default();
    chapters::register_book(&id, ids);
    Ok(ui::view_reader(&id, &last))
}

#[tauri::command]
fn read_chapter(book: String, id: String) -> R<String> {
    let _ = store::update_bookshelf_item(&book, json!({ "lastReadChapterId": id, "updatedAt": chrono::Utc::now().to_rfc3339() }));
    Ok(ui::view_reader(&book, &id))
}

#[tauri::command]
fn open_toc(book: String, id: String) -> R<String> {
    Ok(ui::view_toc(&book, &id))
}

#[tauri::command]
fn reader_font(delta: i64) -> R<Value> {
    let cfg = settings::get();
    let cur = cfg["fontSize"].as_i64().unwrap_or(19);
    let next = cur.saturating_add(delta).clamp(12, 36);
    settings::patch(json!({ "fontSize": next }))
}

#[tauri::command]
fn shelf_add(id: String, title: String, author: Option<String>, cover: Option<String>) -> R<Value> {
    let item = json!({
        "book": {
            "id": id,
            "title": title,
            "author": author.unwrap_or_default(),
            "cover": cover.unwrap_or_default(),
        },
        "updatedAt": chrono::Utc::now().to_rfc3339(),
    });
    Ok(store::add_to_bookshelf(item))
}

#[tauri::command]
async fn sync_cloud(_api: Api<'_>) -> R<Value> {
    let shelf = account::get_cloud_shelf().await?;
    if let Some(list) = shelf.as_array() {
        for item in list {
            let id = str_of(&item["book"]["id"]);
            if !id.is_empty() {
                let _ = store::add_to_bookshelf(item.clone());
            }
        }
    }
    Ok(json!({ "count": shelf.as_array().map(|a| a.len()).unwrap_or(0) }))
}

#[tauri::command]
fn appearance(app: tauri::AppHandle, mode: String) -> R<Value> {
    let saved = store::save_appearance(&mode)?;
    let theme = match saved.as_str() {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    };
    app.set_theme(theme);
    if let Some(w) = app.get_webview_window("main") {
        paint_window(&w);
    }
    Ok(json!({ "mode": saved }))
}

#[tauri::command]
fn settings_save(patch: Value) -> R<Value> {
    settings::patch(patch)
}

// ---------------------------------------------------------------- 搜索
#[tauri::command]
async fn search_do(api: Api<'_>, query: String, tab: String) -> R<String> {
    let q = query.trim().to_string();
    if q.is_empty() {
        return Ok(ui::view_search("", 0, &tab, None));
    }
    if tab == "drama" {
        let r = search::dramas(&q, 0).await;
        return Ok(ui::view_search(&q, 0, "drama", Some(&r)));
    }
    let r = search::books(api.inner().as_ref(), &q, 0).await;
    Ok(ui::view_search(&q, 0, "book", Some(&r)))
}

#[tauri::command]
async fn search_more(api: Api<'_>, query: String, page: i64) -> R<Value> {
    let r = search::books(api.inner().as_ref(), &query, page).await;
    let html = render_more_books(&r, &query, page);
    Ok(json!({
        "html": html,
        "total": r["total"],
        "hasMore": r["hasMore"],
        "page": page,
    }))
}

fn render_more_books(r: &Value, query: &str, page: i64) -> String {
    let books = r["books"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let page_size = settings::get_i64("searchPageSize", 20).max(1) as usize;
    let start = ((page.max(0) as usize) * page_size).min(books.len());
    let slice = &books[start..];
    let mut out = slice.iter().map(ui_book_card).collect::<String>();
    if r["hasMore"].as_bool().unwrap_or(false) {
        out.push_str(&format!(
            "<div class='more'><button class='primary' data-cmd='search_more' data-q='{}' data-page='{}'>加载更多（已显示 {} 本）</button></div>",
            ui::esc(query), page + 1, str_of(&r["total"])
        ));
    } else {
        out.push_str(&format!("<div class='end'>— 共 {} 本，已全部加载 —</div>", str_of(&r["total"])));
    }
    out
}

fn ui_book_card(b: &Value) -> String {
    let id = ui::esc(&str_of(&b["id"]));
    let title = ui::esc(&str_of(&b["title"]));
    let author = ui::esc(&str_of(&b["author"]));
    let cover = ui::esc(&str_of(&b["cover"]));
    let category = ui::esc(&str_of(&b["category"]));
    format!(
        "<div class='book-card' data-cmd='open_book' data-id='{id}'><div class='cover'>{}</div><div class='bc-body'><b>{title}</b><span class='muted'>{author}</span><small>{category}</small><div class='bc-actions'><button data-cmd='open_book' data-id='{id}'>详情</button><button data-cmd='quick_download' data-id='{id}'>下载</button></div></div></div>",
        if cover.is_empty() { "<div class='no-cover'>番</div>".into() } else { format!("<img src=\"{cover}\" loading=\"lazy\" alt=\"\">") }
    )
}

#[tauri::command]
async fn search_more_drama(query: String, offset: u64) -> R<String> {
    let r = search::dramas(&query, offset).await;
    let items = r["items"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let mut out = items.iter().map(|d| {
        let sid = ui::esc(&str_of(&d["id"]));
        let title = ui::esc(&str_of(&d["title"]));
        let cover = ui::esc(&str_of(&d["cover"]));
        let vid = ui::esc(&str_of(&d["firstVideoId"]));
        format!("<div class='drama-card' data-cmd='open_drama' data-series='{sid}' data-vid='{vid}'><div class='drama-cover'>{}</div><b>{title}</b></div>",
            if cover.is_empty() { "<div class='no-cover'>剧</div>".into() } else { format!("<img src=\"{cover}\" loading=\"lazy\" alt=\"\">") })
    }).collect::<String>();
    if r["hasMore"].as_bool().unwrap_or(false) {
        out.push_str(&format!("<div class='more'><button data-cmd='search_more_drama' data-q='{}' data-offset='{}'>加载更多短剧</button></div>", ui::esc(&query), ui::esc(&str_of(&r["offset"]))));
    }
    Ok(out)
}

// ---------------------------------------------------------------- 短剧
#[tauri::command]
fn drama_do_search(query: String) -> R<String> {
    let r = runtime_block_on(search::dramas(&query, 0));
    Ok(ui::view_search(&query, 0, "drama", Some(&r)))
}

#[tauri::command]
fn drama_ep(series: String, vid: String) -> R<String> {
    Ok(ui::view_drama(&series, &vid))
}

#[tauri::command]
fn drama_retry(vid: String) -> R<Value> {
    let info = runtime_block_on(hongguo::play(&vid))?;
    Ok(info)
}

#[tauri::command]
fn drama_quality(video_id: String, q: String) -> R<Value> {
    let info = runtime_block_on(hongguo::play(&video_id))?;
    let streams = info["streams"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let picked = streams.iter().find(|s| str_of(&s["definition"]) == q)
        .or_else(|| streams.first())
        .ok_or("没有可用清晰度")?;
    Ok(json!({ "src": picked["src"], "definition": picked["definition"] }))
}

#[tauri::command]
async fn drama_danmaku(series: String, vid: String, start_ms: u64, duration_ms: u64, cursor: String) -> R<Value> {
    crate::hongguo::danmaku(&series, &vid, start_ms, duration_ms, &cursor).await
}

// ---------------------------------------------------------------- 下载
#[tauri::command]
async fn download_start(api: Api<'_>, book: String, format: String, dir: String, from: i64, to: i64) -> R<Value> {
    let mut id = book.trim().to_string();
    if !id.is_empty() && !id.bytes().all(|b| b.is_ascii_digit()) {
        let found = search::books(api.inner().as_ref(), &id, 0).await;
        id = str_of(&found["books"][0]["id"]);
        if id.is_empty() {
            return Err(format!("没有找到「{book}」相关书籍，请填写书号或换关键词"));
        }
    }
    let task_id = download::start(api.inner().clone(), &id, &format, &dir, from, to).await?;
    Ok(json!({ "taskId": task_id, "message": "下载已开始" }))
}

#[tauri::command]
async fn quick_download(api: Api<'_>, id: String) -> R<Value> {
    let fmt = settings::get_str("downloadFormat");
    let fmt = if fmt.is_empty() { "txt".to_string() } else { fmt };
    let task_id = download::start(api.inner().clone(), &id, &fmt, "", 0, 0).await?;
    Ok(json!({ "taskId": task_id, "message": "已开始后台下载" }))
}

#[tauri::command]
fn download_status() -> R<Value> {
    Ok(download::list())
}

#[tauri::command]
fn download_cancel(id: String) -> R<bool> {
    Ok(download::cancel(&id))
}

// ---------------------------------------------------------------- Agent
#[tauri::command]
async fn agent_chat(api: Api<'_>, message: String) -> R<Value> {
    agent::chat(api.inner().clone(), message).await
}

#[tauri::command]
fn agent_clear() -> R<()> {
    agent::clear();
    Ok(())
}

// ---------------------------------------------------------------- 番茄账号
#[tauri::command]
async fn account_qrcode() -> R<Value> {
    account::get_qrcode().await
}

#[tauri::command]
async fn account_check_qrcode(token: String) -> R<Value> {
    account::check_qrcode(&token).await
}

#[tauri::command]
async fn account_user() -> R<Value> {
    Ok(account::get_user().await)
}

#[tauri::command]
async fn account_logout() -> R<()> {
    account::logout().await;
    Ok(())
}

// ---------------------------------------------------------------- 目录 / 工具
#[tauri::command]
fn open_data_dir(app: tauri::AppHandle) -> R<()> {
    let dir = util::data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener().reveal_item_in_dir(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_download_dir(app: tauri::AppHandle) -> R<()> {
    let dir = settings::download_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener().reveal_item_in_dir(&dir).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_log_dir(app: tauri::AppHandle) -> R<()> {
    crate::applog!("打开日志目录 v{}", env!("CARGO_PKG_VERSION"));
    app.opener().reveal_item_in_dir(applog::dir().join("app.log")).map_err(|e| e.to_string())
}

#[tauri::command]
fn app_log(text: String) -> R<()> {
    crate::applog!("{text}");
    Ok(())
}

#[tauri::command]
fn app_get_boss_key() -> R<Value> {
    Ok(bosskey::status())
}

#[tauri::command]
fn app_set_boss_key(app: tauri::AppHandle, accelerator: String) -> R<Value> {
    bosskey::set(&app, &accelerator)
}

// ---------------------------------------------------------------- 原版兼容命令
#[tauri::command]
async fn api_search(api: Api<'_>, query: String, page: Option<i64>) -> R<Value> {
    Ok(search::books(api.inner().as_ref(), &query, page.unwrap_or(0)).await)
}

#[tauri::command]
async fn api_book_detail(book_id: String) -> R<Value> {
    let mut d = webapi::get_book_detail(&book_id).await;
    if str_of(&d["id"]).is_empty() {
        d = offline::detail(&book_id).unwrap_or(d);
    }
    Ok(d)
}

#[tauri::command]
async fn api_chapters(book_id: String) -> R<Value> {
    let mut c = webapi::get_chapters(&book_id).await;
    if c.as_array().map_or(true, |a| a.is_empty()) {
        c = offline::catalog(&book_id).unwrap_or(c);
    }
    Ok(c)
}

#[tauri::command]
async fn api_chapter_content(api: Api<'_>, item_id: String, prefetch: Option<bool>) -> R<Value> {
    let got = chapters::get_chapter(api.inner().clone(), &item_id, prefetch.unwrap_or(false)).await;
    match got {
        Ok(d) => Ok(json!({ "content": d.content, "paraIdx": d.para_idx, "images": d.images })),
        Err(_) => {
            let mut web = webapi::get_chapter_content(&item_id).await;
            web["partial"] = json!(true);
            Ok(web)
        }
    }
}

#[tauri::command]
async fn offline_start(api: Api<'_>, book_id: String) -> R<Value> {
    offline::start(api.inner().clone(), &book_id).await
}

#[tauri::command]
fn offline_list() -> R<Value> {
    Ok(offline::list())
}

#[tauri::command]
async fn comment_list(api: Api<'_>, item_id: String, book_id: String, para_index: i64, cursor: Option<String>, sort: Option<i64>) -> R<Value> {
    api.comment_list(&item_id, &book_id, para_index, &cursor.unwrap_or_default(), sort.unwrap_or(1), &account::get_cookie_header()).await
}

#[tauri::command]
async fn audio_tones(api: Api<'_>, book_id: String) -> R<Value> {
    api.audio_tones(&book_id).await
}

#[tauri::command]
fn store_get_bookshelf() -> R<Value> {
    Ok(store::get_bookshelf())
}

#[tauri::command]
fn store_get_settings() -> R<Value> {
    Ok(settings::get())
}

// ---------------------------------------------------------------- 启动
fn paint_window(window: &WebviewWindow) {
    let dark = match store::get_appearance().as_str() {
        "dark" => true,
        "light" => false,
        _ => window.theme().map(|t| t == Theme::Dark).unwrap_or(false),
    };
    let color = if dark { tauri::window::Color(0x1c, 0x1d, 0x1b, 0xFF) } else { tauri::window::Color(0xFA, 0xF9, 0xF5, 0xFF) };
    let _ = window.set_background_color(Some(color));
}

fn apply_appearance(app: &tauri::AppHandle, mode: &str) {
    let theme = match mode {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    };
    app.set_theme(theme);
    if let Some(w) = app.get_webview_window("main") {
        paint_window(&w);
    }
}

/// 在 Tauri 初始化之前推断应用数据根目录，使最早期失败也能写入 logs/app.log
fn early_root() -> Option<std::path::PathBuf> {
    let id = "com.fanqie.desktop";
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|h| std::path::PathBuf::from(h).join("Library/Application Support"));
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")));
    base.map(|p| p.join(id))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Some(root) = early_root() {
        util::init_root(root);
    }
    crate::applog!("进程启动 v{} {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        crate::applog!("发生 panic：{info}");
        default_hook(info);
    }));
    let api = Arc::new(AppApi::new());
    let res = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(api.clone())
        // 保留原协议作为兜底；主播放链路走 127.0.0.1 本地 HTTP 代理
        .register_asynchronous_uri_scheme_protocol(hongguo::SCHEME, |_ctx, req, responder| {
            tauri::async_runtime::spawn(async move { responder.respond(hongguo::serve(req).await) });
        })
        .setup(move |app| {
            let root = app.path().app_data_dir()?;
            util::init_root(root.clone());
            crate::applog!("启动 Rust 重写版 v{} {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
            let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
            let report = migrate::run(&root, exe_dir);
            crate::applog!("数据目录 {}；迁移来源 {} 个，合并 {} 本书", root.display(), report.sources.len(), report.books_merged);

            let handle = app.handle().clone();
            apply_appearance(&handle, &store::get_appearance());
            if let Some(window) = app.get_webview_window("main") {
                let w = window.clone();
                window.on_window_event(move |event| {
                    if matches!(event, WindowEvent::ThemeChanged(_)) {
                        paint_window(&w);
                    }
                });
            }
            match drama_proxy::start() {
                Ok(port) => crate::applog!("短剧本地代理已启动：127.0.0.1:{port}"),
                Err(e) => crate::applog!("短剧本地代理启动失败：{e}"),
            }
            bosskey::register(&handle);
            let warm_api = api.clone();
            tauri::async_runtime::spawn(async move { warm_api.warm().await; });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ui_boot, ui_view, ui_modal, app_state_cmd, home_board, channel_rank, open_book, read_book,
            read_chapter, open_toc, reader_font, shelf_add, sync_cloud, appearance, settings_save,
            search_do, search_more, search_more_drama,
            drama_do_search, drama_ep, drama_retry, drama_quality, drama_danmaku,
            download_start, quick_download, download_status, download_cancel,
            agent_chat, agent_clear,
            account_qrcode, account_check_qrcode, account_user, account_logout,
            open_data_dir, open_download_dir, open_log_dir, app_log,
            app_get_boss_key, app_set_boss_key,
            api_search, api_book_detail, api_chapters, api_chapter_content,
            offline_start, offline_list, comment_list, audio_tones,
            store_get_bookshelf, store_get_settings
        ])
        .run(tauri::generate_context!());
    if let Err(e) = res {
        crate::applog!("启动失败：{e}");
        eprintln!("启动失败：{e}");
    }
}
