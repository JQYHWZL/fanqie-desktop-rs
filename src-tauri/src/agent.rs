//! 内置 Agent：把客户端的搜索、书架、阅读、下载、短剧、登录与设置能力暴露为工具，
//! 可由任意 OpenAI 兼容模型（OpenAI / DeepSeek / 通义 / 本地 Ollama 等）以 function calling 驱动；
//! 没配 API Key 时也有本地意图引擎直接干活，开箱即用。

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::appapi::AppApi;
use crate::intent;
use crate::util::{data_dir, str_of, R, Req};

static HISTORY: Mutex<Option<Vec<Value>>> = Mutex::new(None);
/// 最近一轮 Agent 给出的可执行动作，供界面渲染成按钮
static ACTIONS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static CARDS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

pub fn actions() -> Vec<Value> {
    ACTIONS.lock().unwrap().clone()
}

pub fn cards() -> Vec<Value> {
    CARDS.lock().unwrap().clone()
}

fn set_actions(list: Vec<Value>) {
    *ACTIONS.lock().unwrap() = list;
}

fn set_cards(list: Vec<Value>) {
    *CARDS.lock().unwrap() = list;
}


const SYSTEM_PROMPT: &str = "你是番茄小说桌面客户端的内置阅读助手。你可以使用工具帮用户搜索小说与短剧、查看书架、读取章节、把小说下载到本地、查看播放地址、检查登录状态与数据目录。\n\
规则：1) 任何需要登录才能访问的内容，先调用 login_status 并在回复里明确提示用户扫码登录；2) 用户要求下载小说时调用 download_novel 并告知保存路径；3) 回答简洁，直接给结果，不要编造书名、章节或链接。";

pub fn tools() -> Value {
    json!([
        { "type": "function", "function": {
            "name": "search_books", "description": "按书名或作者搜索小说，支持翻页（page 从 0 开始）",
            "parameters": { "type": "object", "properties": {
                "query": { "type": "string", "description": "关键词" },
                "page": { "type": "integer", "description": "页码，0 为第一页", "minimum": 0 }
            }, "required": ["query"] }
        }},
        { "type": "function", "function": {
            "name": "book_detail", "description": "查看一本书的详情",
            "parameters": { "type": "object", "properties": { "book_id": { "type": "string" } }, "required": ["book_id"] }
        }},
        { "type": "function", "function": {
            "name": "book_chapters", "description": "获取一本书的章节目录",
            "parameters": { "type": "object", "properties": { "book_id": { "type": "string" } }, "required": ["book_id"] }
        }},
        { "type": "function", "function": {
            "name": "read_chapter", "description": "读取某一章的正文（最多返回前 3000 字）",
            "parameters": { "type": "object", "properties": { "item_id": { "type": "string" } }, "required": ["item_id"] }
        }},
        { "type": "function", "function": {
            "name": "get_bookshelf", "description": "查看本地书架",
            "parameters": { "type": "object", "properties": {} }
        }},
        { "type": "function", "function": {
            "name": "add_to_bookshelf", "description": "把一本书加入本地书架",
            "parameters": { "type": "object", "properties": { "item": { "type": "object", "description": "书籍对象，至少含 book.id 与 book.title" } }, "required": ["item"] }
        }},
        { "type": "function", "function": {
            "name": "download_novel", "description": "把整本小说或指定章节区间下载到本地文件（txt/md/epub）",
            "parameters": { "type": "object", "properties": {
                "book_id": { "type": "string" },
                "format": { "type": "string", "enum": ["txt", "md", "epub"] },
                "from": { "type": "integer", "description": "起始章序号，1 开始，0 表示从第一章" },
                "to": { "type": "integer", "description": "结束章序号，0 表示到最后一章" }
            }, "required": ["book_id"] }
        }},
        { "type": "function", "function": {
            "name": "search_dramas", "description": "搜索红果短剧",
            "parameters": { "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] }
        }},
        { "type": "function", "function": {
            "name": "drama_episodes", "description": "获取短剧分集列表与播放地址前缀",
            "parameters": { "type": "object", "properties": { "series_id": { "type": "string" } }, "required": ["series_id"] }
        }},
        { "type": "function", "function": {
            "name": "offline_download", "description": "把整本书下载为离线包，断网后也可阅读与书内搜索",
            "parameters": { "type": "object", "properties": { "book_id": { "type": "string" } }, "required": ["book_id"] }
        }},
        { "type": "function", "function": {
            "name": "search_in_book", "description": "在整本书的章节标题和正文中搜索关键词，返回多处命中",
            "parameters": { "type": "object", "properties": {
                "book_id": { "type": "string" }, "query": { "type": "string" }, "max_chapters": { "type": "integer" }
            }, "required": ["book_id", "query"] }
        }},
        { "type": "function", "function": {
            "name": "login_status", "description": "检查番茄账号登录状态与当前数据目录",
            "parameters": { "type": "object", "properties": {} }
        }}
    ])
}

pub fn history() -> Value {
    let guard = HISTORY.lock().unwrap();
    Value::Array(guard.as_ref().cloned().unwrap_or_default())
}

pub fn clear() {
    let mut guard = HISTORY.lock().unwrap();
    *guard = Some(vec![]);
    let _ = std::fs::remove_file(data_dir().join("agent_history.json"));
}

fn save_history(messages: &[Value]) {
    let mut guard = HISTORY.lock().unwrap();
    let mut list = guard.clone().unwrap_or_default();
    for m in messages {
        if str_of(&m["role"]) != "system" {
            list.push(m.clone());
        }
    }
    if list.len() > 40 {
        list = list[list.len() - 40..].to_vec();
    }
    *guard = Some(list.clone());
    let _ = std::fs::write(data_dir().join("agent_history.json"), serde_json::to_string_pretty(&Value::Array(list)).unwrap_or_default());
}

/// 真正执行工具，返回给模型的精简结果（避免把整本书正文塞进上下文）
pub async fn call_tool(api: Arc<AppApi>, name: &str, args: &Value) -> Value {
    match name {
        "search_books" => {
            let q = str_of(&args["query"]);
            let page = args["page"].as_i64().unwrap_or(0);
            let res = crate::search::books(api.as_ref(), &q, page).await;
            let books = res["books"].as_array().map(|a| a.iter().take(12).map(|b| json!({
                "id": b["id"], "title": b["title"], "author": b["author"], "cover": b["cover"],
                "category": b["category"], "wordCount": b["wordCount"]
            })).collect::<Vec<_>>()).unwrap_or_default();
            json!({ "query": q, "count": res["total"], "hasMore": res["hasMore"], "books": books })
        }
        "book_detail" => {
            let mut d = crate::webapi::get_book_detail(&str_of(&args["book_id"])).await;
            if str_of(&d["id"]).is_empty() {
                d = crate::offline::detail(&str_of(&args["book_id"])).unwrap_or(d);
            }
            json!({
                "id": d["id"], "title": d["title"], "author": d["author"], "description": d["description"],
                "category": d["category"], "wordCount": d["wordCount"], "status": d["status"], "score": d["score"]
            })
        }
        "book_chapters" => {
            let mut c = crate::webapi::get_chapters(&str_of(&args["book_id"])).await;
            if c.as_array().map_or(true, |a| a.is_empty()) {
                c = crate::offline::catalog(&str_of(&args["book_id"])).unwrap_or(c);
            }
            let list = c.as_array().map(|a| a.iter().take(20).map(|x| json!({ "id": x["id"], "title": x["title"] })).collect::<Vec<_>>()).unwrap_or_default();
            json!({ "count": c.as_array().map(|a| a.len()).unwrap_or(0), "first20": list })
        }
        "read_chapter" => {
            let id = str_of(&args["item_id"]);
            match crate::chapters::get_chapter(api.clone(), &id, false).await {
                Ok(d) => json!({ "itemId": id, "chars": d.content.chars().count(), "preview": d.content.chars().take(3000).collect::<String>() }),
                Err(e) => json!({ "error": e, "requiresLogin": crate::gate::classify_error("阅读正文", &e) != crate::gate::Gate::Ok })
            }
        }
        "get_bookshelf" => {
            let shelf = crate::store::get_bookshelf();
            let count = shelf.as_array().map(|a| a.len()).unwrap_or(0);
            let titles = shelf.as_array().map(|a| a.iter().take(30).map(|i| json!({
                "id": i["book"]["id"], "title": i["book"]["title"], "author": i["book"]["author"],
                "lastReadChapterId": i["lastReadChapterId"]
            })).collect::<Vec<_>>()).unwrap_or_default();
            json!({ "count": count, "books": titles })
        }
        "add_to_bookshelf" => crate::store::add_to_bookshelf(args["item"].clone()),
        "download_novel" => {
            let fmt_arg = str_of(&args["format"]);
            let fmt = if fmt_arg.is_empty() { "txt" } else { fmt_arg.as_str() };
            let res = crate::download::start(
                api.clone(),
                &str_of(&args["book_id"]),
                fmt,
                "",
                args["from"].as_i64().unwrap_or(0),
                args["to"].as_i64().unwrap_or(0),
            ).await;
            match res {
                Ok(task_id) => json!({ "taskId": task_id, "status": "started", "message": "已在后台开始下载，可在「本地下载」页查看进度" }),
                Err(e) => json!({ "error": e, "requiresLogin": crate::gate::classify_error("下载小说", &e) != crate::gate::Gate::Ok }),
            }
        }
        "search_dramas" => crate::search::dramas(&str_of(&args["query"]), 0).await,
        "drama_episodes" => match crate::hongguo::series(&str_of(&args["series_id"])).await {
            Ok(v) => {
                let episodes = v["episodes"].as_array().cloned().unwrap_or_default();
                let first = episodes.first().and_then(|e| {
                    let vid = str_of(&e["videoId"]);
                    (!vid.is_empty()).then(|| vid)
                }).unwrap_or_default();
                let play = if first.is_empty() { Value::Null } else { crate::hongguo::play(&first).await.unwrap_or(Value::Null) };
                json!({
                    "seriesId": v["id"],
                    "title": v["title"],
                    "episodeCount": v["episodeCount"],
                    "episodes": episodes.iter().take(30).map(|e| json!({
                        "index": e["index"], "videoId": e["videoId"]
                    })).collect::<Vec<_>>(),
                    "firstPlay": play,
                    "proxyBase": crate::drama_proxy::base_url(),
                })
            }
            Err(e) => json!({ "error": e }),
        },
        "offline_download" => {
            let id = str_of(&args["book_id"]);
            match crate::offline::start(api, &id).await {
                Ok(_) => json!({ "bookId": id, "status": "started", "message": "离线包已在后台下载，可在「离线书架」查看进度" }),
                Err(e) => json!({ "error": e }),
            }
        }
        "search_in_book" => crate::booksearch::search_book(
            api, &str_of(&args["book_id"]), &str_of(&args["query"]),
            args["max_chapters"].as_i64().unwrap_or(80) as usize,
        ).await,
        "login_status" => json!({
            "loggedIn": crate::gate::logged_in(),
            "user": crate::account::get_user().await,
            "dataDir": crate::util::data_dir().to_string_lossy(),
            "downloadDir": crate::settings::download_dir().to_string_lossy(),
        }),
        other => json!({ "error": format!("未知工具：{other}") }),
    }
}

async fn chat_completion(base_url: &str, key: &str, model: &str, messages: &[Value]) -> R<Value> {
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let body = json!({
        "model": model,
        "messages": messages,
        "tools": tools(),
        "tool_choice": "auto",
        "temperature": 0.4,
    });
    let bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
    let res = Req::get(&url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {key}"))
        .header("Accept", "application/json")
        .post(bytes)
        .timeout(90)
        .send()
        .await?;
    let text = String::from_utf8_lossy(&res.body);
    if res.status != 200 {
        return Err(format!("Agent 接口返回 HTTP {}：{}", res.status, text.chars().take(300).collect::<String>()));
    }
    serde_json::from_str(&text).map_err(|e| format!("Agent 响应不是 JSON：{e}"))
}

/// 对话入口：返回 { reply, traces, mode }
pub async fn chat(api: Arc<AppApi>, message: String) -> R<Value> {
    let message = message.trim().to_string();
    if message.is_empty() {
        return Err("请输入内容".into());
    }
    set_actions(vec![]);
    set_cards(vec![]);
    let cfg = crate::settings::get();
    let key = str_of(&cfg["agentApiKey"]);
    let mode = if key.is_empty() { "local" } else { "llm" };
    let reply = if key.is_empty() {
        local_agent(api.clone(), &message).await?
    } else {
        let mut messages = vec![json!({ "role": "system", "content": SYSTEM_PROMPT })];
        let hist = history();
        if let Some(arr) = hist.as_array() {
            messages.extend(arr.iter().cloned());
        }
        messages.push(json!({ "role": "user", "content": message }));
        let base_arg = str_of(&cfg["agentBaseUrl"]);
        let model_arg = str_of(&cfg["agentModel"]);
        let base = if base_arg.is_empty() { "https://api.openai.com/v1" } else { base_arg.as_str() };
        let model = if model_arg.is_empty() { "gpt-4o-mini" } else { model_arg.as_str() };
        let mut traces = vec![];
        let mut final_text = String::new();
        for _ in 0..6 {
            let payload = chat_completion(base, &key, model, &messages).await?;
            let choice = &payload["choices"][0]["message"];
            if let Some(calls) = choice["tool_calls"].as_array() {
                messages.push(choice.clone());
                for call in calls {
                    let name = str_of(&call["function"]["name"]);
                    let args: Value = serde_json::from_str(&str_of(&call["function"]["arguments"]))
                        .unwrap_or_else(|_| json!({}));
                    let result = call_tool(api.clone(), &name, &args).await;
                    traces.push(json!({ "tool": name, "args": args, "result": result }));
                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": str_of(&call["id"]),
                        "content": serde_json::to_string(&result).unwrap_or_default(),
                    }));
                }
            } else {
                final_text = str_of(&choice["content"]);
                break;
            }
        }
        if final_text.is_empty() {
            final_text = "Agent 轮次已用完，请缩小问题范围再试。".into();
        }
        save_history(&messages);
        return Ok(json!({ "reply": final_text, "traces": traces, "mode": mode }));
    };
    save_history(&[
        json!({ "role": "user", "content": message }),
        json!({ "role": "assistant", "content": str_of(&reply["reply"]) }),
    ]);
    set_actions(reply["actions"].as_array().cloned().unwrap_or_default());
    set_cards(reply["cards"].as_array().cloned().unwrap_or_default());
    Ok(json!({ "reply": reply["reply"], "traces": reply["traces"], "mode": mode }))
}

/// 本地意图引擎：轻量向量分类 + 关键词抽取 → 自动执行工具 → 生成结果卡片
async fn local_agent(api: Arc<AppApi>, message: &str) -> R<Value> {
    let parsed = intent::classify(message);
    let mut traces = vec![];
    let mut cards: Vec<Value> = vec![];
    let mut actions: Vec<Value> = vec![];
    let mut reply = String::new();
    let q = parsed.query.clone();
    let fmt = parsed.format.clone();
    let intent_label = format!("{} · 关键词：{}", intent_name(parsed.intent), if q.is_empty() { "无" } else { &q });

    match parsed.intent {
        intent::Intent::DataDir => {
            let cfg = crate::settings::get();
            reply = format!("数据：{}\n下载：{}\n离线：{}",
                str_of(&cfg["dataDir"]), str_of(&cfg["downloadDir"]),
                crate::util::data_dir().join("offline").display());
            cards.push(json!({
                "type": "info", "title": "本地数据目录", "text": reply,
                "actions": [{ "label": "打开数据目录", "kind": "open_data", "id": "" },
                            { "label": "离线书架", "kind": "offline", "id": "" }]
            }));
        }
        intent::Intent::Settings => {
            reply = "已识别为设置意图，可在设置页调整外观、阅读排版、下载、Agent 与 MCP 服务。".into();
            actions.push(json!({ "label": "打开设置", "kind": "settings", "id": "" }));
            cards.push(json!({ "type": "info", "title": "设置", "text": reply, "actions": actions }));
        }
        intent::Intent::Login => {
            let v = call_tool(api.clone(), "login_status", &json!({})).await;
            traces.push(json!({ "tool": "login_status", "args": {}, "result": v }));
            let logged = v["loggedIn"].as_bool().unwrap_or(false);
            reply = if logged { "番茄账号已登录。".into() } else { "当前未登录番茄账号，扫码登录后可解锁「新上架」「发现好书」等登录受限内容。".into() };
            cards.push(json!({ "type": "info", "title": "登录状态", "text": reply,
                "actions": if logged { vec![] } else { vec![json!({ "label": "扫码登录", "kind": "login", "id": "" })] }
            }));
        }
        intent::Intent::Shelf => {
            let v = call_tool(api.clone(), "get_bookshelf", &json!({})).await;
            traces.push(json!({ "tool": "get_bookshelf", "args": {}, "result": v }));
            let items = v["books"].as_array().cloned().unwrap_or_default();
            reply = format!("本地书架共 {} 本。", v["count"]);
            cards.push(json!({ "type": "shelf", "title": "本地书架", "subtitle": format!("共 {} 本", v["count"]), "items": items }));
            actions.push(json!({ "label": "打开书架", "kind": "shelf", "id": "" }));
        }
        intent::Intent::OfflineDownload => {
            if q.is_empty() {
                reply = "请给出书名，例如：离线下载《三体》。".into();
                cards.push(json!({ "type": "info", "title": "离线下载", "text": reply,
                    "actions": [{ "label": "打开离线书架", "kind": "offline", "id": "" }] }));
            } else {
                let found = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
                traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": found }));
                let books = found["books"].as_array().cloned().unwrap_or_default();
                if books.is_empty() {
                    reply = format!("没有搜到「{q}」，换个书名试试。");
                    cards.push(json!({ "type": "info", "title": "离线下载", "text": reply }));
                } else {
                    let first = &books[0];
                    let id = str_of(&first["id"]);
                    let title = str_of(&first["title"]);
                    let res = call_tool(api.clone(), "offline_download", &json!({ "book_id": id })).await;
                    traces.push(json!({ "tool": "offline_download", "args": { "book_id": id }, "result": res }));
                    reply = format!("已开始后台下载《{title}》的离线包，断网后也能阅读和书内搜索。");
                    cards.push(json!({ "type": "books", "title": "已加入离线下载", "subtitle": intent_label, "items": books.iter().take(3).cloned().collect::<Vec<_>>() }));
                    actions.push(json!({ "label": "打开离线书架", "kind": "offline", "id": "" }));
                    actions.push(json!({ "label": format!("阅读《{title}》"), "kind": "read", "id": id }));
                }
            }
        }
        intent::Intent::DownloadBook => {
            if q.is_empty() {
                reply = "请告诉我书名，例如：下载《诡秘之主》为 epub。".into();
                cards.push(json!({ "type": "info", "title": "本地导出", "text": reply }));
            } else {
                let found = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
                traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": found }));
                let books = found["books"].as_array().cloned().unwrap_or_default();
                if books.is_empty() {
                    reply = format!("没有搜到「{q}」，换个关键词试试。");
                    cards.push(json!({ "type": "info", "title": "本地导出", "text": reply }));
                } else {
                    let first = &books[0];
                    let id = str_of(&first["id"]);
                    let title = str_of(&first["title"]);
                    let res = call_tool(api.clone(), "download_novel", &json!({ "book_id": id, "format": fmt })).await;
                    traces.push(json!({ "tool": "download_novel", "args": { "book_id": id, "format": fmt }, "result": res }));
                    reply = format!("已开始后台导出《{title}》（{}）。", fmt.to_uppercase());
                    cards.push(json!({ "type": "books", "title": "已开始导出", "subtitle": intent_label, "items": books.iter().take(3).cloned().collect::<Vec<_>>() }));
                    actions.push(json!({ "label": "查看本地下载", "kind": "downloads", "id": "" }));
                    actions.push(json!({ "label": "下载离线包", "kind": "offline_dl", "id": id }));
                }
            }
        }
        intent::Intent::SearchDramas => {
            let dq = if q.is_empty() { "短剧".to_string() } else { q.clone() };
            let v = call_tool(api.clone(), "search_dramas", &json!({ "query": dq })).await;
            traces.push(json!({ "tool": "search_dramas", "args": { "query": dq }, "result": v }));
            let items = v["items"].as_array().cloned().unwrap_or_default();
            reply = if items.is_empty() {
                format!("没有搜到相关短剧「{dq}」。")
            } else {
                format!("搜到 {} 部短剧：{}。", items.len(),
                    items.iter().take(4).map(|i| str_of(&i["title"])).collect::<Vec<_>>().join("、"))
            };
            cards.push(json!({ "type": "dramas", "title": "短剧搜索结果", "subtitle": intent_label, "items": items.iter().take(8).cloned().collect::<Vec<_>>() }));
            if let Some(first) = items.first() {
                let sid = str_of(&first["id"]);
                if !sid.is_empty() {
                    actions.push(json!({ "label": "播放第一部", "kind": "drama", "id": sid, "video": str_of(&first["firstVideoId"]) }));
                }
            }
            actions.push(json!({ "label": "打开短剧发现", "kind": "drama_home", "id": "" }));
        }
        intent::Intent::BookDetail | intent::Intent::ReadBook | intent::Intent::BookSearch => {
            // 这些操作需要具体书籍：先从书架匹配，再按关键词搜书
            let shelf = call_tool(api.clone(), "get_bookshelf", &json!({})).await;
            let mut matched = String::new();
            if !q.is_empty() {
                for b in shelf["books"].as_array().into_iter().flatten() {
                    let t = str_of(&b["title"]);
                    if t.contains(&q) || q.contains(&t) {
                        matched = str_of(&b["id"]);
                        break;
                    }
                }
            }
            if matched.is_empty() && !q.is_empty() {
                let found = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
                traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": found }));
                let books = found["books"].as_array().cloned().unwrap_or_default();
                if !books.is_empty() {
                    matched = str_of(&books[0]["id"]);
                    cards.push(json!({ "type": "books", "title": "匹配到的书籍", "subtitle": intent_label, "items": books.iter().take(4).cloned().collect::<Vec<_>>() }));
                }
            }
            if matched.is_empty() {
                reply = format!("请指定书名，例如：{}《三体》。", intent_name(parsed.intent));
                cards.push(json!({ "type": "info", "title": intent_name(parsed.intent), "text": reply }));
            } else {
                match parsed.intent {
                    intent::Intent::BookSearch => {
                        let v = call_tool(api.clone(), "search_in_book", &json!({ "book_id": matched, "query": q })).await;
                        traces.push(json!({ "tool": "search_in_book", "args": { "book_id": matched, "query": q }, "result": v }));
                        reply = format!("在书中扫描 {} 章，找到 {} 处命中。", v["scanned"], v["hitCount"]);
                        cards.push(json!({ "type": "hits", "title": "书内搜索命中", "subtitle": format!("关键词：{q} · {} 处", v["hitCount"]), "items": v["hits"].as_array().cloned().unwrap_or_default().iter().take(12).cloned().collect::<Vec<_>>() }));
                    }
                    intent::Intent::ReadBook => {
                        reply = format!("已定位到书籍 {matched}，点击下方按钮打开阅读。");
                        actions.push(json!({ "label": "打开阅读", "kind": "read", "id": matched }));
                    }
                    _ => {
                        reply = format!("已定位到书籍 {matched}，点击下方按钮查看详情或目录。");
                        actions.push(json!({ "label": "打开详情", "kind": "book", "id": matched }));
                    }
                }
            }
        }
        _ => {
            // 默认按书名/作者搜索，直接生成书籍卡片
            if q.is_empty() {
                reply = "直接输入书名或作者我就会去搜，例如「三体」「离线下载《诡秘之主》」「搜短剧闪婚」。".into();
                cards.push(json!({ "type": "info", "title": "本地意图助手", "text": reply }));
            } else {
                let v = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
                traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": v }));
                let books = v["books"].as_array().cloned().unwrap_or_default();
                reply = if books.is_empty() {
                    format!("没找到「{q}」相关书籍，可在「搜索」页加载更多或换关键词。")
                } else {
                    format!("找到 {} 本相关小说。", books.len())
                };
                cards.push(json!({
                    "type": "books",
                    "title": if books.is_empty() { "搜索结果" } else { "小说搜索结果" },
                    "subtitle": format!("{} · 识别意图：{}", if q.is_empty() { "" } else { &q }, intent_name(parsed.intent)),
                    "items": books.iter().take(8).cloned().collect::<Vec<_>>(),
                }));
                if let Some(first) = books.first() {
                    let id = str_of(&first["id"]);
                    if !id.is_empty() {
                        actions.push(json!({ "label": "打开详情", "kind": "book", "id": id }));
                        actions.push(json!({ "label": "下载离线包", "kind": "offline_dl", "id": id }));
                    }
                }
            }
        }
    }

    if !actions.is_empty() {
        cards.push(json!({ "type": "actions", "actions": actions }));
    }
    Ok(json!({ "reply": reply, "traces": traces, "actions": actions, "cards": cards, "intent": intent_name(parsed.intent) }))
}

fn intent_name(i: intent::Intent) -> &'static str {
    match i {
        intent::Intent::SearchBooks => "搜索小说",
        intent::Intent::SearchDramas => "搜索短剧",
        intent::Intent::DownloadBook => "导出本地文件",
        intent::Intent::OfflineDownload => "离线下载",
        intent::Intent::Shelf => "查看书架",
        intent::Intent::BookDetail => "书籍详情",
        intent::Intent::ReadBook => "打开阅读",
        intent::Intent::BookSearch => "书内搜索",
        intent::Intent::Login => "登录状态",
        intent::Intent::Settings => "应用设置",
        intent::Intent::DataDir => "数据目录",
        intent::Intent::Help => "功能说明",
    }
}

trait OrEmpty {
    fn or_else<F: FnOnce() -> String>(self, f: F) -> String;
}
impl OrEmpty for String {
    fn or_else<F: FnOnce() -> String>(self, f: F) -> String {
        if self.is_empty() { f() } else { self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 工具清单完整() {
        let list = tools();
        assert!(list.as_array().map(|a| a.len() >= 10).unwrap_or(false));
    }

    #[test]
    fn 本地意图识别() {
        let p = intent::classify("下载《三体》为 epub");
        assert_eq!(p.intent, intent::Intent::DownloadBook);
        assert_eq!(p.query, "三体");
        assert_eq!(p.format, "epub");
    }
}
