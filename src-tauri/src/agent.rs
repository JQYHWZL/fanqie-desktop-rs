//! 内置 Agent：把客户端的搜索、书架、阅读、下载、短剧、登录与设置能力暴露为工具，
//! 可由任意 OpenAI 兼容模型（OpenAI / DeepSeek / 通义 / 本地 Ollama 等）以 function calling 驱动；
//! 没配 API Key 时也有本地意图引擎直接干活，开箱即用。

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::appapi::AppApi;
use crate::util::{data_dir, str_of, R, Req};

static HISTORY: Mutex<Option<Vec<Value>>> = Mutex::new(None);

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
            Ok(v) => json!({ "seriesId": v["id"], "title": v["title"], "episodeCount": v["episodeCount"] }),
            Err(e) => json!({ "error": e }),
        },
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
    Ok(json!({ "reply": reply["reply"], "traces": reply["traces"], "mode": mode }))
}

/// 本地意图引擎：不配置大模型 key 也能完成常用操作
async fn local_agent(api: Arc<AppApi>, message: &str) -> R<Value> {
    let mut traces = vec![];
    let lower = message.to_lowercase();
    let reply: String;

    if lower.contains("数据") || lower.contains("存储") || lower.contains("目录") || lower.contains("设置") {
        let cfg = crate::settings::get();
        reply = format!(
            "应用数据目录：{}\n下载目录：{}\n这些路径也可以在「设置」页直接查看和打开。",
            str_of(&cfg["dataDir"]), str_of(&cfg["downloadDir"])
        );
    } else if lower.contains("登录") || lower.contains("扫码") {
        let v = call_tool(api.clone(), "login_status", &json!({})).await;
        traces.push(json!({ "tool": "login_status", "args": {}, "result": v }));
        reply = if v["loggedIn"].as_bool().unwrap_or(false) {
            "番茄账号已登录，登录态相关内容可以直接访问。".into()
        } else {
            "当前未登录番茄账号。「新上架」「发现好书」等部分内容需要登录，请点右上角「登录」扫码解锁。".into()
        };
    } else if lower.contains("下载") || lower.contains("导出") {
        // 从「下载《书名》」或「把 书名 下载成 epub」里提取关键词
        let q = extract_query(message, &["下载", "导出", "保存到本地", "整本"]);
        if q.is_empty() {
            reply = "请告诉我书名，例如：下载《诡秘之主》为 epub。".into();
        } else {
            let found = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
            traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": found }));
            let first = found["books"][0].clone();
            if str_of(&first["id"]).is_empty() {
                reply = format!("没有搜到「{q}」，换个关键词试试，或先检查登录状态。");
            } else {
                let fmt = if lower.contains("epub") { "epub" } else if lower.contains("md") || lower.contains("markdown") { "md" } else { "txt" };
                let id = str_of(&first["id"]);
                let res = call_tool(api.clone(), "download_novel", &json!({ "book_id": id, "format": fmt })).await;
                traces.push(json!({ "tool": "download_novel", "args": { "book_id": id, "format": fmt }, "result": res }));
                reply = format!("已开始后台下载《{}》（{}），进度可在「本地下载」页查看。", str_of(&first["title"]), fmt.to_uppercase());
            }
        }
    } else if lower.contains("书架") {
        let v = call_tool(api.clone(), "get_bookshelf", &json!({})).await;
        traces.push(json!({ "tool": "get_bookshelf", "args": {}, "result": v }));
        let n = v["count"].as_u64().unwrap_or(0);
        let titles: Vec<String> = v["books"].as_array().map(|a| a.iter().take(5)
            .map(|b| str_of(&b["title"])).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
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
                let titles: Vec<String> = items.iter().map(|i| str_of(&i["title"]).or_else(|| "未命名短剧".into())).collect();
                reply = format!("搜到这些短剧：{}。可在「短剧」页点开直接播放。", titles.join("、"));
            }
        }
    } else if lower.contains("搜") || lower.contains("找") || lower.contains("书") {
        let q = extract_query(message, &["搜一下", "搜索", "找一本", "找", "有没有", "关于", "小说"]);
        if q.is_empty() {
            reply = "请给出书名或作者，例如：搜《大奉打更人》。".into();
        } else {
            let v = call_tool(api.clone(), "search_books", &json!({ "query": q, "page": 0 })).await;
            traces.push(json!({ "tool": "search_books", "args": { "query": q }, "result": v }));
            let books = v["books"].as_array().map(|a| a.iter().take(8).collect::<Vec<_>>()).unwrap_or_default();
            if books.is_empty() {
                reply = format!("没找到「{q}」相关书籍。可以点「搜索」页加载更多结果或换关键词。");
            } else {
                let lines: Vec<String> = books.iter().enumerate().map(|(i, b)| {
                    format!("{}. 《{}》 · {}（{}）", i + 1, str_of(&b["title"]), str_of(&b["author"]).or_else(|| "未知作者".into()), str_of(&b["id"]))
                }).collect();
                reply = format!("找到 {} 本相关小说：\n{}\n在「设置」里配置大模型 API Key 后，Agent 还能自动加书架、下载全书并解释正文。", v["total"], lines.join("\n"));
            }
        }
    } else {
        reply = "我可以帮你：搜小说 / 搜短剧 / 下载整本到本地 / 看书架 / 查看数据目录与登录状态。\n例如在设置里填入兼容 OpenAI 的 API Key 后，直接说「找一本起点风格的历史小说并下载 epub」。".into();
    }
    Ok(json!({ "reply": reply, "traces": traces }))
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
