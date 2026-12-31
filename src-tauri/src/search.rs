//! 全量分页搜索。
//! 原版搜索把 offset 写死为 0、count 写死为 10，且命令完全忽略前端传来的 page，
//! 导致每次只能搜到前 10 本。这里维护按关键词缓存的会话，逐页追加、去重，
//! 同时透传服务端的 search_id / passback 游标，并支持小说与短剧两种结果。

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::appapi::AppApi;
use crate::util::str_of;

#[derive(Default, Clone)]
struct Session {
    books: Vec<Value>,
    offset: i64,
    search_id: String,
    passback: String,
    has_more: bool,
    source: String,
}

static SESSIONS: Mutex<Option<HashMap<String, Session>>> = Mutex::new(None);

fn sessions() -> &'static Mutex<Option<HashMap<String, Session>>> {
    &SESSIONS
}

fn push_unique(dst: &mut Vec<Value>, items: &[Value]) -> usize {
    let mut added = 0;
    for item in items {
        let id = str_of(&item["id"]);
        if id.is_empty() || !dst.iter().any(|x| str_of(&x["id"]) == id) {
            dst.push(item.clone());
            added += 1;
        }
    }
    added
}

/// 搜索小说：page=0 重置并开始新搜索，page>=1 继续追加下一页
pub async fn books(api: &AppApi, query: &str, page: i64) -> Value {
    let query = query.trim().to_string();
    if query.is_empty() {
        return json!({ "query": "", "books": [], "total": 0, "page": 0, "hasMore": false, "source": "" });
    }
    let page_size = crate::settings::get_i64("searchPageSize", 20).clamp(5, 50);
    let max_pages = crate::settings::get_i64("searchMaxPages", 10).clamp(1, 50);
    let page = page.max(0).min(max_pages - 1);

    let mut state = {
        let guard = sessions().lock().unwrap();
        guard.as_ref().and_then(|m| m.get(&query)).cloned().unwrap_or_default()
    };
    if page == 0 {
        state = Session::default();
    }
    let offset = if page == 0 { 0 } else { state.offset };

    let result = api
        .search_books_paged(&query, offset, page_size, &state.search_id, &state.passback)
        .await;
    let (mut batch, has_more, next_offset, sid, passback, source) = match result {
        Ok(v) => (
            v["books"].as_array().cloned().unwrap_or_default(),
            v["hasMore"].as_bool().unwrap_or(false),
            v["offset"].as_i64().unwrap_or(offset + 20),
            str_of(&v["searchId"]),
            str_of(&v["passback"]),
            "app",
        ),
        Err(e) => {
            crate::applog!("App 分页搜索失败，回退网页搜索：{e}");
            let v = crate::webapi::search(&query, page).await;
            let b = v["books"].as_array().cloned().unwrap_or_default();
            let more = v["hasMore"].as_bool().unwrap_or(false);
            let next_offset = offset + b.len() as i64;
            (b, more, next_offset, String::new(), String::new(), "web")
        }
    };
    // 网页兜底本身不支持偏移，第二页以后不再追加重复内容
    if source == "web" && page > 0 {
        batch.clear();
    }
    let added = push_unique(&mut state.books, &batch);
    // 服务端给空页或去重后没有新增，就认为到底了，避免无限「加载更多」
    let has_more = has_more && added > 0 && page + 1 < max_pages;
    state.offset = next_offset.max(state.offset + added as i64);
    state.search_id = sid;
    state.passback = passback;
    state.has_more = has_more;
    state.source = source.to_string();

    let out = json!({
        "query": query,
        "books": state.books,
        "added": added,
        "total": state.books.len(),
        "page": page,
        "hasMore": has_more,
        "source": source,
    });
    {
        let mut guard = sessions().lock().unwrap();
        guard.get_or_insert_with(HashMap::new).insert(query, state);
    }
    out
}

/// 搜索短剧（带分页累积）
pub async fn dramas(query: &str, offset: u64) -> Value {
    let query = query.trim().to_string();
    if query.is_empty() {
        return json!({ "items": [], "hasMore": false, "offset": 0 });
    }
    match crate::hongguo::search(&query, offset).await {
        Ok(v) => {
            let items = v["items"].as_array().cloned().unwrap_or_default();
            let next = v["nextOffset"].as_u64().unwrap_or(offset + items.len() as u64);
            let has_more = v["hasMore"].as_bool().unwrap_or(false) && !items.is_empty();
            json!({ "items": items, "hasMore": has_more, "offset": next })
        }
        Err(e) => {
            crate::applog!("短剧搜索失败：{e}");
            let gate = crate::gate::classify_error("短剧搜索", &e);
            if gate != crate::gate::Gate::Ok {
                return crate::gate::gate_json(&gate);
            }
            json!({ "items": [], "hasMore": false, "offset": offset, "error": e })
        }
    }
}

pub fn clear_cache() {
    if let Ok(mut guard) = sessions().lock() {
        *guard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 去重追加() {
        let mut dst = vec![json!({"id":"1"}), json!({"id":"2"})];
        let added = push_unique(&mut dst, &[json!({"id":"2"}), json!({"id":"3"})]);
        assert_eq!(added, 1);
        assert_eq!(dst.len(), 3);
    }
}
