//! 书内渐进式全文搜索：后台逐章扫描，命中即时累积，不阻塞阅读、不一次性下载整本书。
//!
//! - 已下载离线包的章节直接从本地读取，秒级命中；
//! - 未下载章节复用 chapters 缓存与预取，按需逐章取，随时可停止；
//! - 一个关键词可扫完整本目录并收集大量命中（每章最多 3 条摘要）。

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::util::str_of;

#[derive(Clone, Debug)]
pub struct Hit {
    pub index: usize,
    pub chapter_id: String,
    pub chapter_title: String,
    pub snippet: String,
}

#[derive(Default, Clone)]
pub struct State {
    pub query: String,
    pub scanned: usize,
    pub total: usize,
    pub hits: Vec<Hit>,
    pub done: bool,
    pub running: bool,
}

#[derive(Clone, Default)]
pub struct BookSearch {
    state: Arc<Mutex<State>>,
    stop: Arc<Mutex<bool>>,
}

impl BookSearch {
    pub fn snapshot(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    pub fn stop(&self) {
        *self.stop.lock().unwrap() = true;
        if let Ok(mut s) = self.state.lock() {
            s.running = false;
            s.done = true;
        }
    }

    /// 后台开始扫描；每次命中都写回共享状态供界面即时显示
    pub fn start(&self, _book_id: String, chapters: Vec<(String, String)>, query: String, max_chapters: usize) {
        let q = query.trim().to_string();
        self.stop();
        *self.stop.lock().unwrap() = false;
        {
            let mut s = self.state.lock().unwrap();
            *s = State {
                query: q.clone(),
                scanned: 0,
                total: chapters.len().min(max_chapters),
                hits: Vec::new(),
                done: false,
                running: true,
            };
        }
        if q.is_empty() || chapters.is_empty() {
            let mut s = self.state.lock().unwrap();
            s.running = false;
            s.done = true;
            return;
        }
        let state = self.state.clone();
        let stop = self.stop.clone();
        let api = crate::api();
        let offline_only = crate::settings::get_bool("offlineOnly", false);
        crate::spawn_bg(async move {
            let ql = q.to_lowercase();
            for (i, (cid, title)) in chapters.into_iter().take(max_chapters).enumerate() {
                if *stop.lock().unwrap() {
                    break;
                }
                let mut found = Vec::new();
                if title.to_lowercase().contains(&ql) {
                    found.push(format!("章节标题：{title}"));
                }
                let content = if offline_only {
                    crate::offline::read(&cid).map(|d| d.content).unwrap_or_default()
                } else if let Some(d) = crate::offline::read(&cid) {
                    d.content
                } else {
                    crate::chapters::fetch_background(api.as_ref(), &[cid.clone()], "")
                        .await
                        .ok()
                        .and_then(|m| m.get(&cid).map(|d| d.content.clone()))
                        .unwrap_or_default()
                };
                for para in content.split('\n') {
                    if para.to_lowercase().contains(&ql) {
                        found.push(snippet(para, &q, 90));
                        if found.len() >= 3 {
                            break;
                        }
                    }
                }
                if let Ok(mut s) = state.lock() {
                    s.scanned = i + 1;
                    for snippet in found {
                        s.hits.push(Hit {
                            index: i + 1,
                            chapter_id: cid.clone(),
                            chapter_title: title.clone(),
                            snippet,
                        });
                    }
                }
            }
            if let Ok(mut s) = state.lock() {
                s.running = false;
                s.done = true;
            }
        });
    }
}

fn snippet(text: &str, keyword: &str, max_chars: usize) -> String {
    let lower = text.to_lowercase();
    let kl = keyword.to_lowercase();
    let pos = lower.find(&kl).unwrap_or(0);
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let start = pos.saturating_sub(12).min(len.saturating_sub(1));
    let end = (start + keyword.chars().count() + max_chars).min(len);
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s.insert_str(0, "…");
    }
    if end < len {
        s.push('…');
    }
    s
}

/// 给 MCP / Agent 使用的有界书内搜索（默认最多扫描 80 章）
pub async fn search_book(api: Arc<crate::appapi::AppApi>, book_id: &str, query: &str, max_chapters: usize) -> Value {
    let q = query.trim();
    if q.is_empty() {
        return json!({ "error": "请输入搜索关键词" });
    }
    let mut chapters = crate::webapi::get_chapters(book_id).await;
    if chapters.as_array().map_or(true, |a| a.is_empty()) {
        chapters = crate::offline::catalog(book_id).unwrap_or(chapters);
    }
    let list: Vec<(String, String)> = chapters
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| (str_of(&x["id"]), str_of(&x["title"])))
        .filter(|(id, _)| !id.is_empty())
        .collect();
    let limit = max_chapters.clamp(1, 500);
    let ql = q.to_lowercase();
    let mut hits = Vec::new();
    let mut scanned = 0usize;
    for (i, (cid, title)) in list.iter().take(limit).enumerate() {
        let mut found = Vec::new();
        if title.to_lowercase().contains(&ql) {
            found.push(format!("章节标题：{title}"));
        }
        let content = if let Some(d) = crate::offline::read(cid) {
            d.content
        } else {
            crate::chapters::get_chapter_fast(api.clone(), cid)
                .await
                .map(|d| d.content)
                .unwrap_or_default()
        };
        for para in content.split('\n') {
            if para.to_lowercase().contains(&ql) {
                found.push(snippet(para, q, 80));
                if found.len() >= 2 {
                    break;
                }
            }
        }
        for s in found {
            hits.push(json!({
                "chapterIndex": i + 1,
                "bookId": book_id,
                "chapterId": cid,
                "chapterTitle": title,
                "snippet": s,
            }));
        }
        scanned = i + 1;
    }
    json!({
        "bookId": book_id,
        "query": q,
        "totalChapters": list.len(),
        "scanned": scanned,
        "hitCount": hits.len(),
        "hits": hits,
    })
}
