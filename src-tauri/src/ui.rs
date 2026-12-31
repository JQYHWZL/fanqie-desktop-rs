//! 界面由 Rust 生成，前端只保留一层极薄的 IPC 桥（ui/bridge.js），不依赖 Node / React / Vite。
//! 这样整套应用只需 Rust 工具链即可在 CI 中完成构建，也便于把「数据目录、登录门禁、
//! 搜索分页、下载任务、Agent 工具轨迹」等后端状态直接渲染到界面上。

use serde_json::Value;

use crate::util::{str_of, truthy};

pub fn esc(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn sv(v: &Value) -> String {
    str_of(v)
}

fn attr(v: &Value) -> String {
    esc(&sv(v))
}

pub fn shell(state: &Value) -> String {
    let data_dir = esc(&sv(&state["dataDir"]));
    format!(
        r#"<aside class="side">
  <div class="brand"><span class="logo">番</span><div><b>番茄小说 · Rust</b><small>替代版 v{version}</small></div></div>
  <div class="nav" id="nav">
    <button data-nav="shelf" class="on">📚 书架</button>
    <button data-nav="home">✨ 发现好书</button>
    <button data-nav="channel:3">🆕 新上架</button>
    <button data-nav="drama">🎬 短剧</button>
    <button data-nav="search">🔍 搜索</button>
    <button data-nav="downloads">⬇️ 本地下载</button>
    <button data-nav="agent">🤖 Agent</button>
    <button data-nav="settings">⚙️ 设置</button>
  </div>
  <div class="side-foot">
    <div class="dir-tip" title="{data_dir}">数据目录<br><code>{data_dir}</code></div>
    <button class="link" data-cmd="open_data_dir">打开数据目录</button>
  </div>
</aside>
<main class="main">
  <header class="topbar">
    <div class="crumb" id="crumb">书架</div>
    <div class="top-actions">
      <button id="login-btn" data-cmd="open_login">{login_label}</button>
      <button data-cmd="open_settings">⚙️ 设置</button>
    </div>
  </header>
  <div id="view" class="view"></div>
</main>
<div id="modal" class="modal-wrap hidden"></div>
<div id="toast" class="toast hidden"></div>
<div id="poll-slot"></div>"#,
        version = esc(env!("CARGO_PKG_VERSION")),
        data_dir = data_dir,
        login_label = if state["loggedIn"].as_bool().unwrap_or(false) { "✅ 已登录" } else { "🔑 登录番茄账号" }
    )
}

pub fn login_gate(feature: &str, reason: &str) -> String {
    format!(
        r#"<div class="gate">
  <div class="gate-icon">🔒</div>
  <h3>「{}」需要登录番茄账号</h3>
  <p>{}</p>
  <div class="gate-actions">
    <button class="primary" data-cmd="open_login">扫码登录解锁</button>
    <button data-cmd="ui_view" data-view="home">返回发现好书</button>
  </div>
</div>"#,
        esc(feature),
        esc(reason)
    )
}

fn book_card(b: &Value) -> String {
    let id = attr(&b["id"]);
    let cover = attr(&b["cover"]);
    let title = attr(&b["title"]);
    let author = attr(&b["author"]);
    let category = attr(&b["category"]);
    let desc = attr(&b["description"]);
    let score = attr(&b["score"]);
    format!(
        r#"<div class="book-card" data-cmd="open_book" data-id="{id}">
  <div class="cover">{cover_img}</div>
  <div class="bc-body"><b title="{title}">{title}</b><span class="muted">{author}</span>
  <small>{category}{score}</small><p class="desc">{desc}</p>
  <div class="bc-actions"><button data-cmd="open_book" data-id="{id}">详情</button><button data-cmd="quick_download" data-id="{id}">下载</button></div>
  </div>
</div>"#,
        cover_img = if cover.is_empty() { "<div class='no-cover'>番</div>".to_string() } else { format!("<img src=\"{cover}\" loading=\"lazy\" alt=\"\">") },
        title = title,
        author = if author.is_empty() { "未知作者".to_string() } else { author },
        category = if category.is_empty() { String::new() } else { format!(" · {category}") },
        score = if score.is_empty() { String::new() } else { format!(" · ⭐{score}") },
        desc = if desc.len() > 72 { format!("{}…", &desc[..desc.floor_char_boundary(72)]) } else { desc },
        id = id,
    )
}

fn drama_card(d: &Value) -> String {
    let sid = or_empty(attr(&d["id"]), &attr(&d["series_id"]));
    let title = or_empty(attr(&d["title"]), &attr(&d["name"]));
    let cover = attr(&d["cover"]);
    let eps = or_empty(sv(&d["episodeCount"]), &sv(&d["episode_cnt"]));
    let vid = or_empty(attr(&d["firstVideoId"]), &attr(&d["vid"]));
    format!(
        r#"<div class="drama-card" data-cmd="open_drama" data-series="{sid}" data-vid="{vid}">
  <div class="drama-cover">{cover_img}<span class="ep-badge">{eps} 集</span></div>
  <b>{title}</b>
</div>"#,
        cover_img = if cover.is_empty() { "<div class='no-cover'>剧</div>".to_string() } else { format!("<img src=\"{cover}\" loading=\"lazy\" alt=\"\">") },
        sid = sid, title = title, eps = if eps.is_empty() { "?" } else { &eps }, vid = vid
    )
}

fn or_empty(s: String, fallback: &str) -> String {
    if s.is_empty() { fallback.to_string() } else { s }
}

trait FloorCharBoundary {
    fn floor_char_boundary(&self, n: usize) -> usize;
}
impl FloorCharBoundary for String {
    fn floor_char_boundary(&self, mut n: usize) -> usize {
        while n > 0 && !self.is_char_boundary(n) { n -= 1; }
        n
    }
}

// ---------------------------------------------------------------- 书架
pub fn view_shelf() -> String {
    let shelf = crate::store::get_bookshelf();
    let items = shelf.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let mut cards = String::new();
    for item in items {
        let b = &item["book"];
        let id = attr(&b["id"]);
        let title = attr(&b["title"]);
        let author = attr(&b["author"]);
        let cover = attr(&b["cover"]);
        let chapter = or_empty(attr(&item["lastReadChapterTitle"]), "尚未阅读");
        let updated = attr(&item["updatedAt"]);
        cards.push_str(&format!(
            r#"<div class="shelf-card" data-cmd="open_book" data-id="{id}">
  <div class="cover">{cover_img}</div>
  <div class="sc-body"><b>{title}</b><span class="muted">{author}</span>
    <small>读到：{chapter}</small><small class="muted">{updated}</small>
    <div class="bc-actions"><button data-cmd="read_book" data-id="{id}">继续阅读</button><button data-cmd="quick_download" data-id="{id}">下载</button></div>
  </div>
</div>"#,
            id = id, title = title, author = author, chapter = chapter, updated = &updated[..updated.floor_char_boundary(19)],
            cover_img = if cover.is_empty() { "<div class='no-cover'>番</div>".to_string() } else { format!("<img src=\"{cover}\" loading=\"lazy\" alt=\"\">") }
        ));
    }
    format!(
        r#"<div class="page-head"><h1>我的书架</h1>
<div class="row"><button data-cmd="sync_cloud">☁️ 同步云书架</button><button data-cmd="ui_view" data-view="home">发现好书</button><button data-cmd="ui_view" data-view="downloads">本地下载</button></div></div>
{}"#,
        if cards.is_empty() { "<div class='empty'>书架还是空的，去「发现好书」或「搜索」挑一本吧。</div>".to_string() }
        else { format!("<div class='grid'>{}</div>", cards) }
    )
}

// ---------------------------------------------------------------- 发现好书 / 频道
pub fn view_home(board: &str) -> String {
    let boards = crate::rank::get_rank_boards();
    let board = if board.is_empty() { "recommend" } else { board };
    let mut tabs = String::new();
    if let Some(list) = boards.as_array() {
        for b in list {
            let id = attr(&b["id"]);
            let on = if id == board { " on" } else { "" };
            tabs.push_str(&format!("<button class='chip{on}' data-cmd='home_board' data-id='{id}'>{}</button>", attr(&b["name"])));
        }
    }
    let data = crate::runtime_block_on(crate::rank::get_rank_board(board));
    let gate = crate::gate::empty_or_login("发现好书", data["books"].as_array().map_or(true, |a| a.is_empty()), Some(&data));
    let body = if gate != crate::gate::Gate::Ok {
        login_gate("发现好书", &sv(&crate::gate::gate_json(&gate)["reason"]))
    } else {
        let books = data["books"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        if books.is_empty() {
            "<div class='empty'>该榜单暂无数据，可换一个榜单或登录后再试。</div>".into()
        } else {
            format!("<h2>{}</h2><p class='muted'>{}</p><div class='grid'>{}</div>",
                attr(&data["name"]), attr(&data["desc"]),
                books.iter().map(book_card).collect::<String>())
        }
    };
    format!(
        r#"<div class="page-head"><h1>发现好书</h1><button data-cmd="ui_view" data-view="channel:3">🆕 新上架频道</button></div>
<div class="chips">{tabs}</div>{body}"#
    )
}

pub fn view_channel(tab: i64) -> String {
    let names = ["", "经典", "知识", "听书", "新上架", "漫画"];
    let name = names.get(tab as usize).copied().unwrap_or("书城");
    let mut tabs = String::new();
    for (i, n) in names.iter().enumerate().skip(1) {
        let on = if i as i64 == tab { " on" } else { "" };
        tabs.push_str(&format!("<button class='chip{on}' data-cmd='ui_view' data-view='channel:{i}'>{n}</button>"));
    }
    let api = crate::appapi::AppApi::new();
    let data = match crate::runtime_block_on(rank_channel(api, tab, name)) {
        Ok(v) => v,
        Err(e) => {
            let g = crate::gate::classify_error(name, &e);
            if g != crate::gate::Gate::Ok {
                crate::gate::gate_json(&g)
            } else {
                serde_json::json!({ "requiresLogin": false, "error": e, "sections": [] })
            }
        }
    };
    let body = if data["requiresLogin"].as_bool().unwrap_or(false) {
        login_gate(name, &or_empty(sv(&data["reason"]), "部分频道由番茄服务端按登录账号下发，扫码登录即可查看。"))
    } else if let Some(err) = data["error"].as_str().filter(|e| !e.is_empty()) {
        format!("<div class='empty'>加载失败：{}<br><button data-cmd='ui_view' data-view='channel:{tab}'>重试</button></div>", esc(err))
    } else {
        let sections = data["sections"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        if sections.is_empty() {
            format!("<div class='empty'>「{name}」暂时没有可展示的内容。如果该栏目在番茄 App 里需要登录，请先扫码登录。</div>")
        } else {
            sections.iter().map(|sec| {
                let sid = attr(&sec["id"]);
                let sname = attr(&sec["name"]);
                let books = sec["books"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
                let ranks: String = sec["ranks"].as_array().map(|rs| rs.iter().map(|r| {
                    format!("<button class='chip' data-cmd='channel_rank' data-tab='{tab}' data-cell='{sid}' data-algo='{}'>{}</button>",
                        attr(&r["algo"]), attr(&r["name"]))
                }).collect()).unwrap_or_default();
                format!("<section class='sect'><h2>{}</h2><div class='chips'>{}</div><div class='grid'>{}</div></section>",
                    sname, ranks, books.iter().map(book_card).collect::<String>())
            }).collect::<String>()
        }
    };
    format!("<div class='page-head'><h1>书城 · {name}</h1></div><div class='chips'>{tabs}</div>{body}")
}

async fn rank_channel(api: crate::appapi::AppApi, tab: i64, name: &str) -> crate::util::R<Value> {
    crate::rank::get_channel_gated(&api, tab, name).await
}

// ---------------------------------------------------------------- 书籍详情 / 阅读器
pub fn view_book(book_id: &str) -> String {
    let mut d = crate::runtime_block_on(crate::webapi::get_book_detail(book_id));
    if str_of(&d["id"]).is_empty() {
        d = crate::offline::detail(book_id).unwrap_or(d);
    }
    let title = attr(&d["title"]);
    let author = attr(&d["author"]);
    let cover = attr(&d["cover"]);
    let desc = attr(&d["description"]);
    let id = esc(book_id);
    format!(
        r#"<div class="detail">
  <div class="detail-cover">{cover_img}</div>
  <div class="detail-info">
    <h1>{title}</h1><p class="muted">作者：{author} · {cat} · {words} 字 · {status}</p>
    <p class="desc">{desc}</p>
    <div class="row">
      <button class="primary" data-cmd="read_book" data-id="{id}">开始阅读</button>
      <button data-cmd="shelf_add" data-id="{id}" data-title="{title}" data-author="{author}" data-cover="{cover}">加入书架</button>
      <button data-cmd="ui_view" data-view="downloads" data-book="{id}">下载到本地</button>
      <button data-cmd="quick_download" data-id="{id}">一键下载 TXT</button>
    </div>
  </div>
</div>"#,
        cover_img = if cover.is_empty() { "<div class='no-cover'>番</div>".to_string() } else { format!("<img src=\"{cover}\" alt=\"\">") },
        title = title, author = author, desc = desc, id = id,
        cat = attr(&d["category"]), words = attr(&d["wordCount"]), status = attr(&d["status"])
    )
}

pub fn view_reader(book_id: &str, item_id: &str) -> String {
    let api = std::sync::Arc::new(crate::appapi::AppApi::new());
    let mut chapters = crate::runtime_block_on(crate::webapi::get_chapters(book_id));
    if chapters.as_array().map_or(true, |a| a.is_empty()) {
        chapters = crate::offline::catalog(book_id).unwrap_or(chapters);
    }
    let list = chapters.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let cur = item_id;
    let cur_idx = list.iter().position(|c| str_of(&c["id"]) == cur).unwrap_or(0);
    let prev = if cur_idx > 0 { attr(&list[cur_idx - 1]["id"]) } else { String::new() };
    let next = if cur_idx + 1 < list.len() { attr(&list[cur_idx + 1]["id"]) } else { String::new() };
    let title = or_empty(attr(&list.get(cur_idx).map(|c| &c["title"]).unwrap_or(&Value::Null)), "正文");
    let ids: Vec<String> = list.iter().map(|c| str_of(&c["id"])).collect();
    crate::chapters::register_book(book_id, ids);
    let cfg = crate::settings::get();
    let font = cfg["fontSize"].as_i64().unwrap_or(19);
    let width = cfg["pageWidth"].as_i64().unwrap_or(760);
    let content = if cur.is_empty() {
        "<p class='muted'>请选择章节</p>".into()
    } else {
        match crate::runtime_block_on(crate::chapters::get_chapter(api, cur, false)) {
            Ok(data) => {
                let text = data.content;
                if text.trim().starts_with('{') {
                    let imgs = crate::chapters::comic_images(&text);
                    if let Some(images) = imgs {
                        images.iter().map(|i| format!("<img class='comic-img' src=\"{}\" loading=\"lazy\">", esc(&i.url))).collect()
                    } else { format!("<p>{}</p>", esc(&text)) }
                } else {
                    text.split('\n').filter(|l| !l.trim().is_empty())
                        .map(|l| format!("<p>{}</p>", esc(l))).collect()
                }
            }
            Err(e) => {
                let gate = crate::gate::classify_error("阅读正文", &e);
                if gate != crate::gate::Gate::Ok {
                    login_gate("阅读正文", &sv(&crate::gate::gate_json(&gate)["reason"]))
                } else {
                    let web = crate::runtime_block_on(crate::webapi::get_chapter_content(cur));
                    let c = crate::fontdecode::decode_text(&str_of(&web["content"]));
                    if c.is_empty() {
                        format!("<div class='empty'>正文加载失败：{}<br><button data-cmd='reader_reload'>重试</button></div>", esc(&e))
                    } else {
                        format!("<div class='notice'>当前为网页试读内容，登录或重试 App 接口可获取完整正文</div>{}",
                            c.split('\n').map(|l| format!("<p>{}</p>", esc(l))).collect::<String>())
                    }
                }
            }
        }
    };
    let bid = esc(book_id);
    let cid = esc(cur);
    format!(
        r#"<div class="reader" style="--font-size:{font}px;--reader-width:{width}px">
  <div class="reader-bar">
    <button data-cmd="open_book" data-id="{bid}">← 详情</button>
    <span class="rtitle">{title}</span>
    <div class="row">
      <button data-cmd="reader_font" data-delta="-1">A-</button>
      <button data-cmd="reader_font" data-delta="1">A+</button>
      <button data-cmd="open_toc" data-book="{bid}" data-id="{cid}">目录 ({n})</button>
      <button data-cmd="shelf_add" data-id="{bid}" data-title="{title}">加书架</button>
      <button data-cmd="quick_download" data-id="{bid}">下载全书</button>
    </div>
  </div>
  <div class="reader-body"><article>{content}</article></div>
  <div class="reader-nav">
    <button data-cmd="read_chapter" data-book="{bid}" data-id="{prev}" {prev_dis}>← 上一章</button>
    <button data-cmd="read_chapter" data-book="{bid}" data-id="{next}" {next_dis}>下一章 →</button>
  </div>
  <div id="toc-slot"></div>
</div>"#,
        font = font, width = width, bid = bid, cid = cid, title = title, content = content, n = list.len(),
        prev = prev, next = next,
        prev_dis = if prev.is_empty() { "disabled" } else { "" },
        next_dis = if next.is_empty() { "disabled" } else { "" }
    )
}

pub fn view_toc(book_id: &str, current: &str) -> String {
    let mut chapters = crate::runtime_block_on(crate::webapi::get_chapters(book_id));
    if chapters.as_array().map_or(true, |a| a.is_empty()) {
        chapters = crate::offline::catalog(book_id).unwrap_or(chapters);
    }
    let list = chapters.as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let bid = esc(book_id);
    let items: String = list.iter().enumerate().map(|(i, c)| {
        let cid = attr(&c["id"]);
        let on = if str_of(&c["id"]) == current { " on" } else { "" };
        format!("<button class='toc-item{on}' data-cmd='read_chapter' data-book='{bid}' data-id='{cid}'>{}. {}</button>", i + 1, attr(&c["title"]))
    }).collect();
    format!("<div class='drawer'><div class='drawer-head'><b>目录（{} 章）</b><button data-cmd='close_toc'>关闭</button></div><div class='toc-list'>{}</div></div>", list.len(), items)
}

// ---------------------------------------------------------------- 短剧
pub fn view_drama(series_id: &str, video_id: &str) -> String {
    let sid = series_id.trim();
    if sid.is_empty() {
        let data = crate::runtime_block_on(crate::hongguo::rank("", "", 0, "", &[]))
            .unwrap_or_else(|e| { crate::applog!("短剧榜单加载失败：{e}"); serde_json::json!({ "items": [] }) });
        let items = data["items"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        let cards: String = items.iter().map(drama_card).collect();
        return format!(
            r#"<div class="page-head"><h1>红果短剧</h1><span class="muted">本地解密代理端口 {}</span></div>
<div class="drama-search"><input id="drama-q" placeholder="搜索短剧名..."><button data-cmd="drama_do_search">搜索</button></div>
{}"#,
            crate::drama_proxy::port(),
            if cards.is_empty() { "<div class='empty'>暂时拉不到短剧榜单，请检查网络或点「设置」登录。</div>".into() } else { format!("<div class='drama-grid'>{}</div>", cards) }
        );
    }
    let series = crate::runtime_block_on(crate::hongguo::series(sid))
        .unwrap_or_else(|e| { crate::applog!("短剧详情加载失败：{e}"); serde_json::json!({ "title": "短剧加载失败", "episodes": [], "error": e }) });
    let episodes = series["episodes"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
    let vid = if video_id.is_empty() {
        episodes.first().map(|e| str_of(&e["videoId"])).unwrap_or_default()
    } else {
        video_id.to_string()
    };
    let title = attr(&series["title"]);
    let info = if vid.is_empty() {
        serde_json::json!({ "streams": [] })
    } else {
        crate::runtime_block_on(crate::hongguo::play(&vid)).unwrap_or_else(|e| {
            serde_json::json!({ "streams": [], "error": e })
        })
    };
    let gate = crate::gate::classify_error("短剧播放", &sv(&info["error"]));
    let play_body = if gate != crate::gate::Gate::Ok {
        login_gate("短剧播放", &sv(&crate::gate::gate_json(&gate)["reason"]))
    } else if let Some(err) = info["error"].as_str().filter(|e| !e.is_empty()) {
        format!("<div class='empty'>这一集取流失败：{}<br><button data-cmd='drama_retry' data-vid='{}'>重试</button></div>", esc(err), esc(&vid))
    } else {
        let streams = info["streams"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        let first = streams.first();
        let src = attr(&first.map(|s| &s["src"]).unwrap_or(&Value::Null));
        let quality: String = streams.iter().map(|s| {
            let q = attr(&s["definition"]);
            format!("<button class='chip' data-cmd='drama_quality' data-vid='{}' data-q='{}'>{}</button>", esc(&vid), q, q)
        }).collect();
        format!(
            r#"<div class="player-box">
  <video id="drama-video" controls playsinline autoplay src="{src}"></video>
  <div id="danmaku-layer" class="danmaku-layer"></div>
  <div class="player-ctrl">
    <span class="muted">清晰度</span>{quality}
    <button data-cmd="drama_speed" data-rate="0.75">0.75x</button>
    <button data-cmd="drama_speed" data-rate="1">1x</button>
    <button data-cmd="drama_speed" data-rate="1.5">1.5x</button>
    <button data-cmd="drama_danmaku_toggle">弹幕：开</button>
    <button data-cmd="drama_next" data-series="{sid}">下一集 →</button>
  </div>
  <div id="player-err" class="player-err hidden"></div>
</div>
<div class="hint">视频经本地 127.0.0.1 解密代理播放；若画面加载失败请点重试或查看「设置 → 打开日志」。</div>"#,
            src = src, quality = quality, sid = esc(sid)
        )
    };
    let eps: String = episodes.iter().enumerate().map(|(i, e)| {
        let id = attr(&e["videoId"]);
        let on = if id == vid { " on" } else { "" };
        format!("<button class='ep{on}' data-cmd='drama_ep' data-series='{}' data-vid='{id}'>第 {} 集</button>", esc(sid), i + 1)
    }).collect();
    let sid_e = esc(sid);
    format!(
        r#"<div class="page-head"><h1>{}</h1><button data-cmd="ui_view" data-view="drama">← 返回短剧列表</button></div>
<div class="drama-layout"><div>{play_body}</div>
<div class="drama-side"><h3>选集（{} 集）</h3><div class="ep-grid">{eps}</div></div></div>
<div id="danmaku-state" data-series="{sid_e}" data-vid="{vid}" data-danmaku="1"></div>"#,
        title, episodes.len(), play_body = play_body, eps = eps, sid_e = sid_e, vid = esc(&vid)
    )
}

// ---------------------------------------------------------------- 搜索
pub fn view_search(query: &str, page: i64, tab: &str, result: Option<&Value>) -> String {
    let q = esc(query);
    let tab = if tab == "drama" { "drama" } else { "book" };
    let on_book = if tab == "book" { " on" } else { "" };
    let on_drama = if tab == "drama" { " on" } else { "" };
    let empty = serde_json::json!({ "books": [], "items": [], "hasMore": false, "total": 0 });
    let r = result.unwrap_or(&empty);
    let body = if tab == "drama" {
        let items = r["items"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        let gate = crate::gate::classify_error("短剧搜索", &sv(&r["error"]));
        if gate != crate::gate::Gate::Ok {
            login_gate("短剧搜索", &sv(&crate::gate::gate_json(&gate)["reason"]))
        } else if items.is_empty() {
            "<div class='empty'>没有搜到相关短剧</div>".into()
        } else {
            let cards: String = items.iter().map(drama_card).collect();
            let off = attr(&r["offset"]);
            let more = if r["hasMore"].as_bool().unwrap_or(false) {
                format!("<div class='more'><button data-cmd='search_more_drama' data-q='{q}' data-offset='{off}'>加载更多短剧</button></div>")
            } else { "<div class='end'>— 已全部加载 —</div>".into() };
            format!("<div class='drama-grid'>{}</div>{}", cards, more)
        }
    } else {
        let books = r["books"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        let total = sv(&r["total"]);
        let source = attr(&r["source"]);
        if books.is_empty() {
            "<div class='empty'>未找到相关书籍；可换关键词或点「加载更多」试试。</div>".into()
        } else {
            let cards: String = books.iter().map(book_card).collect();
            let next = page + 1;
            let more = if r["hasMore"].as_bool().unwrap_or(false) {
                format!("<div class='more'><button class='primary' data-cmd='search_more' data-q='{q}' data-page='{next}'>加载更多（已显示 {total} 本）</button></div>")
            } else { format!("<div class='end'>— 共 {total} 本，已全部加载 —</div>") };
            format!("<div class='meta'>来源：{} · 已显示 {} 本</div><div class='grid'>{}</div>{}",
                if source.is_empty() { "app" } else { &source }, total, cards, more)
        }
    };
    format!(
        r#"<div class="page-head"><h1>搜索</h1></div>
<div class="search-bar">
  <input id="search-q" value="{q}" placeholder="输入书名或作者，回车搜索...">
  <button class="primary" data-cmd="search_do">搜索</button>
</div>
<div class="chips" id="search-tabs"><button class="chip{on_book}" data-cmd="search_tab" data-tab="book" data-q="{q}">小说</button>
<button class="chip{on_drama}" data-cmd="search_tab" data-tab="drama" data-q="{q}">短剧</button></div>
{body}"#
    )
}

// ---------------------------------------------------------------- 本地下载
pub fn view_downloads(book_id: &str) -> String {
    let bid = esc(book_id);
    let cfg = crate::settings::get();
    let dir = attr(&cfg["downloadDir"]);
    let fmt = attr(&cfg["downloadFormat"]);
    let tasks = crate::download::list();
    let rows: String = tasks.as_array().map(|a| a.iter().map(|t| {
        let pct = sv(&t["percent"]);
        let status = attr(&t["status"]);
        let msg = attr(&t["message"]);
        let id = attr(&t["id"]);
        let done = sv(&t["done"]);
        let total = sv(&t["total"]);
        let file = attr(&t["file"]);
        format!(
            r#"<div class="task"><div class="task-head"><b>{}</b><span class="badge {status}">{status}</span></div>
<div class="bar"><i style="width:{pct}%"></i></div>
<small>{done}/{total} 章 · {msg}</small>
<div class="row"><button data-cmd="open_download_dir">打开文件夹</button>{cancel_btn}</div></div>"#,
            file, status = status, pct = pct, done = done, total = total, msg = msg,
            cancel_btn = if status == "running" { format!("<button data-cmd='download_cancel' data-id='{id}'>取消</button>") } else { String::new() }
        )
    }).collect()).unwrap_or_default();
    let mut files_html = String::new();
    if let Ok(entries) = std::fs::read_dir(crate::settings::download_dir()) {
        let mut files: Vec<(String, u64)> = entries.flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| {
                let len = e.metadata().ok().map(|m| m.len()).unwrap_or(0);
                Some((e.file_name().to_string_lossy().to_string(), len))
            }).collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        files_html = files.iter().take(40).map(|(n, len)| {
            format!("<div class='file-row'><span>{}</span><small>{} KB</small></div>", esc(n), len / 1024)
        }).collect();
    }
    format!(
        r#"<div class="page-head"><h1>本地小说下载</h1><button data-cmd="open_download_dir">打开下载目录</button></div>
<div class="panel">
  <h3>直接导出到本地文件</h3>
  <p class="muted">整本按章节通过官方 App 接口抓取并解密，不写试读残章。保存目录：<code>{dir}</code></p>
  <form id="dl-form" data-cmd="download_start" class="form-grid">
    <label>书号或书名<input name="book" value="{bid}" placeholder="例如：书名或 123456"></label>
    <label>格式<select name="format">
      <option value="txt"{sel_txt}>TXT 纯文本</option>
      <option value="md"{sel_md}>Markdown</option>
      <option value="epub"{sel_epub}>EPUB 电子书</option>
    </select></label>
    <label>起始章（0=第一章）<input name="from" type="number" value="0" min="0"></label>
    <label>结束章（0=最后一章）<input name="to" type="number" value="0" min="0"></label>
    <label class="full">保存目录（留空使用上方默认）<input name="dir" placeholder="{dir}"></label>
    <button class="primary full" type="submit">开始下载</button>
  </form>
</div>
<h3>下载任务</h3>{tasks}
<h3>已下载文件</h3><div class="panel">{files_html}</div>"#,
        dir = dir, bid = bid, sel_txt = if fmt == "txt" { " selected" } else { "" },
        sel_md = if fmt == "md" { " selected" } else { "" },
        sel_epub = if fmt == "epub" { " selected" } else { "" },
        tasks = if rows.is_empty() { "<div class='empty'>暂无任务</div>".into() } else { rows },
        files_html = if files_html.is_empty() { "<div class='empty'>目录里还没有导出文件</div>".into() } else { files_html }
    )
}

// ---------------------------------------------------------------- Agent
pub fn view_agent() -> String {
    let cfg = crate::settings::get();
    let configured = truthy(&cfg["agentConfigured"]);
    let hist = crate::agent::history();
    let msgs: String = hist.as_array().map(|a| a.iter().map(|m| {
        let role = sv(&m["role"]);
        let content = sv(&m["content"]);
        let cls = if role == "user" { "user" } else { "ai" };
        format!("<div class='chat-msg {cls}'><b>{}</b><div class='chat-text'>{}</div></div>",
            if role == "user" { "你" } else { "Agent" }, esc(&content).replace('\n', "<br>"))
    }).collect()).unwrap_or_default();
    format!(
        r#"<div class="page-head"><h1>🤖 Agent 阅读助手</h1><button data-cmd="agent_clear">清空对话</button></div>
<div class="notice">{}</div>
<div class="chat" id="agent-chat">{msgs}</div>
<form id="agent-form" data-cmd="agent_chat" class="chat-input">
  <input name="message" placeholder="试试：搜《三体》 / 下载《大奉打更人》为 epub / 我的数据存在哪？">
  <button class="primary" type="submit">发送</button>
</form>
<div id="agent-traces"></div>"#,
        if configured {
            format!("已接入模型 <code>{}</code>，支持工具调用（搜索 / 加书架 / 下载 / 读正文 / 登录检查）。", attr(&cfg["agentModel"]))
        } else {
            "当前使用内置本地 Agent（无需 Key，可直接搜书、搜短剧、下载、查看数据目录）。在「设置」填入任意 OpenAI 兼容 API Key 后可启用大模型多步工具调用。".into()
        },
        msgs = msgs
    )
}

// ---------------------------------------------------------------- 设置
pub fn view_settings() -> String {
    let cfg = crate::settings::get();
    let data_dir = attr(&cfg["dataDir"]);
    let download_dir = attr(&cfg["downloadDir"]);
    let api_key = attr(&cfg["agentApiKey"]);
    let base_url = attr(&cfg["agentBaseUrl"]);
    let model = attr(&cfg["agentModel"]);
    let migration = crate::settings::migration_report();
    let migration_html = if migration["hasChanges"].as_bool().unwrap_or(false) {
        format!(
            "<div class='migration'><b>已自动承接旧版数据</b><ul>{}</ul><small>合并 {} 本书 · {} 项设置 · {} 份书签 · 离线文件 {} 个</small></div>",
            migration["sources"].as_array().map(|a| a.iter().map(|s| format!("<li>{}</li>", esc(&sv(s)))).collect::<String>()).unwrap_or_default(),
            sv(&migration["booksMerged"]), sv(&migration["settingsMerged"]), sv(&migration["bookmarksMerged"]), sv(&migration["offlineCopied"])
        )
    } else {
        "<div class='migration'>未发现需要合并的旧版目录；当前数据目录与原版完全一致，直接覆盖 exe 即可无缝使用。</div>".into()
    };
    let login_html: String = if crate::gate::logged_in() {
        "<b>✅ 已登录番茄账号</b><p class='muted'>登录态保存在数据目录 account.json，可访问所有需要账号的内容。</p><button data-cmd='account_logout'>退出登录</button>".into()
    } else {
        "<b>🔒 未登录</b><p class='muted'>「新上架」「发现好书」及部分短剧/章节需要登录番茄账号，扫码即可解锁。</p><button class='primary' data-cmd='open_login'>扫码登录</button>".into()
    };
    format!(
        r#"<div class="page-head"><h1>设置</h1><span class="muted">v{ver}</span></div>
<div class="panel"><h3>数据目录（重要）</h3>
<p>本应用与原版共用 <code>com.fanqie.desktop</code>，覆盖 exe 后书架、进度、登录态与离线书原地沿用；同时会自动扫描并合并 Electron 旧版 / 便携版数据。</p>
<div class="path-box"><code>{data_dir}</code><button data-cmd="open_data_dir">打开</button><button data-cmd="open_log_dir">打开日志</button></div>
{migration_html}</div>

<div class="panel"><h3>番茄账号</h3>{login_html}</div>

<div class="panel"><h3>下载目录</h3>
<form id="settings-form" data-cmd="settings_save" class="form-grid">
  <label class="full">默认保存目录<input name="downloadDir" value="{download_dir}"></label>
  <label>默认格式<select name="downloadFormat">
    <option value="txt"{s_txt}>TXT</option><option value="md"{s_md}>Markdown</option><option value="epub"{s_epub}>EPUB</option>
  </select></label>
  <label>搜索每页条数<input name="searchPageSize" type="number" value="{page_size}" min="5" max="50"></label>
  <label>搜索最多页数<input name="searchMaxPages" type="number" value="{max_pages}" min="1" max="50"></label>
  <label>短剧自动连播<select name="dramaAutoNext"><option value="true"{auto_on}>开</option><option value="false"{auto_off}>关</option></select></label>
  <button class="primary full" type="submit">保存设置</button>
</form>
<button data-cmd="open_download_dir">打开下载目录</button></div>

<div class="panel"><h3>Agent 模型接入（可选）</h3>
<p class="muted">支持任意 OpenAI Chat Completions 兼容服务（OpenAI / DeepSeek / 通义 / Ollama 等）；留空 API Key 时使用内置本地 Agent。</p>
<form id="agent-config-form" data-cmd="settings_save" class="form-grid">
  <label class="full">Base URL<input name="agentBaseUrl" value="{base_url}"></label>
  <label>API Key<input name="agentApiKey" type="password" value="{api_key}" placeholder="sk-..."></label>
  <label>模型名<input name="agentModel" value="{model}"></label>
  <button class="primary full" type="submit">保存 Agent 配置</button>
</form></div>

<div class="panel"><h3>阅读与外观</h3>
<div class="chips">
  <button data-cmd="appearance" data-mode="auto">跟随系统</button>
  <button data-cmd="appearance" data-mode="light">浅色</button>
  <button data-cmd="appearance" data-mode="dark">深色</button>
  <button data-cmd="reader_font" data-delta="-1">字号 A-</button>
  <button data-cmd="reader_font" data-delta="1">字号 A+</button>
</div>
<p class="muted">老板键：<code>Alt+Q</code> 一键隐藏/恢复全部窗口。</p></div>"#,
        ver = esc(env!("CARGO_PKG_VERSION")),
        data_dir = data_dir, download_dir = download_dir,
        migration_html = migration_html, login_html = login_html,
        api_key = api_key, base_url = base_url, model = model,
        s_txt = if sv(&cfg["downloadFormat"]) == "txt" { " selected" } else { "" },
        s_md = if sv(&cfg["downloadFormat"]) == "md" { " selected" } else { "" },
        s_epub = if sv(&cfg["downloadFormat"]) == "epub" { " selected" } else { "" },
        page_size = sv(&cfg["searchPageSize"]), max_pages = sv(&cfg["searchMaxPages"]),
        auto_on = if cfg["dramaAutoNext"].as_bool().unwrap_or(true) { " selected" } else { "" },
        auto_off = if cfg["dramaAutoNext"].as_bool().unwrap_or(true) { "" } else { " selected" }
    )
}
