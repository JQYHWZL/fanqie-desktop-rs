//! 内置 Agent：把客户端的搜索、书架、阅读、下载、短剧、登录与设置能力暴露为工具，
//! 可由任意 OpenAI 兼容模型（OpenAI / DeepSeek / 通义 / 本地 Ollama 等）以 function calling 驱动；
//! 没配 API Key 时也有本地意图引擎直接干活，开箱即用。

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::appapi::AppApi;
use crate::util::{data_dir, str_of, R, Req};

static HISTORY: Mutex<Option<Vec<Value>>> = Mutex::new(None);
/// 最近一轮 Agent 给出的可执行动作，供界面渲染成按钮
static ACTIONS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

pub fn actions() -> Vec<Value> {
    ACTIONS.lock().unwrap().clone()
}

fn set_actions(list: Vec<Value>) {
    *ACTIONS.lock().unwrap() = list;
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
                "id": b["id"], "title": b["title"], "author": b["author"], "category": b["category"], "wordCount": b["wordCount"]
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
    Ok(json!({ "reply": reply["reply"], "traces": reply["traces"], "mode": mode }))
}

/// 本地意图引擎：不配置大模型 key 也能直接干活，并返回可点击的结果按钮
async fn local_agent(api: Arc<AppApi>, message: &str) -> R<Value> {
    let mut traces = vec![];
    let mut actions: Vec<Value> = vec![];
    let lower = message.to_lowercase();
    let reply: String;

    if lower.contains("数据") || lower.contains("存储") || lower.contains("目录") || lower.contains("设置") {
        let cfg = crate::settings::get();
        reply = format!(
            "应用数据目录：{}\n下载目录：{}\n离线书目录：{}\n这些路径也可以在「设置」和「离线书架」直接查看、打开。",
            str_of(&cfg["dataDir"]), str_of(&cfg["downloadDir"]),
            crate::util::data_dir().join("offline").display()
        );
    } else if lower.contains("离线") {
        let q = extract_query(message, &["离线下载", "下载离线", "离线", "缓存"]);
        if q.is_empty() {
            reply = "想离线下载哪本书？例如：离线下载《三体》，或在「离线书架」从书架一键下载。".into();
        } else {
            let found = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
            traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": found }));
            let first = found["books"][0].clone();
            let id = str_of(&first["id"]);
            if id.is_empty() {
                reply = format!("没有搜到「{q}」，换个书名试试。");
            } else {
                let res = call_tool(api.clone(), "offline_download", &json!({ "book_id": id })).await;
                traces.push(json!({ "tool": "offline_download", "args": { "book_id": id }, "result": res }));
                actions.push(json!({ "label": format!("打开《{}》阅读", str_of(&first["title"])), "kind": "read", "id": id }));
                actions.push(json!({ "label": "查看离线书架", "kind": "offline", "id": "" }));
                reply = format!("已开始后台下载《{}》的离线包，断网后也能阅读和书内搜索。", str_of(&first["title"]));
            }
        }
    } else if lower.contains("登录") || lower.contains("扫码") {
        let v = call_tool(api.clone(), "login_status", &json!({})).await;
        traces.push(json!({ "tool": "login_status", "args": {}, "result": v }));
        reply = if v["loggedIn"].as_bool().unwrap_or(false) {
            "番茄账号已登录，登录态相关内容可以直接访问。".into()
        } else {
            "当前未登录番茄账号。「新上架」「发现好书」等部分内容需要登录，请在侧边栏点「登录番茄账号」扫码解锁。".into()
        };
    } else if lower.contains("下载") || lower.contains("导出") {
        let q = extract_query(message, &["下载", "导出", "保存到本地", "整本"]);
        if q.is_empty() {
            reply = "请告诉我书名，例如：下载《诡秘之主》为 epub。".into();
        } else {
            let found = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
            traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": found }));
            let first = found["books"][0].clone();
            let id = str_of(&first["id"]);
            if id.is_empty() {
                reply = format!("没有搜到「{q}」，换个关键词试试，或先检查登录状态。");
            } else {
                let fmt = if lower.contains("epub") { "epub" } else if lower.contains("md") || lower.contains("markdown") { "md" } else { "txt" };
                let res = call_tool(api.clone(), "download_novel", &json!({ "book_id": id, "format": fmt })).await;
                traces.push(json!({ "tool": "download_novel", "args": { "book_id": id, "format": fmt }, "result": res }));
                actions.push(json!({ "label": "查看本地下载", "kind": "downloads", "id": "" }));
                actions.push(json!({ "label": "下载离线包", "kind": "offline_dl", "id": id }));
                reply = format!("已开始后台下载《{}》（{}），进度可在「本地下载」页查看。", str_of(&first["title"]), fmt.to_uppercase());
            }
        }
    } else if lower.contains("书架") && !lower.contains("加") {
        let v = call_tool(api.clone(), "get_bookshelf", &json!({})).await;
        traces.push(json!({ "tool": "get_bookshelf", "args": {}, "result": v }));
        let n = v["count"].as_u64().unwrap_or(0);
        let titles: Vec<String> = v["books"].as_array().map(|a| a.iter().take(5)
            .map(|b| str_of(&b["title"])).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        actions.push(json!({ "label": "打开书架", "kind": "shelf", "id": "" }));
        reply = format!("本地书架共 {n} 本{}。", if titles.is_empty() { String::new() } else { format!("：{}", titles.join("、")) });
    } else if lower.contains("短剧") {
        let q = extract_query(message, &["短剧", "找", "搜", "看"]);
        if q.is_empty() {
            reply = "想找哪部短剧？例如：搜短剧《闪婚》。".into();
        } else {
            let v = call_tool(api.clone(), "search_dramas", &json!({ "query": q })).await;
            traces.push(json!({ "tool": "search_dramas", "args": { "query": q }, "result": v }));
            let items = v["items"].as_array().map(|a| a.iter().take(5).collect::<Vec<_>>()).unwrap_or_default();
            if items.is_empty() {
                reply = format!("没有搜到相关短剧「{q}」，或该内容需要登录。");
            } else {
                let titles: Vec<String> = items.iter().map(|i| str_of(&i["title"])).filter(|s| !s.is_empty()).collect();
                if let Some(first) = items.first() {
                    let sid = str_of(&first["id"]);
                    let vid = str_of(&first["firstVideoId"]);
                    if !sid.is_empty() {
                        actions.push(json!({ "label": format!("播放《{}》", titles.first().cloned().unwrap_or_default()), "kind": "drama", "id": sid, "video": vid }));
                    }
                }
                actions.push(json!({ "label": "打开短剧发现", "kind": "drama_home", "id": "" }));
                reply = format!("搜到这些短剧：{}。点下方按钮可直接播放。", titles.join("、"));
            }
        }
    } else {
        // 默认当作书名/作者直接搜索，不再只回一段帮助文案
        let q = extract_query(message, &["搜一下", "搜索", "找一本", "找", "有没有", "关于", "小说", "帮我", "推荐"]);
        if q.is_empty() {
            reply = "直接输入书名或作者我就会去搜，例如「三体」「诡秘之主」；也可以说「离线下载《三体》」「查看书架」。".into();
        } else {
            let v = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
            traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": v }));
            let books = v["books"].as_array().map(|a| a.iter().take(8).collect::<Vec<_>>()).unwrap_or_default();
            if books.is_empty() {
                reply = format!("没找到「{q}」相关书籍。可以点「搜索」页加载更多结果或换关键词。");
            } else {
                let lines: Vec<String> = books.iter().enumerate().map(|(i, b)| {
                    format!("{}. 《{}》 · {}", i + 1, str_of(&b["title"]), str_of(&b["author"]))
                }).collect();
                for b in books.iter().take(3) {
                    let id = str_of(&b["id"]);
                    let title = str_of(&b["title"]);
                    if !id.is_empty() {
                        actions.push(json!({ "label": format!("打开《{title}》"), "kind": "book", "id": id }));
                    }
                }
                if let Some(first) = books.first() {
                    let id = str_of(&first["id"]);
                    if !id.is_empty() {
                        actions.push(json!({ "label": "下载离线包", "kind": "offline_dl", "id": id }));
                    }
                }
                reply = format!("找到 {} 本相关小说：\n{}\n点下方按钮打开详情或下载离线包。", v["total"], lines.join("\n"));
            }
        }
    }
    Ok(json!({ "reply": reply, "traces": traces, "actions": actions }))
}

fn extract_query(msg: &str, prefixes: &[&str]) -> String {
    let mut s = msg.trim().to_string();
    for p in prefixes {
        if let Some(pos) = s.find(p) {
            s = s[pos + p.len()..].to_string();
            break;
        }
    }
    for p in prefixes {
        s = s.replace(p, " ");
    }
    s.replace('《', "").replace('》', "")
        .replace('“', "").replace('”', "")
        .replace('"', "").replace('\'', "")
        .replace('，', " ").replace('。', " ").replace('、', " ")
        .trim().to_string()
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
    fn 提取关键词() {
        assert_eq!(extract_query("下载《三体》为 epub", &["下载", "导出"]).trim(), "三体为 epub");
    }
}
