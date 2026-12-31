//! 本地小说下载：把整本（或指定章节区间）直接导出到用户选定的文件夹，
//! 支持 TXT / Markdown / EPUB。章节正文取自已验证的 App 接口（含解密），
//! 失败时不会把试读残章写进文件；任务在后台执行，前端可实时看进度、暂停取消。

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::appapi::AppApi;
use crate::util::{str_of, R};

#[derive(Clone)]
struct Task {
    id: String,
    book_id: String,
    title: String,
    author: String,
    format: String,
    dir: PathBuf,
    file: String,
    total: usize,
    done: usize,
    failed: usize,
    status: String,
    message: String,
    cancel: Arc<AtomicBool>,
}

type Shared = Arc<Mutex<Task>>;
static TASKS: Mutex<Option<HashMap<String, Shared>>> = Mutex::new(None);

fn tasks() -> &'static Mutex<Option<HashMap<String, Shared>>> {
    &TASKS
}

fn task_json(t: &Task) -> Value {
    json!({
        "id": t.id,
        "bookId": t.book_id,
        "title": t.title,
        "author": t.author,
        "format": t.format,
        "dir": t.dir.to_string_lossy(),
        "file": t.file,
        "total": t.total,
        "done": t.done,
        "failed": t.failed,
        "percent": if t.total == 0 { 0 } else { (t.done * 100) / t.total },
        "status": t.status,
        "message": t.message,
    })
}

pub fn list() -> Value {
    let guard = tasks().lock().unwrap();
    let mut items: Vec<Value> = guard
        .as_ref()
        .map(|m| m.values().map(|t| task_json(&t.lock().unwrap())).collect())
        .unwrap_or_default();
    items.sort_by(|a, b| str_of(&b["id"]).cmp(&str_of(&a["id"])));
    Value::Array(items)
}

pub fn status(id: &str) -> Value {
    let guard = tasks().lock().unwrap();
    match guard.as_ref().and_then(|m| m.get(id)) {
        Some(t) => task_json(&t.lock().unwrap()),
        None => json!({ "id": id, "status": "missing" }),
    }
}

pub fn cancel(id: &str) -> bool {
    let guard = tasks().lock().unwrap();
    if let Some(t) = guard.as_ref().and_then(|m| m.get(id)) {
        t.lock().unwrap().cancel.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

fn safe_filename(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0') {
            out.push('_');
        } else {
            out.push(c);
        }
    }
    let out = out.trim().trim_matches('.').to_string();
    if out.is_empty() { "未命名小说".to_string() } else { out }
}

/// 启动后台下载任务，返回任务 id
pub async fn start(
    api: Arc<AppApi>,
    book_id: &str,
    format: &str,
    dir_override: &str,
    from: i64,
    to: i64,
) -> R<String> {
    let book_id = book_id.trim().to_string();
    if book_id.is_empty() {
        return Err("缺少书号".into());
    }
    let format = match format.to_lowercase().as_str() {
        "txt" | "md" | "markdown" | "epub" => {
            if format.to_lowercase().starts_with("md") || format == "markdown" { "md" } else { format.to_lowercase() }
        }
        _ => return Err("不支持的格式，请选择 txt / md / epub".into()),
    };
    let dir = if dir_override.trim().is_empty() {
        crate::settings::download_dir()
    } else {
        PathBuf::from(dir_override.trim())
    };
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建下载目录：{e}"))?;

    let detail = crate::webapi::get_book_detail(&book_id).await;
    let detail = if str_of(&detail["id"]).is_empty() {
        crate::offline::detail(&book_id).unwrap_or(detail)
    } else {
        detail
    };
    let title = if str_of(&detail["title"]).is_empty() { book_id.clone() } else { str_of(&detail["title"]) };
    let author = str_of(&detail["author"]);

    let mut chapters = crate::webapi::get_chapters(&book_id).await;
    if chapters.as_array().map_or(true, |a| a.is_empty()) {
        chapters = crate::offline::catalog(&book_id).unwrap_or(chapters);
    }
    let all: Vec<(String, String)> = chapters
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    let id = str_of(&c["id"]);
                    if id.is_empty() { None } else {
                        Some((id, if str_of(&c["title"]).is_empty() { "未命名章节".into() } else { str_of(&c["title"]) }))
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    if all.is_empty() {
        return Err("没有取到章节目录，请检查网络或先登录番茄账号".into());
    }
    let from = if from <= 0 { 1 } else { from } as usize;
    let to = if to <= 0 { all.len() } else { to.min(all.len() as i64) } as usize;
    if from > to {
        return Err("章节区间无效".into());
    }
    let selected = all[from - 1..to].to_vec();
    let ext = if format == "markdown" { "md" } else { format };
    let file_name = format!("{}.{}", safe_filename(&title), ext);
    let id = format!("{}-{}", now_ms(), rand::random::<u32>() % 10000);
    let task = Arc::new(Mutex::new(Task {
        id: id.clone(),
        book_id: book_id.clone(),
        title: title.clone(),
        author: author.clone(),
        format: ext.to_string(),
        dir: dir.clone(),
        file: file_name.clone(),
        total: selected.len(),
        done: 0,
        failed: 0,
        status: "running".into(),
        message: "开始下载".into(),
        cancel: Arc::new(AtomicBool::new(false)),
    }));
    {
        let mut guard = tasks().lock().unwrap();
        guard.get_or_insert_with(HashMap::new).insert(id.clone(), task.clone());
    }
    let cancel = task.lock().unwrap().cancel.clone();
    tauri::async_runtime::spawn(async move {
        let result = run_task(api, task.clone(), selected, title.clone(), author.clone(), ext, from).await;
        let mut t = task.lock().unwrap();
        match result {
            Ok(path) => {
                t.status = "done".into();
                t.message = format!("已保存到 {}", path.display());
            }
            Err(e) if cancel.load(Ordering::Relaxed) => {
                t.status = "cancelled".into();
                t.message = "已取消".into();
            }
            Err(e) => {
                t.status = "failed".into();
                t.message = e;
            }
        }
    });
    Ok(id)
}

async fn run_task(
    api: Arc<AppApi>,
    task: Shared,
    chapters: Vec<(String, String)>,
    title: String,
    author: String,
    format: String,
    start_no: usize,
) -> R<PathBuf> {
    let (dir, file_name, cancel) = {
        let t = task.lock().unwrap();
        (t.dir.clone(), t.file.clone(), t.cancel.clone())
    };
    let path = dir.join(&file_name);
    let mut epub = if format == "epub" {
        Some(Epub::new(&title, &author))
    } else {
        None
    };
    let mut text = File::create(&path).map_err(|e| format!("无法写入文件：{e}"))?;
    if format == "txt" {
        let _ = writeln!(text, "{title}");
        if !author.is_empty() {
            let _ = writeln!(text, "作者：{author}");
        }
        let _ = writeln!(text);
    } else if format == "md" {
        let _ = writeln!(text, "# {title}\n");
        if !author.is_empty() {
            let _ = writeln!(text, "> 作者：{author}\n");
        }
    }
    for (i, (chapter_id, chapter_title)) in chapters.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let no = start_no + i;
        match fetch_content(api.clone(), chapter_id).await {
            Ok(content) => {
                let body = if content.trim().is_empty() { "（本章暂无正文）".to_string() } else { content };
                if let Some(e) = epub.as_mut() {
                    e.add_chapter(no, chapter_title, &body);
                } else if format == "md" {
                    let _ = writeln!(text, "## {}\n\n{}\n", chapter_title, body);
                } else {
                    let _ = writeln!(text, "{}\n{}\n", chapter_title, body);
                }
                let mut t = task.lock().unwrap();
                t.done += 1;
                t.message = format!("正在下载第 {no} 章 / {}", t.total);
            }
            Err(e) => {
                crate::applog!("下载章节 {chapter_id} 失败：{e}");
                let mut t = task.lock().unwrap();
                t.failed += 1;
                t.done += 1;
                t.message = format!("第 {no} 章获取失败：{e}");
                if let Some(ep) = epub.as_mut() {
                    ep.add_chapter(no, chapter_title, "（本章获取失败，可稍后重试）");
                } else if format == "md" {
                    let _ = writeln!(text, "## {}\n\n（本章获取失败）\n", chapter_title);
                } else {
                    let _ = writeln!(text, "{}\n（本章获取失败）\n", chapter_title);
                }
            }
        }
        if i % 5 == 0 {
            let _ = text.flush();
        }
    }
    let _ = text.flush();
    drop(text);
    if let Some(epub) = epub {
        let bytes = epub.finish();
        fs::write(&path, bytes).map_err(|e| format!("写入 EPUB 失败：{e}"))?;
    }
    Ok(path)
}

async fn fetch_content(api: Arc<AppApi>, item_id: &str) -> R<String> {
    if let Some(d) = crate::offline::read(item_id) {
        return Ok(d.content);
    }
    match crate::chapters::get_chapter(api.clone(), item_id, false).await {
        Ok(d) => Ok(d.content),
        Err(e) if e == crate::chapters::PREFETCH_MISS => {
            Ok(crate::chapters::get_chapter(api, item_id, false).await?.content)
        }
        Err(e) => {
            // 网页兜底可能只有试读片段，下载时宁可标失败也不要写入残章
            crate::applog!("下载正文 {item_id} App 失败，尝试网页接口：{e}");
            let web = crate::webapi::get_chapter_content(item_id).await;
            if web["partial"].as_bool().unwrap_or(false) {
                return Err("该章节需要登录番茄账号才能阅读全文".into());
            }
            let content = str_of(&web["content"]);
            let content = crate::fontdecode::decode_text(&content);
            if content.is_empty() {
                Err("正文为空，可能需要登录番茄账号".into())
            } else {
                Ok(content)
            }
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

// ---------------------------------------------------------------- 极简 EPUB（ZIP Store + CRC32）
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

struct Epub {
    title: String,
    author: String,
    files: Vec<(String, Vec<u8>)>,
}

impl Epub {
    fn new(title: &str, author: &str) -> Self {
        Self { title: title.to_string(), author: author.to_string(), files: vec![] }
    }

    fn add_chapter(&mut self, no: usize, title: &str, body: &str) {
        let xhtml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head><body><h2>{}</h2>{}</body></html>",
            xml_escape(title),
            xml_escape(title),
            body.split('\n').filter(|l| !l.trim().is_empty()).map(|l| format!("<p>{}</p>", xml_escape(l))).collect::<String>()
        );
        self.files.push((format!("OEBPS/chapter_{:05}.xhtml", no), xhtml.into_bytes()));
    }

    fn finish(mut self) -> Vec<u8> {
        let manifest: String = self.files.iter().map(|(name, _)| {
            format!("<item id=\"c{}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>", name.chars().filter(|c| c.is_ascii_digit()).collect::<String>(), name.rsplit('/').next().unwrap_or(""))
        }).collect();
        let spine: String = self.files.iter().map(|(name, _)| {
            format!("<itemref idref=\"c{}\"/>", name.chars().filter(|c| c.is_ascii_digit()).collect::<String>())
        }).collect();
        let opf = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"2.0\" unique-identifier=\"BookId\"><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><dc:language>zh-CN</dc:language><dc:identifier id=\"BookId\">fanqie-{}-{}</dc:identifier></metadata><manifest><item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/><item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>{}</manifest><spine toc=\"ncx\">{}</spine></package>",
            xml_escape(&self.title), xml_escape(&self.author), now_ms(), rand::random::<u32>(), manifest, spine
        );
        let nav: String = self.files.iter().enumerate().map(|(i, (name, _))| {
            let id: String = name.chars().filter(|c| c.is_ascii_digit()).collect();
            format!("<navPoint id=\"n{}\" playOrder=\"{}\"><navLabel><text>第 {} 章</text></navLabel><content src=\"{}\"/></navPoint>", i + 1, i + 1, i + 1, name.rsplit('/').next().unwrap_or(""))
        }).collect();
        let ncx = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"fanqie-{}-{}\"/></head><docTitle><text>{}</text></docTitle><navMap>{}</navMap></ncx>",
            now_ms(), rand::random::<u32>(), xml_escape(&self.title), nav
        );
        let container = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>";
        let css = "body{font-family:serif;line-height:1.8;margin:1em 1.2em}h2{font-size:1.2em}p{text-indent:2em;margin:0 0 .6em}";

        let mut all: Vec<(String, Vec<u8>)> = vec![
            ("mimetype".into(), b"application/epub+zip".to_vec()),
            ("META-INF/container.xml".into(), container.as_bytes().to_vec()),
            ("OEBPS/content.opf".into(), opf.into_bytes()),
            ("OEBPS/toc.ncx".into(), ncx.into_bytes()),
            ("OEBPS/style.css".into(), css.as_bytes().to_vec()),
        ];
        all.append(&mut self.files);
        build_zip(all)
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn build_zip(files: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let name_b = name.as_bytes();
        let crc = crc32(&data);
        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes()); // local header
        out.extend_from_slice(&20u16.to_le_bytes());          // version
        out.extend_from_slice(&0u16.to_le_bytes());           // flags
        out.extend_from_slice(&0u16.to_le_bytes());           // store
        out.extend_from_slice(&0u16.to_le_bytes());           // time
        out.extend_from_slice(&0u16.to_le_bytes());           // date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(&data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }
    let cd_start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 文件名净化与zip结构() {
        assert_eq!(safe_filename("a/b:c*?"), "a_b_c__");
        let zip = build_zip(vec![("mimetype".into(), b"application/epub+zip".to_vec())]);
        assert_eq!(&zip[..4], &0x0403_4b50u32.to_le_bytes());
        assert!(zip.windows(4).any(|w| w == 0x0605_4b50u32.to_le_bytes()));
    }
}
