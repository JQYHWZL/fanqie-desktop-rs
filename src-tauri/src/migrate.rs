//! 旧版数据自动承接。
//!
//! 替换原 exe 后，应用仍使用同一个 Tauri identifier（com.fanqie.desktop），
//! 因此默认的 `%APPDATA%\com.fanqie.desktop\data` 直接就是原数据目录，书架和进度天然不断档。
//! 除此之外，启动时还会扫描 Electron 旧版、便携版（exe 同级 data 目录）、LOCALAPPDATA 等位置，
//! 把书架、分组、书签、阅读设置、登录态、设备注册信息和离线书合并过来，并留下迁移报告。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::util::str_of;

#[derive(Default, Debug)]
pub struct Report {
    pub sources: Vec<String>,
    pub books_merged: usize,
    pub settings_merged: usize,
    pub groups_merged: usize,
    pub bookmarks_merged: usize,
    pub account_migrated: bool,
    pub device_migrated: bool,
    pub offline_copied: usize,
    pub warnings: Vec<String>,
}

impl Report {
    pub fn to_json(&self) -> Value {
        json!({
            "sources": self.sources,
            "booksMerged": self.books_merged,
            "settingsMerged": self.settings_merged,
            "groupsMerged": self.groups_merged,
            "bookmarksMerged": self.bookmarks_merged,
            "accountMigrated": self.account_migrated,
            "deviceMigrated": self.device_migrated,
            "offlineCopied": self.offline_copied,
            "warnings": self.warnings,
            "hasChanges": !self.sources.is_empty(),
        })
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json(path: &Path, value: &Value) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(value) {
        let _ = fs::write(path, text);
    }
}

fn first_non_empty(a: String, b: String) -> String {
    if a.is_empty() { b } else { a }
}

fn book_id(item: &Value) -> String {
    first_non_empty(str_of(&item["book"]["id"]), first_non_empty(str_of(&item["book_id"]), str_of(&item["id"])))
}

fn updated_at(item: &Value) -> String {
    for key in ["updatedAt", "lastReadTime", "readTime", "updated_at"] {
        let v = str_of(&item[key]);
        if !v.is_empty() {
            return v;
        }
    }
    String::new()
}

/// 合并书架：按书号去重，读写进度取时间戳较新的一条
fn merge_shelf(dst: &mut Value, src: &Value, report: &mut Report) {
    let Value::Array(items) = src else { return };
    let Some(dst) = dst.as_array_mut() else { return };
    for item in items {
        let id = book_id(item);
        if id.is_empty() {
            continue;
        }
        if let Some(pos) = dst.iter().position(|x| book_id(x) == id) {
            if updated_at(item) > updated_at(&dst[pos]) {
                dst[pos] = item.clone();
                report.books_merged += 1;
            }
        } else {
            dst.push(item.clone());
            report.books_merged += 1;
        }
    }
}

/// 合并设置：当前设置优先，只补齐缺失字段
fn merge_settings(dst: &mut Map<String, Value>, src: &Map<String, Value>, report: &mut Report) {
    for (k, v) in src {
        if !dst.contains_key(k) {
            dst.insert(k.clone(), v.clone());
            report.settings_merged += 1;
        }
    }
}

fn merge_groups(dst: &mut Value, src: &Value, report: &mut Report) {
    let Value::Object(d) = dst else { return };
    let Value::Object(s) = src else { return };
    let groups = d["groups"].as_array_mut().map(|a| a as &mut Vec<Value>);
    if let (Some(dst_groups), Some(src_groups)) = (groups, s["groups"].as_array()) {
        for g in src_groups {
            let id = str_of(&g["id"]);
            if !id.is_empty() && !dst_groups.iter().any(|x| str_of(&x["id"]) == id) {
                dst_groups.push(g.clone());
                report.groups_merged += 1;
            }
        }
    }
    if let (Some(dst_books), Some(src_books)) = (d["books"].as_object_mut(), s["books"].as_object()) {
        for (k, v) in src_books {
            if !dst_books.contains_key(k) {
                dst_books.insert(k.clone(), v.clone());
                report.groups_merged += 1;
            }
        }
    }
}

fn merge_bookmarks(dst: &mut Value, src: &Value, report: &mut Report) {
    let Value::Object(d) = dst else { return };
    let Value::Object(s) = src else { return };
    for (book, list) in s {
        let entry = d.entry(book.clone()).or_insert_with(|| json!([]));
        if let (Some(dst_arr), Some(src_arr)) = (entry.as_array_mut(), list.as_array()) {
            for b in src_arr {
                let key = format!("{}|{}|{}", str_of(&b["chapterId"]), str_of(&b["para"]), str_of(&b["text"]));
                let exists = dst_arr.iter().any(|x| {
                    format!("{}|{}|{}", str_of(&x["chapterId"]), str_of(&x["para"]), str_of(&x["text"])) == key
                });
                if !exists {
                    dst_arr.push(b.clone());
                    report.bookmarks_merged += 1;
                }
            }
        }
    }
}

fn copy_dir_missing(src: &Path, dst: &Path, report: &mut Report) {
    let Ok(entries) = fs::read_dir(src) else { return };
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_missing(&from, &to, report);
        } else if from.is_file() && !to.exists() {
            if let Some(parent) = to.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::copy(&from, &to).is_ok() {
                report.offline_copied += 1;
            }
        }
    }
}

fn copy_file_missing(src: &Path, dst: &Path) -> bool {
    if !src.is_file() || dst.exists() {
        return false;
    }
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::copy(src, dst).is_ok()
}

fn same_path(a: &Path, b: &Path) -> bool {
    fn norm(p: &Path) -> Vec<String> {
        p.components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect()
    }
    norm(a) == norm(b)
}

/// 列出所有可能的旧数据目录；当前目录本身会被跳过，避免自己合并自己
pub fn candidate_dirs(current: &Path, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    let mut push = |p: PathBuf| {
        if !same_path(&p, current) && !out.contains(&p) {
            out.push(p);
        }
    };
    let env_dir = |key: &str| std::env::var(key).ok().map(PathBuf::from);
    let appdata = env_dir("APPDATA");
    let local = env_dir("LOCALAPPDATA");
    let home = env_dir("HOME").or_else(|| env_dir("USERPROFILE"));

    if let Some(a) = &appdata {
        push(a.join("fanqie-desktop").join("data"));
        push(a.join("fanqie-desktop"));
        push(a.join("com.fanqie.desktop").join("data"));
        push(a.join("番茄小说").join("data"));
    }
    if let Some(l) = &local {
        push(l.join("com.fanqie.desktop").join("data"));
        push(l.join("fanqie-desktop").join("data"));
        push(l.join("Programs").join("fanqie-desktop").join("data"));
        push(l.join("Programs").join("番茄小说").join("data"));
    }
    if let Some(h) = &home {
        push(h.join(".local").join("share").join("com.fanqie.desktop").join("data"));
        push(h.join("Library").join("Application Support").join("com.fanqie.desktop").join("data"));
    }
    if let Some(exe) = exe_dir {
        push(exe.join("data"));
        push(exe.join("fanqie-desktop").join("data"));
        push(exe.join("_internal").join("data"));
        push(exe.join("resources").join("data"));
    }
    out.retain(|p| p.is_dir());
    out
}

/// 执行一次迁移，返回详细报告并落盘 `migration-report.json`
pub fn run(data_dir: &Path, exe_dir: Option<PathBuf>) -> Report {
    let _ = fs::create_dir_all(data_dir);
    let mut report = Report::default();
    let candidates = candidate_dirs(data_dir, exe_dir.as_deref());

    for old in candidates {
        let has_any = ["bookshelf.json", "settings.json", "shelf_groups.json", "bookmarks.json",
            "account.json", "device.json", "offline"]
            .iter().any(|n| old.join(n).exists());
        if !has_any {
            continue;
        }
        report.sources.push(old.to_string_lossy().to_string());

        if let Some(v) = read_json(&old.join("bookshelf.json")) {
            let path = data_dir.join("bookshelf.json");
            let mut shelf = read_json(&path).unwrap_or_else(|| json!([]));
            merge_shelf(&mut shelf, &v, &mut report);
            write_json(&path, &shelf);
        }
        if let Some(v) = read_json(&old.join("settings.json")) {
            let path = data_dir.join("settings.json");
            let mut cur = read_json(&path).unwrap_or_else(|| json!({}));
            if let (Some(d), Some(s)) = (cur.as_object_mut(), v.as_object()) {
                merge_settings(d, s, &mut report);
                write_json(&path, &cur);
            }
        }
        if let Some(v) = read_json(&old.join("shelf_groups.json")) {
            let path = data_dir.join("shelf_groups.json");
            let mut cur = read_json(&path).unwrap_or_else(|| json!({ "groups": [], "books": {} }));
            merge_groups(&mut cur, &v, &mut report);
            write_json(&path, &cur);
        }
        let bm_old = old.join("bookmarks.json");
        if let Some(v) = read_json(&bm_old) {
            let path = data_dir.join("bookmarks.json");
            let mut cur = read_json(&path).unwrap_or_else(|| json!({}));
            merge_bookmarks(&mut cur, &v, &mut report);
            write_json(&path, &cur);
        }
        let bm_dir = old.join("bookmarks");
        if bm_dir.is_dir() {
            let dst_dir = data_dir.join("bookmarks");
            let _ = fs::create_dir_all(&dst_dir);
            for entry in fs::read_dir(&bm_dir).into_iter().flatten().flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("json") {
                    if let Some(v) = read_json(&p) {
                        // 旧版按书分文件时，内容是数组；按文件名（书号）并入 bookmarks.json
                        let mut all = read_json(&data_dir.join("bookmarks.json")).unwrap_or_else(|| json!({}));
                        if let Some(arr) = v.as_array() {
                            let key = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                            if let Some(dst_arr) = all[key].as_array_mut() {
                                for b in arr {
                                    if !dst_arr.contains(b) {
                                        dst_arr.push(b.clone());
                                        report.bookmarks_merged += 1;
                                    }
                                }
                            } else {
                                all[key] = Value::Array(arr.clone());
                                report.bookmarks_merged += arr.len();
                            }
                        } else {
                            merge_bookmarks(&mut all, &v, &mut report);
                        }
                        write_json(&data_dir.join("bookmarks.json"), &all);
                        copy_file_missing(&p, &dst_dir.join(entry.file_name()));
                    }
                }
            }
        }
        if copy_file_missing(&old.join("account.json"), &data_dir.join("account.json")) {
            report.account_migrated = true;
        }
        if copy_file_missing(&old.join("device.json"), &data_dir.join("device.json")) {
            report.device_migrated = true;
        }
        for extra in ["appearance.json", "boss_key.json", "moyu.json", "font_list.json"] {
            copy_file_missing(&old.join(extra), &data_dir.join(extra));
        }
        if old.join("offline").is_dir() {
            copy_dir_missing(&old.join("offline"), &data_dir.join("offline"), &mut report);
        }
        if old.join("fonts").is_dir() {
            copy_dir_missing(&old.join("fonts"), &data_dir.join("fonts"), &mut report);
        }
    }

    // 新加的 settings.json 里写明数据目录，方便用户在设置页直接看到
    let settings_path = data_dir.join("settings.json");
    let mut settings = read_json(&settings_path).unwrap_or_else(|| json!({}));
    if let Some(obj) = settings.as_object_mut() {
        if !obj.contains_key("dataDir") {
            obj.insert("dataDir".into(), json!(data_dir.to_string_lossy()));
        }
    }
    write_json(&settings_path, &settings);
    write_json(&data_dir.join("migration-report.json"), &report.to_json());
    report
}

/// 判断是否存在任何旧版数据，用于设置页显示「检测到可迁移数据」
pub fn has_legacy(current: &Path, exe_dir: Option<&Path>) -> bool {
    candidate_dirs(current, exe_dir).iter().any(|p| {
        ["bookshelf.json", "account.json", "offline"].iter().any(|n| p.join(n).exists())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 合并书架去重并按进度取新() {
        let mut dst = json!([{ "book": { "id": "1" }, "updatedAt": "2025-01-01", "progress": 10 }]);
        let mut rep = Report::default();
        merge_shelf(
            &mut dst,
            &json!([
                { "book": { "id": "1" }, "updatedAt": "2026-01-01", "progress": 99 },
                { "book": { "id": "2" }, "updatedAt": "2025-02-01" }
            ]),
            &mut rep,
        );
        assert_eq!(dst.as_array().map(|a| a.len()).unwrap_or(0), 2);
        assert_eq!(dst[0]["progress"], 99);
        assert_eq!(rep.books_merged, 2);
    }

    #[test]
    fn 设置合并不覆盖当前值() {
        let mut dst = serde_json::from_str::<Map<String, Value>>(r#"{"theme":"dark"}"#).unwrap();
        let mut rep = Report::default();
        let src = serde_json::from_str::<Map<String, Value>>(r#"{"theme":"light","fontSize":20}"#).unwrap();
        merge_settings(&mut dst, &src, &mut rep);
        assert_eq!(dst["theme"], "dark");
        assert_eq!(dst["fontSize"], 20);
        assert_eq!(rep.settings_merged, 1);
    }
}
