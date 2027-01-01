//! 应用设置：在旧版 settings.json 之外增加下载目录、Agent 配置、短剧偏好与数据目录说明。
//! 所有键都以扁平 JSON 保存，方便用户直接查看和手工修改。

use std::path::PathBuf;

use serde_json::{json, Map, Value};

use crate::util::{data_dir, str_of, R};

fn path() -> PathBuf {
    data_dir().join("app_settings.json")
}

pub fn defaults(data: &PathBuf) -> Value {
    let download = data.join("downloads");
    json!({
        "dataDir": data.to_string_lossy(),
        "downloadDir": download.to_string_lossy(),
        "downloadFormat": "txt",
        "searchPageSize": 20,
        "searchMaxPages": 200,
        "dramaAutoNext": true,
        "dramaDanmaku": true,
        "dramaQuality": "",
        "agentBaseUrl": "https://api.openai.com/v1",
        "agentApiKey": "",
        "agentModel": "gpt-4o-mini",
        "mcpEnabled": false,
        "mcpPort": "3333",
        "downloadRememberDir": false,
        "offlineOnly": false,
        "bookSearchMaxChapters": 500,
        "scrollSpeed": 1.0,
        "readingMode": "scroll",
        "lineHeight": "standard",
        "paraSpacing": "standard",
        "indent": true,
        "pageWidth": "full",
        "fontFamily": "sans",
        "readerTheme": "system",
        "migrationNoticeDismissed": false,
    })
}

fn read() -> Value {
    let mut cfg = defaults(&data_dir());
    if let Ok(text) = std::fs::read_to_string(path()) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let (Some(d), Some(s)) = (cfg.as_object_mut(), v.as_object()) {
                for (k, val) in s {
                    d.insert(k.clone(), val.clone());
                }
            }
        }
    }
    // 与旧版阅读设置保持同步：旧版 settings.json 里的键补充进来
    let legacy = crate::store::get_settings();
    if let (Some(d), Some(s)) = (cfg.as_object_mut(), legacy.as_object()) {
        for (k, val) in s {
            if !d.contains_key(k) {
                d.insert(k.clone(), val.clone());
            }
        }
    }
    cfg
}

fn write(cfg: &Value) -> R<Value> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(path(), serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(cfg.clone())
}

pub fn get() -> Value {
    read()
}

pub fn patch(updates: Value) -> R<Value> {
    let mut cfg = read();
    if let (Some(dst), Some(src)) = (cfg.as_object_mut(), updates.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    // 阅读相关的旧键同步写回 settings.json，保证两处设置一致
    let legacy_keys = ["fontSize", "lineHeight", "pageWidth", "comicWidth", "theme", "fontFamily",
        "readingMode", "paraSpacing", "indent"];
    let mut legacy = crate::store::get_settings();
    let mut changed = false;
    if let (Some(l), Some(c)) = (legacy.as_object_mut(), cfg.as_object()) {
        for k in legacy_keys {
            if let Some(v) = c.get(k) {
                l.insert(k.to_string(), v.clone());
                changed = true;
            }
        }
    }
    if changed {
        crate::store::save_settings(legacy);
    }
    write(&cfg)
}

pub fn get_str(key: &str) -> String {
    str_of(&read()[key])
}

pub fn get_i64(key: &str, fallback: i64) -> i64 {
    read()[key].as_i64().unwrap_or(fallback)
}

pub fn get_bool(key: &str, fallback: bool) -> bool {
    read()[key].as_bool().unwrap_or(fallback)
}

pub fn get_f32(key: &str, fallback: f32) -> f32 {
    read()[key].as_f64().map(|v| v as f32).unwrap_or(fallback)
}

pub fn download_dir() -> PathBuf {
    let raw = get_str("downloadDir");
    if raw.is_empty() {
        data_dir().join("downloads")
    } else {
        PathBuf::from(raw)
    }
}

pub fn set_download_dir(dir: &str) -> R<Value> {
    patch(json!({ "downloadDir": dir }))
}

pub fn migration_report() -> Value {
    std::fs::read_to_string(data_dir().join("migration-report.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({ "hasChanges": false }))
}

pub fn summary() -> Value {
    let cfg = read();
    let mut m = Map::new();
    for key in ["dataDir", "downloadDir", "downloadFormat", "searchPageSize", "searchMaxPages",
        "dramaAutoNext", "dramaDanmaku", "agentBaseUrl", "agentModel", "theme", "fontSize", "readingMode"] {
        if let Some(v) = cfg.get(key) {
            m.insert(key.to_string(), v.clone());
        }
    }
    m.insert("agentConfigured".into(), json!(!get_str("agentApiKey").is_empty()));
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 默认配置包含关键字段() {
        let cfg = defaults(&PathBuf::from("C:/tmp/fanqie"));
        assert_eq!(cfg["searchPageSize"], 20);
        assert_eq!(cfg["downloadFormat"], "txt");
        assert_eq!(cfg["agentBaseUrl"], "https://api.openai.com/v1");
    }
}
