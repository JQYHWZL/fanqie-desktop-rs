//! 书籍详情、阅读器、短剧原生播放三个页面

use egui::{Align, CornerRadius, Label, Layout, Rect, RichText, Sense, Slider, Ui, Vec2};
use serde_json::{json, Value};

use crate::gui::common::{
    self, ghost_button, login_gate, muted, page_title, primary_button, section_title, underline_tabs,
    AsyncVal, CoverCache,
};
use crate::gui::pages::{books_of, first_id, fmt_count, Action, Ctx};
use crate::gui::theme::palette;
use crate::gui::Nav;
use crate::util::str_of;

pub struct BookPage {
    pub book_id: String,
    detail: AsyncVal<Value>,
    chapters: AsyncVal<Value>,
    show_all: bool,
    initialized: bool,
}

impl Default for BookPage {
    fn default() -> Self {
        Self {
            book_id: String::new(),
            detail: AsyncVal::new(),
            chapters: AsyncVal::new(),
            show_all: false,
            initialized: false,
        }
    }
}

impl BookPage {
    pub fn open(&mut self, id: &str) {
        self.book_id = id.to_string();
        self.detail.reset();
        self.chapters.reset();
        self.show_all = false;
        self.initialized = true;
    }

    fn load_detail(&mut self) -> Option<Result<Value, String>> {
        let id = self.book_id.clone();
        self.detail.poll(move || async move {
            let mut d = crate::webapi::get_book_detail(&id).await;
            if str_of(&d["id"]).is_empty() {
                d = crate::offline::detail(&id).unwrap_or(d);
            }
            Ok(d)
        })
    }

    fn load_chapters(&mut self) -> Option<Result<Value, String>> {
        let id = self.book_id.clone();
        let offline_only = crate::settings::get_bool("offlineOnly", false);
        self.chapters.poll(move || async move {
            if offline_only {
                return Ok(crate::offline::catalog(&id).unwrap_or_else(|| json!([])));
            }
            let mut c = crate::webapi::get_chapters(&id).await;
            if c.as_array().map_or(true, |a| a.is_empty()) {
                c = crate::offline::catalog(&id).unwrap_or(c);
            }
            Ok(c)
        })
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        if self.book_id.is_empty() {
            ui.label("未选择书籍");
            return action;
        }

        let detail = self.load_detail();
        let chapters = self.load_chapters();
        let d = match detail {
            Some(Ok(v)) => v,
            Some(Err(e)) => {
                ui.label(RichText::new(format!("加载失败：{e}")).color(p.danger));
                return action;
            }
            None => {
                ui.label(RichText::new("正在加载书籍详情…").color(p.text_secondary));
                return action;
            }
        };

        let title = str_of(&d["title"]);
        let author = str_of(&d["author"]);
        let cover = str_of(&d["cover"]);
        let desc = str_of(&d["description"]);
        let category = str_of(&d["category"]);
        let word_count = str_of(&d["wordCount"]);
        let latest = str_of(&d["latestChapter"]);

        ui.horizontal_top(|ui| {
            let tex = c.covers.get(ui.ctx(), &cover);
            let cover_w = 120.0;
            let cover_h = 160.0;
            let (r, _) = ui.allocate_exact_size(Vec2::new(cover_w, cover_h), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(8), p.bg_card);
            if let Some(t) = tex {
                egui::Image::from_texture((t.id(), Vec2::new(cover_w, cover_h)))
                    .fit_to_exact_size(Vec2::new(cover_w, cover_h))
                    .corner_radius(CornerRadius::same(8))
                    .paint_at(ui, r);
            }
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(&title).size(22.0).strong().color(p.text_primary));
                ui.add_space(6.0);
                ui.label(RichText::new(&author).size(14.0).color(p.text_secondary));
                ui.add_space(4.0);
                let meta = [category, word_count, latest]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                if !meta.is_empty() {
                    muted(ui, &p, &meta);
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, &p, "开始阅读").clicked() {
                        action = Action::Nav(Nav::Reader(self.book_id.clone(), String::new()));
                    }
                    if ghost_button(ui, &p, "加入书架").clicked() {
                        let item = json!({
                            "book": { "id": self.book_id, "title": title, "author": author, "cover": cover },
                            "updatedAt": chrono::Utc::now().to_rfc3339(),
                        });
                        crate::store::add_to_bookshelf(item);
                        action = Action::Toast("已加入书架".into());
                    }
                    if ghost_button(ui, &p, "下载到本地").clicked() {
                        action = Action::Download(self.book_id.clone());
                    }
                });
            });
        });
        ui.add_space(16.0);
        if !desc.is_empty() {
            ui.label(RichText::new("简介").size(15.0).strong());
            ui.add_space(6.0);
            ui.label(RichText::new(&desc).size(13.0).color(p.text_secondary));
            ui.add_space(18.0);
        }

        section_title(ui, &p, "目录");
        match chapters {
            Some(Ok(list)) => {
                let items = list.as_array().cloned().unwrap_or_default();
                crate::chapters::register_book(
                    &self.book_id,
                    items.iter().map(|x| str_of(&x["id"])).collect(),
                );
                let count = if self.show_all { items.len() } else { items.len().min(100) };
                crate::gui::common::vscroll("book-toc").max_height(360.0).show(ui, |ui| {
                    for ch in &items[..count] {
                        let name = str_of(&ch["title"]);
                        let cid = str_of(&ch["id"]);
                        if ui.add(Label::new(RichText::new(&name).size(13.0)).sense(Sense::click())).clicked() {
                            action = Action::Nav(Nav::Reader(self.book_id.clone(), cid));
                        }
                        ui.separator();
                    }
                });
                if items.len() > 100 && !self.show_all {
                    if ghost_button(ui, &p, &format!("展开全部 {} 章", items.len())).clicked() {
                        self.show_all = true;
                    }
                }
            }
            Some(Err(e)) => {
                ui.label(RichText::new(format!("目录加载失败：{e}")).color(p.danger));
            }
            None => {
                ui.label(RichText::new("正在加载目录…").color(p.text_secondary));
            }
        }
        action
    }
}

pub struct ReaderPage {
    pub book_id: String,
    pub chapter_id: String,
    chapters: AsyncVal<Value>,
    content: AsyncVal<Value>,
    chapter_cache: Vec<(String, String)>,
    toc_open: bool,
    settings_open: bool,
    bookmarks_open: bool,
    search_open: bool,
    search_query: String,
    search_hits: Vec<(String, String, String)>,
    initialized: bool,
    bottom_handled: String,
    continuous: Vec<(String, String, String)>,
    continuous_start: usize,
    batch: AsyncVal<Value>,
    batch_pending: bool,
    batch_fail: u32,
    book_search: crate::booksearch::BookSearch,
}

impl Default for ReaderPage {
    fn default() -> Self {
        Self {
            book_id: String::new(),
            chapter_id: String::new(),
            chapters: AsyncVal::new(),
            content: AsyncVal::new(),
            chapter_cache: Vec::new(),
            toc_open: false,
            settings_open: false,
            bookmarks_open: false,
            search_open: false,
            search_query: String::new(),
            search_hits: Vec::new(),
            initialized: false,
            bottom_handled: String::new(),
            continuous: Vec::new(),
            continuous_start: 0,
            batch: AsyncVal::new(),
            batch_pending: false,
            batch_fail: 0,
            book_search: crate::booksearch::BookSearch::default(),
        }
    }
}

impl ReaderPage {
    pub fn open(&mut self, book_id: &str, chapter_id: &str) {
        self.book_id = book_id.to_string();
        self.chapter_id = chapter_id.to_string();
        self.chapters.reset();
        self.content.reset();
        self.toc_open = false;
        self.settings_open = false;
        self.bookmarks_open = false;
        self.search_open = false;
        self.search_hits.clear();
        self.bottom_handled.clear();
        self.continuous.clear();
        self.continuous_start = 0;
        self.batch.reset();
        self.batch_pending = false;
        self.batch_fail = 0;
        self.book_search.stop();
        self.initialized = true;
    }

    /// 连续加载下一批章节正文：首次只取 1 章保证秒开，滑到底再取 2 章；离线模式只读本地
    fn request_batch(&mut self, start: usize, count: usize) {
        let ids: Vec<(String, String)> = self.chapter_cache.iter().skip(start).take(count).cloned().collect();
        if ids.is_empty() { return; }
        let api = crate::api();
        let offline_only = crate::settings::get_bool("offlineOnly", false);
        self.batch.reset();
        self.batch_pending = true;
        self.batch.poll(move || async move {
            let mut out = Vec::new();
            for (id, title) in ids {
                let content = if offline_only {
                    crate::offline::read(&id)
                        .map(|d| d.content)
                        .unwrap_or_else(|| "【离线模式】该章节未下载，请到「离线书架」下载离线包后阅读。".into())
                } else if let Some(d) = crate::offline::read(&id) {
                    d.content
                } else {
                    match crate::chapters::get_chapter_fast(api.clone(), &id).await {
                        Ok(d) => d.content,
                        Err(_) => str_of(&crate::webapi::get_chapter_content(&id).await["content"]),
                    }
                };
                out.push(json!({ "id": id, "title": title, "content": content }));
            }
            Ok(json!(out))
        });
    }

    fn load_chapters(&mut self) -> Option<Result<Value, String>> {
        let id = self.book_id.clone();
        let offline_only = crate::settings::get_bool("offlineOnly", false);
        self.chapters.poll(move || async move {
            if offline_only {
                return Ok(crate::offline::catalog(&id).unwrap_or_else(|| json!([])));
            }
            let mut c = crate::webapi::get_chapters(&id).await;
            if c.as_array().map_or(true, |a| a.is_empty()) {
                c = crate::offline::catalog(&id).unwrap_or(c);
            }
            Ok(c)
        })
    }

    fn load_content(&mut self) -> Option<Result<Value, String>> {
        let id = self.chapter_id.clone();
        let api = crate::api();
        let offline_only = crate::settings::get_bool("offlineOnly", false);
        self.content.poll(move || async move {
            if id.is_empty() {
                return Ok(json!({ "content": "", "empty": true }));
            }
            if offline_only {
                return Ok(json!({
                    "content": crate::offline::read(&id).map(|d| d.content).unwrap_or_default(),
                    "partial": false,
                }));
            }
            match crate::chapters::get_chapter_fast(api, &id).await {
                Ok(d) => Ok(json!({ "content": d.content, "partial": false })),
                Err(_) => {
                    let mut web = crate::webapi::get_chapter_content(&id).await;
                    web["partial"] = json!(true);
                    Ok(web)
                }
            }
        })
    }

    fn chapter_ids(&self) -> Vec<String> {
        self.chapter_cache.iter().map(|(id, _)| id.clone()).collect()
    }

    fn do_search(&mut self, ctx: &egui::Context) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.book_search.stop();
            return;
        }
        let max_ch = crate::settings::get_i64("bookSearchMaxChapters", 500).max(1) as usize;
        let chapters = self.chapter_cache.clone();
        let book_id = self.book_id.clone();
        self.book_search.start(book_id, chapters, q, max_ch);
        ctx.request_repaint();
    }

    fn current_title(&self) -> String {
        self.chapter_cache.iter()
            .find(|(id, _)| id == &self.chapter_id)
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| format!("章节 {}", self.chapter_id))
    }

    fn toggle_bookmark(&mut self) {
        let mut list = crate::store::get_bookmarks(&self.book_id);
        let arr = list.as_array_mut().unwrap();
        if let Some(pos) = arr.iter().position(|b| str_of(&b["chapterId"]) == self.chapter_id) {
            arr.remove(pos);
        } else {
            arr.push(json!({
                "chapterId": self.chapter_id,
                "chapterTitle": self.current_title(),
                "createdAt": chrono::Utc::now().to_rfc3339(),
            }));
        }
        crate::store::save_bookmarks(&self.book_id, list);
    }

    fn has_bookmark(&self) -> bool {
        crate::store::get_bookmarks(&self.book_id).as_array()
            .map(|a| a.iter().any(|b| str_of(&b["chapterId"]) == self.chapter_id))
            .unwrap_or(false)
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let reader_theme = crate::settings::get_str("readerTheme");
        let rp = crate::gui::theme::reader_palette(&reader_theme, c.dark);
        let mut font_size = crate::settings::get_i64("fontSize", 19) as f32;
        let line_h = crate::settings::get_str("lineHeight");
        let para_spacing = crate::settings::get_str("paraSpacing");
        let indent = crate::settings::get_bool("indent", true);
        let page_width = crate::settings::get_str("pageWidth");
        let page_mode = crate::settings::get_str("readingMode");
        let font_family = crate::settings::get_str("fontFamily");
        let action = Action::None;
        if self.book_id.is_empty() {
            ui.label("未选择书籍");
            return action;
        }
        let mut settings_changed = json!({});

        // 阅读器工具栏（与原版一致的图标行 + 搜索/Aa/上下章）
        ui.horizontal_wrapped(|ui| {
            ui.set_width(ui.available_width());
            if ui.add_sized([54.0, 30.0], egui::Button::new("目录")).clicked() {
                self.toc_open = !self.toc_open;
                self.settings_open = false;
                self.bookmarks_open = false;
                self.search_open = false;
            }
            let bm = if self.has_bookmark() { "★ 书签" } else { "☆ 书签" };
            if ui.add_sized([74.0, 30.0], egui::Button::new(bm)).clicked() {
                self.toggle_bookmark();
            }
            if ui.add_sized([64.0, 30.0], egui::Button::new("书签夹")).clicked() {
                self.bookmarks_open = !self.bookmarks_open;
                self.toc_open = false;
                self.settings_open = false;
            }
            if ui.add_sized([76.0, 30.0], egui::Button::new("书内搜索")).clicked() {
                self.search_open = !self.search_open;
                self.toc_open = false;
                self.settings_open = false;
            }
            if ui.add_sized([40.0, 30.0], egui::Button::new("Aa")).clicked() {
                self.settings_open = !self.settings_open;
                self.toc_open = false;
                self.bookmarks_open = false;
                self.search_open = false;
            }
            if ui.add_sized([60.0, 30.0], egui::Button::new("上一章")).clicked() {
                let ids = self.chapter_ids();
                if let Some(i) = ids.iter().position(|x| x == &self.chapter_id) {
                    if i > 0 {
                        self.chapter_id = ids[i - 1].clone();
                        self.content.reset();
                    }
                }
            }
            if ui.add_sized([60.0, 30.0], egui::Button::new("下一章")).clicked() {
                let ids = self.chapter_ids();
                if let Some(i) = ids.iter().position(|x| x == &self.chapter_id) {
                    if let Some(next) = ids.get(i + 1) {
                        self.chapter_id = next.clone();
                        self.content.reset();
                    }
                }
            }
            let dark_label = if c.dark { "☀ 浅色" } else { "☾ 深色" };
            if ui.add_sized([68.0, 30.0], egui::Button::new(dark_label)).clicked() {
                let next = if c.dark { "light" } else { "dark" };
                let _ = crate::store::save_appearance(next);
            }
            ui.add(Label::new(RichText::new(self.current_title()).size(12.0).color(p.text_secondary)).truncate());
        });
        ui.separator();
        ui.add_space(6.0);

        // 顶部展开面板（Aa / 目录 / 书签 / 书内搜索）统一可滚动且限高，绝不挤走正文
        // 全部关闭时不渲染容器：auto_shrink 会让空 ScrollArea 仍占满限高，留下一大块空白
        let any_panel = self.toc_open || self.settings_open || self.bookmarks_open || self.search_open;
        let panel_max_h = (ui.available_height() * 0.45).max(160.0);
        if any_panel {
        common::vscroll("reader-panels").max_height(panel_max_h).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // Aa 排版设置面板（照原版上下分组）
        if self.settings_open {
            ui.group(|ui| {
                ui.set_width(ui.available_width() - 4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("翻页 ");
                    for (k, label) in [("scroll", "滚动"), ("paged", "翻页")] {
                        if ui.selectable_label(page_mode == k, label).clicked() {
                            settings_changed["readingMode"] = json!(k);
                        }
                    }
                    ui.add_space(12.0);
                    ui.label("字号 ");
                    if ui.add_sized([32.0, 28.0], egui::Button::new("−")).clicked() {
                        font_size = (font_size - 1.0).max(12.0);
                        settings_changed["fontSize"] = json!(font_size as i64);
                    }
                    ui.label(RichText::new(format!("{}", font_size as i64)).size(14.0));
                    if ui.add_sized([32.0, 28.0], egui::Button::new("+")).clicked() {
                        font_size = (font_size + 1.0).min(36.0);
                        settings_changed["fontSize"] = json!(font_size as i64);
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("行距 ");
                    for (k, label) in [("compact", "紧凑"), ("standard", "标准"), ("loose", "宽松")] {
                        if ui.selectable_label(line_h == k, label).clicked() { settings_changed["lineHeight"] = json!(k); }
                    }
                    ui.add_space(8.0);
                    ui.label("段距 ");
                    for (k, label) in [("compact", "紧凑"), ("standard", "标准"), ("loose", "宽松")] {
                        if ui.selectable_label(para_spacing == k, label).clicked() { settings_changed["paraSpacing"] = json!(k); }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("缩进 ");
                    for (k, label) in [(true, "空两字"), (false, "顶格")] {
                        if ui.selectable_label(indent == k, label).clicked() { settings_changed["indent"] = json!(k); }
                    }
                    ui.add_space(8.0);
                    ui.label("宽度 ");
                    for (k, label) in [("narrow", "窄"), ("medium", "中"), ("wide", "宽"), ("full", "满屏")] {
                        if ui.selectable_label(page_width == k, label).clicked() { settings_changed["pageWidth"] = json!(k); }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("字体 ");
                    for (k, label) in [("serif", "宋体"), ("sans", "黑体"), ("kai", "楷体")] {
                        if ui.selectable_label(font_family == k, label).clicked() { settings_changed["fontFamily"] = json!(k); }
                    }
                });
                ui.add_space(6.0);
                let mut speed = crate::settings::get_f32("scrollSpeed", 1.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("滚动速度 ");
                    for (v, label) in [(0.6, "慢"), (1.0, "标准"), (1.6, "快"), (2.4, "很快")] {
                        if ui.selectable_label((speed - v).abs() < 0.05, label).clicked() {
                            speed = v;
                            settings_changed["scrollSpeed"] = json!(v);
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("主题 ");
                    for (k, label) in [
                        ("system", "跟随应用"), ("ivory", "象牙"), ("paper", "纸张"),
                        ("sepia", "羊皮纸"), ("green", "护眼绿"), ("mist", "雾蓝"),
                        ("night", "夜间"), ("ink", "墨黑"),
                    ] {
                        if ui.selectable_label(reader_theme == k, label).clicked() {
                            settings_changed["readerTheme"] = json!(k);
                        }
                    }
                });
            });
            ui.add_space(8.0);
        }
        if !settings_changed.as_object().map_or(true, |o| o.is_empty()) {
            let _ = crate::settings::patch(settings_changed);
        }

        // 目录抽屉
        if self.toc_open {
            {
                let cache = self.chapter_cache.clone();
                for (idx, (id, title)) in cache.iter().enumerate() {
                    let label = if title.is_empty() { format!("第 {} 章", idx + 1) } else { title.clone() };
                    if ui.selectable_label(id == &self.chapter_id, label).clicked() {
                        self.chapter_id = id.clone();
                        self.content.reset();
                        self.continuous.clear();
                        self.batch_pending = false;
                        self.batch_fail = 0;
                        self.book_search.stop();
                        self.toc_open = false;
                    }
                }
            }
            ui.separator();
        }

        // 书签夹
        if self.bookmarks_open {
            let marks = crate::store::get_bookmarks(&self.book_id);
            ui.group(|ui| {
                ui.set_width(ui.available_width() - 4.0);
                ui.label(RichText::new("书签").size(14.0).strong());
                let empty = marks.as_array().map_or(true, |a| a.is_empty());
                if empty {
                    ui.label(RichText::new("暂无书签，点击上方「☆ 书签」添加").size(12.0).color(p.text_secondary));
                } else {
                    for m in marks.as_array().into_iter().flatten() {
                        let cid = str_of(&m["chapterId"]);
                        let title = str_of(&m["chapterTitle"]);
                        ui.horizontal(|ui| {
                            if ui.add_sized([ui.available_width() - 56.0, 28.0], egui::Button::new(&title)).clicked() {
                                self.chapter_id = cid.clone();
                                self.content.reset();
                                self.continuous.clear();
                                self.batch_pending = false;
                            }
                            if ui.add_sized([48.0, 28.0], egui::Button::new("删除")).clicked() {
                                let mut list = crate::store::get_bookmarks(&self.book_id);
                                if let Some(arr) = list.as_array_mut() {
                                    arr.retain(|x| str_of(&x["chapterId"]) != cid);
                                }
                                crate::store::save_bookmarks(&self.book_id, list);
                            }
                        });
                    }
                }
            });
            ui.add_space(8.0);
        }

        // 书内搜索：后台渐进扫描，一个关键词可命中大量章节，不阻塞阅读
        if self.search_open {
            ui.group(|ui| {
                ui.set_width(ui.available_width() - 4.0);
                ui.horizontal(|ui| {
                    ui.add_sized([300.0, 32.0], egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("输入关键词，搜索全书章节标题与正文（后台逐章扫描）"));
                    if ui.add_sized([64.0, 32.0], egui::Button::new("搜索")).clicked() {
                        self.do_search(ui.ctx());
                    }
                    if ghost_button(ui, &p, "停止").clicked() {
                        self.book_search.stop();
                    }
                });
                let st = self.book_search.snapshot();
                if st.running || st.scanned > 0 {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!(
                        "已扫描 {} / {} 章 · 找到 {} 处命中{}",
                        st.scanned, st.total, st.hits.len(),
                        if st.running { "（后台继续扫描中…）" } else if st.done { "（完成）" } else { "" },
                    )).size(12.0).color(p.text_secondary));
                    if st.total > 0 {
                        ui.add(egui::ProgressBar::new(st.scanned as f32 / st.total as f32)
                            .desired_width(ui.available_width()));
                    }
                }
                if !st.hits.is_empty() {
                    ui.add_space(6.0);
                    {
                        for hit in &st.hits {
                            ui.label(RichText::new(format!("第 {} 章 · {}", hit.index, hit.chapter_title))
                                .size(13.0).strong().color(rp.text));
                            ui.label(RichText::new(&hit.snippet).size(11.0).color(rp.secondary));
                            if ui.small_button("跳转阅读").clicked() {
                                self.chapter_id = hit.chapter_id.clone();
                                self.content.reset();
                                self.continuous.clear();
                                self.batch_pending = false;
                            }
                            ui.separator();
                        }
                    }
                }
            });
            ui.add_space(8.0);
        }
        });
        ui.add_space(4.0);
        }

        // 加载目录
        let ch_res = self.load_chapters();
        if let Some(Ok(list)) = ch_res {
            let items: Vec<(String, String)> = list.as_array()
                .into_iter()
                .flatten()
                .map(|x| (str_of(&x["id"]), str_of(&x["title"])))
                .filter(|(id, _)| !id.is_empty())
                .collect();
            crate::chapters::register_book(&self.book_id, items.iter().map(|(id, _)| id.clone()).collect());
            self.chapter_cache = items;
            if self.chapter_id.is_empty() {
                if let Some((first, _)) = self.chapter_cache.first() {
                    self.chapter_id = first.clone();
                }
            }
        }

        let ids = self.chapter_ids();
        let idx = ids.iter().position(|x| x == &self.chapter_id);
        let (prev_id, next_id) = match idx {
            Some(i) => (ids.get(i.saturating_sub(1)).cloned(), ids.get(i + 1).cloned()),
            None => (None, None),
        };

        let content_rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(content_rect, 0, rp.bg);
        let speed = crate::settings::get_f32("scrollSpeed", 1.0).clamp(0.3, 4.0);
        let page_step = (content_rect.height() * 0.85).max(200.0) / speed;
        let key_down = ui.input(|i| i.key_pressed(egui::Key::PageDown) || i.key_pressed(egui::Key::Space));
        let key_up = ui.input(|i| i.key_pressed(egui::Key::PageUp));
        if key_down {
            ui.input_mut(|i| i.smooth_scroll_delta.y -= page_step);
        } else if key_up {
            ui.input_mut(|i| i.smooth_scroll_delta.y += page_step);
        }
        let max_w = match page_width.as_str() {
            "narrow" => 520.0,
            "medium" => 680.0,
            "wide" => 860.0,
            _ => ui.available_width(),
        };
        let line_extra = match line_h.as_str() { "compact" => 0.25, "loose" => 0.9, _ => 0.55 };
        let para_extra = match para_spacing.as_str() { "compact" => 4.0, "loose" => 18.0, _ => 10.0 };
        let q = self.search_query.trim().to_string();
        let chapter_num = |cid: &str| -> usize {
            ids.iter().position(|x| x == cid).map(|i| i + 1).unwrap_or(1)
        };

        // 绘制一章：大字章节标题 + 正文段落
        let draw_chapter = |ui: &mut Ui,
                            no: usize,
                            title: &str,
                            text: &str,
                            font_size: f32,
                            indent: bool,
                            line_extra: f32,
                            para_extra: f32,
                            q: &str,
                            rp: &crate::gui::theme::ReaderPalette| {
            let heading = if title.is_empty() {
                format!("第 {} 章", no)
            } else {
                format!("第 {} 章  {}", no, title)
            };
            ui.add_space(16.0);
            ui.label(RichText::new(&heading).size((font_size + 6.0).min(30.0)).strong().color(rp.text));
            ui.add_space(18.0);
            if text.is_empty() {
                ui.label(RichText::new("这一章暂无正文").size(font_size).color(rp.secondary));
            } else {
                for para in text.split('\n') {
                    if para.trim().is_empty() { continue; }
                    let prefix = if indent { "　　" } else { "" };
                    let line = format!("{prefix}{para}");
                    if !q.is_empty() && line.to_lowercase().contains(&q.to_lowercase()) {
                        ui.label(RichText::new(&line).size(font_size).background_color(rp.accent_soft).color(rp.text));
                    } else {
                        ui.label(RichText::new(&line).size(font_size).color(rp.text));
                    }
                    ui.add_space(font_size * line_extra + para_extra);
                }
            }
            ui.add_space(28.0);
        };

        if page_mode == "paged" {
            // 翻页模式：单章显示
            let ct_res = self.load_content();
            let out = common::vscroll(("reader-paged", self.chapter_id.clone()))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().min(max_w));
                    match ct_res {
                        Some(Ok(v)) => {
                            if v["partial"].as_bool().unwrap_or(false) {
                                login_gate(ui, &p, "完整正文",
                                    "该章节需要登录番茄账号才能阅读全文，扫码登录即可继续", c.login_open);
                            } else {
                                let title = self.chapter_cache.iter()
                                    .find(|(id, _)| id == &self.chapter_id)
                                    .map(|(_, t)| t.clone()).unwrap_or_default();
                                draw_chapter(ui, chapter_num(&self.chapter_id), &title, &str_of(&v["content"]),
                                    font_size, indent, line_extra, para_extra, &q, &rp);
                                let _ = crate::store::update_bookshelf_item(&self.book_id, json!({
                                    "lastReadChapterId": self.chapter_id,
                                    "updatedAt": chrono::Utc::now().to_rfc3339(),
                                }));
                            }
                        }
                        Some(Err(e)) => {
                            ui.label(RichText::new(format!("正文加载失败：{e}")).size(font_size).color(rp.secondary));
                        }
                        None => {
                            ui.label(RichText::new("正在加载正文…").size(font_size).color(rp.secondary));
                        }
                    }
                });
            let _ = out;
        } else {
            // 滚动模式：多章正文连续拼接，滑到底自动追加下一章
            let start_idx = idx.unwrap_or(0);
            if !self.batch_pending && self.batch_fail < 3
                && (self.continuous_start != start_idx || self.continuous.is_empty())
            {
                self.continuous.clear();
                self.continuous_start = start_idx;
                self.request_batch(start_idx, 1);
            }
            if let Some(res) = self.batch.take_if_ready() {
                self.batch_pending = false;
                let mut got = 0;
                if let Ok(v) = res {
                    for ch in v.as_array().into_iter().flatten() {
                        self.continuous.push((
                            str_of(&ch["id"]), str_of(&ch["title"]), str_of(&ch["content"]),
                        ));
                        got += 1;
                    }
                }
                self.batch_fail = if got == 0 { self.batch_fail + 1 } else { 0 };
            }
            let continuous = self.continuous.clone();
            let out = common::vscroll(("reader-cont", self.continuous_start, self.book_id.clone()))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().min(max_w));
                    ui.add_space(12.0);
                    if continuous.is_empty() {
                        ui.label(RichText::new("正在加载正文…").size(font_size).color(rp.secondary));
                    } else {
                        for (cid, title, text) in &continuous {
                            draw_chapter(ui, chapter_num(cid), title, text,
                                font_size, indent, line_extra, para_extra, &q, &rp);
                        }
                    }
                });
            let at_bottom = out.state.offset.y + out.inner_rect.height()
                >= out.content_size.y - 80.0;
            if at_bottom {
                let next_batch = self.continuous_start + self.continuous.len();
                if !self.batch_pending && next_batch < self.chapter_cache.len() {
                    self.request_batch(next_batch, 2);
                }
                if let Some((cid, _, _)) = self.continuous.last() {
                    let _ = crate::store::update_bookshelf_item(&self.book_id, json!({
                        "lastReadChapterId": cid,
                        "updatedAt": chrono::Utc::now().to_rfc3339(),
                    }));
                }
            }
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if let Some(pid) = prev_id {
                if ui.add_sized([80.0, 32.0], egui::Button::new("上一章")).clicked() {
                    self.chapter_id = pid;
                    self.continuous.clear();
                    self.batch_pending = false;
                    self.batch_fail = 0;
                }
            }
            if let Some(nid) = next_id {
                if ui.add_sized([80.0, 32.0], egui::Button::new("下一章 →")).clicked() {
                    self.chapter_id = nid;
                    self.continuous.clear();
                    self.batch_pending = false;
                    self.batch_fail = 0;
                }
            } else if !self.chapter_cache.is_empty() {
                ui.label(RichText::new("已是最后一章").size(12.0).color(p.text_secondary));
            }
        });
        if let Action::None = action {
            crate::gui::pages::action_from_login(c.login_open)
        } else {
            action
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DramaTab {
    Discover,
    Search,
}

pub struct DramaPage {
    tab: DramaTab,
    rank: AsyncVal<Value>,
    rank_done: bool,
    rank_pending: bool,
    rank_offset: u64,
    rank_session: String,
    rank_items: Vec<Value>,
    rank_has_more: bool,
    category: String,
    discover_fallback: AsyncVal<Value>,
    fallback_tried: bool,
    search_query: String,
    search_results: AsyncVal<Value>,
    drama_items: Vec<Value>,
    drama_offset: u64,
    drama_has_more: bool,
    search_pending: bool,
    // 播放页状态
    series: Option<String>,
    series_data: AsyncVal<Value>,
    video_id: String,
    play_data: AsyncVal<Value>,
    danmaku_data: AsyncVal<Value>,
    quality: String,
    rate: f32,
    volume: f32,
    show_danmaku: bool,
    auto_next: bool,
    auto_next_pending: bool,
    theater: bool,
    fullscreen: bool,
    loaded_source: String,
    danmaku_items: Vec<(f64, String)>,
    initialized_player: bool,
    toast: Option<String>,
}

impl Default for DramaPage {
    fn default() -> Self {
        Self {
            tab: DramaTab::Discover,
            rank: AsyncVal::new(),
            rank_done: false,
            rank_pending: false,
            rank_offset: 0,
            rank_session: String::new(),
            rank_items: Vec::new(),
            rank_has_more: false,
            category: "推荐".into(),
            discover_fallback: AsyncVal::new(),
            fallback_tried: false,
            search_query: String::new(),
            search_results: AsyncVal::new(),
            drama_items: Vec::new(),
            drama_offset: 0,
            drama_has_more: false,
            search_pending: false,
            series: None,
            series_data: AsyncVal::new(),
            video_id: String::new(),
            play_data: AsyncVal::new(),
            danmaku_data: AsyncVal::new(),
            quality: String::new(),
            rate: 1.0,
            volume: 1.0,
            show_danmaku: true,
            auto_next: true,
            auto_next_pending: false,
            theater: false,
            fullscreen: false,
            loaded_source: String::new(),
            danmaku_items: Vec::new(),
            initialized_player: false,
            toast: None,
        }
    }
}

impl DramaPage {
    pub fn open(&mut self, series: &str, video: &str) {
        self.series = (!series.is_empty()).then(|| series.to_string());
        self.video_id = video.to_string();
        self.series_data.reset();
        self.play_data.reset();
        self.danmaku_data.reset();
        self.quality.clear();
        self.loaded_source.clear();
        self.danmaku_items.clear();
        self.theater = false;
        self.toast = None;
    }

    pub fn home(&mut self) {
        self.series = None;
        self.video_id.clear();
        self.series_data.reset();
        self.play_data.reset();
        self.danmaku_data.reset();
        self.loaded_source.clear();
        self.danmaku_items.clear();
        self.theater = false;
        self.toast = None;
    }

    pub fn hide_player(player: &mut crate::gui::media::NativePlayer) {
        player.set_rect(0, 0, 0, 0, false);
        player.pause();
    }

    fn load_rank(&mut self, append: bool) {
        if self.rank_pending || (self.rank_done && !append) { return; }
        self.rank_pending = true;
        let cat = self.category.clone();
        let offset = self.rank_offset;
        let session = self.rank_session.clone();
        let seen: Vec<String> = Vec::new();
        self.rank.reset();
        self.rank.poll(move || async move {
            if cat == "推荐" {
                crate::hongguo::rank("", "", offset, &session, &seen).await
            } else {
                // 分类页直接用短剧搜索接口，避免榜单该分类为空
                crate::hongguo::search(&cat, offset).await
            }
        });
    }

    /// 榜单为空时回退到热门搜索词，保证「发现」不空白
    fn start_discover_fallback(&mut self, keyword: &str) {
        let q = keyword.to_string();
        self.fallback_tried = true;
        self.discover_fallback.reset();
        self.discover_fallback.poll(move || async move {
            crate::hongguo::search(&q, 0).await
        });
    }

    fn consume_discover_fallback(&mut self) {
        if let Some(res) = self.discover_fallback.take_if_ready() {
            if let Ok(v) = res {
                if self.rank_items.is_empty() {
                    self.rank_items = v["items"].as_array().cloned().unwrap_or_default();
                    self.rank_has_more = v["hasMore"].as_bool().unwrap_or(false);
                    self.rank_offset = v["nextOffset"].as_u64().unwrap_or(20);
                }
            }
        }
    }

    fn consume_rank(&mut self) {
        if let Some(res) = self.rank.take_if_ready() {
            self.rank_pending = false;
            self.rank_done = true;
            match res {
                Ok(v) => {
                    if !self.rank_items.is_empty() {
                        // 加载更多：去重追加
                        let mut seen: std::collections::HashSet<String> =
                            self.rank_items.iter().map(|i| first_id(i, &["id", "series_id"])).collect();
                        for item in v["items"].as_array().into_iter().flatten() {
                            let id = first_id(item, &["id", "series_id"]);
                            if !id.is_empty() && seen.insert(id) {
                                self.rank_items.push(item.clone());
                            }
                        }
                    } else {
                        self.rank_items = v["items"].as_array().cloned().unwrap_or_default();
                    }
                    self.rank_has_more = v["hasMore"].as_bool().unwrap_or(false);
                    self.rank_offset = v["nextOffset"].as_u64().unwrap_or(self.rank_offset + 20);
                    self.rank_session = crate::util::str_of(&v["session"]);
                }
                Err(e) => {
                    crate::applog!("短剧发现加载失败：{e}");
                    self.start_discover_fallback("短剧");
                }
            }
        }
    }

    fn submit_search(&mut self, append: bool) {
        let q = self.search_query.clone();
        if q.is_empty() || self.search_pending { return; }
        self.search_pending = true;
        let offset = self.drama_offset;
        self.search_results.reset();
        self.search_results.poll(move || async move {
            Ok(crate::search::dramas(&q, offset).await)
        });
        let _ = append;
    }

    fn consume_search(&mut self, append: bool) {
        if let Some(res) = self.search_results.take_if_ready() {
            self.search_pending = false;
            match res {
                Ok(v) => {
                    if !append { self.drama_items.clear(); }
                    let mut seen: std::collections::HashSet<String> =
                        self.drama_items.iter().map(|i| first_id(i, &["id", "series_id"])).collect();
                    for item in v["items"].as_array().into_iter().flatten() {
                        let id = first_id(item, &["id", "series_id"]);
                        if !id.is_empty() && seen.insert(id) {
                            self.drama_items.push(item.clone());
                        }
                    }
                    self.drama_offset = v["offset"].as_u64().unwrap_or(self.drama_offset + 20);
                    self.drama_has_more = v["hasMore"].as_bool().unwrap_or(false);
                }
                Err(e) => self.toast = Some(format!("短剧搜索失败：{e}")),
            }
        }
    }

    fn render_cards(
        ui: &mut Ui,
        ctx: &egui::Context,
        items: &[Value],
        covers: &mut CoverCache,
        dark: bool,
        on_open: &mut Option<(String, String)>,
    ) {
        let p = palette(dark);
        let avail = (ui.available_width() - 8.0).max(160.0);
        let cols = ((avail + 20.0) / 180.0).floor().max(1.0) as usize;
        let card_w = (avail - 20.0 * (cols - 1) as f32) / cols as f32;
        let cover_h = card_w * 4.0 / 3.0;
        let covers: &mut CoverCache = &mut *covers;
        for row in items.chunks(cols) {
            let base = ui.cursor().min;
            for (i, d) in row.iter().enumerate() {
                let cell = Rect::from_min_size(
                    egui::pos2(base.x + i as f32 * (card_w + 20.0), base.y),
                    Vec2::new(card_w, cover_h + 62.0),
                );
                let mut cui = ui.new_child(
                    egui::UiBuilder::new().max_rect(cell).layout(Layout::top_down(Align::Min)),
                );
                cui.set_width(card_w);
                let sid = first_id(d, &["id", "series_id"]);
                let vid = first_id(d, &["firstVideoId", "vid"]);
                let title = str_of(&d["title"]);
                let cover = str_of(&d["cover"]);
                let sub = [
                    fmt_count(&d["episodeCount"]),
                    str_of(&d["score"]),
                ].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                let tex = covers.get(ctx, &cover);
                let r = cui.allocate_response(Vec2::new(card_w, cover_h), Sense::click());
                cui.painter().rect_filled(r.rect, CornerRadius::same(8), p.bg_card);
                if let Some(t) = tex {
                    egui::Image::from_texture((t.id(), Vec2::new(card_w, cover_h)))
                        .fit_to_exact_size(Vec2::new(card_w, cover_h))
                        .corner_radius(CornerRadius::same(8))
                        .paint_at(&cui, r.rect);
                }
                if r.clicked() && !sid.is_empty() {
                    *on_open = Some((sid.clone(), vid.clone()));
                }
                cui.add_space(8.0);
                cui.add(Label::new(RichText::new(&title).size(14.0).color(p.text_primary)).truncate());
                if !sub.is_empty() {
                    cui.add(Label::new(RichText::new(&sub).size(11.0).color(p.text_secondary)).truncate());
                }
            }
            ui.allocate_space(Vec2::new(avail, cover_h + 84.0));
        }
    }

    fn load_series(&mut self) -> Option<Result<Value, String>> {
        let sid = match &self.series { Some(s) => s.clone(), None => return None };
        self.series_data.poll(move || async move { crate::hongguo::series(&sid).await })
    }

    fn load_play(&mut self) -> Option<Result<Value, String>> {
        let vid = self.video_id.clone();
        if vid.is_empty() { return None; }
        self.play_data.poll(move || async move { crate::hongguo::play(&vid).await })
    }

    fn load_danmaku(&mut self) {
        let (sid, vid) = match (&self.series, &self.video_id) {
            (Some(s), v) if !v.is_empty() => (s.clone(), v.clone()),
            _ => return,
        };
        if let Some(res) = self.danmaku_data.poll(move || async move {
            crate::hongguo::danmaku(&sid, &vid, 0, 60_000, "").await
        }) {
            if let Ok(v) = res {
                let mut items = Vec::new();
                for d in v["items"].as_array().into_iter().flatten() {
                    let t = d["time"].as_f64().or_else(|| d["timeMs"].as_f64().map(|x| x / 1000.0)).unwrap_or(0.0);
                    let text = str_of(&d["text"]);
                    if !text.is_empty() { items.push((t, text)); }
                }
                self.danmaku_items = items;
            }
        }
    }

    fn show_home(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        // 首页隐藏视频子窗口，避免遮挡
        if let Some(player) = c.media.as_deref_mut() {
            player.set_rect(0, 0, 0, 0, false);
            player.pause();
        }
        page_title(ui, &p, "短剧");
        if crate::settings::get_bool("offlineOnly", false) {
            ui.label(RichText::new("当前处于仅离线模式，短剧需要联网，请到「离线书架」关闭仅离线模式。")
                .size(12.0).color(p.accent));
            ui.add_space(8.0);
        }
        let mut tab = match self.tab {
            DramaTab::Discover => "发现",
            DramaTab::Search => "搜索",
        }.to_string();
        if crate::gui::common::underline_tabs(
            ui, &p, &[("发现", "发现"), ("搜索", "搜索")], &mut tab,
        ) {
            self.tab = if tab == "搜索" { DramaTab::Search } else { DramaTab::Discover };
        }
        ui.add_space(10.0);

        let mut on_open = None;
        match self.tab {
            DramaTab::Discover => {
                let cats = ["推荐", "重生", "逆袭", "甜宠", "都市", "古装", "悬疑", "年代"];
                ui.horizontal_wrapped(|ui| {
                    for cat in cats {
                        if ui.selectable_label(self.category == cat, cat).clicked() {
                            self.category = cat.to_string();
                            self.rank_items.clear();
                            self.rank_done = false;
                            self.rank_offset = 0;
                            self.rank_session.clear();
                            self.rank_has_more = false;
                            self.fallback_tried = false;
                            self.rank_pending = false;
                            self.rank.reset();
                        }
                    }
                });
                ui.add_space(8.0);
                if self.rank_items.is_empty() && !self.rank_done && !self.rank_pending {
                    self.load_rank(false);
                }
                self.consume_rank();
                self.consume_discover_fallback();
                if self.rank_done && self.rank_items.is_empty() && !self.category.is_empty() && self.category != "推荐" {
                    self.start_discover_fallback(&self.category.clone());
                }
                if self.rank_done && self.rank_items.is_empty() && self.category == "推荐" && !self.fallback_tried {
                    self.start_discover_fallback("短剧");
                }
                let ctx = ui.ctx().clone();
                Self::render_cards(ui, &ctx, &self.rank_items, c.covers, c.dark, &mut on_open);
                if self.rank_has_more {
                    ui.add_space(10.0);
                    if primary_button(ui, &p, "加载更多短剧").clicked() {
                        self.load_rank(true);
                    }
                }
            }
            DramaTab::Search => {
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 100.0;
                    ui.add_sized([w.max(140.0), 38.0], egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("搜索短剧名称"));
                    if primary_button(ui, &p, "搜索").clicked() {
                        self.drama_offset = 0;
                        self.drama_has_more = false;
                        self.submit_search(false);
                    }
                });
                ui.add_space(12.0);
                self.consume_search(false);
                let ctx = ui.ctx().clone();
                Self::render_cards(ui, &ctx, &self.drama_items, c.covers, c.dark, &mut on_open);
                if self.drama_has_more {
                    ui.add_space(10.0);
                    if primary_button(ui, &p, "加载更多").clicked() {
                        self.submit_search(true);
                    }
                } else if self.drama_items.is_empty() && !self.search_query.is_empty() {
                    muted(ui, &p, "没有找到相关短剧");
                }
            }
        }
        if let Some((sid, vid)) = on_open {
            action = Action::Nav(Nav::Drama(sid, vid));
        }
        if let Some(msg) = &self.toast {
            ui.add_space(8.0);
            ui.label(RichText::new(msg).size(12.0).color(p.danger));
        }
        action
    }

    /// 滑到底部自动加载下一批
    pub fn auto_more(&mut self) {
        if self.series.is_some() { return; }
        match self.tab {
            DramaTab::Discover => {
                if self.rank_has_more && !self.rank_pending {
                    self.load_rank(true);
                }
            }
            DramaTab::Search => {
                if self.drama_has_more && !self.search_query.is_empty() && !self.search_pending {
                    self.submit_search(true);
                }
            }
        }
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        if self.series.is_none() {
            return self.show_home(c);
        }
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        self.fullscreen = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
        let series_res = self.load_series();
        let play_res = self.load_play();

        ui.horizontal(|ui| {
            ui.label(RichText::new("短剧").size(20.0).strong().color(p.text_primary));
            ui.add_space(12.0);
            if ghost_button(ui, &p, "← 返回短剧列表").clicked() {
                action = Action::Nav(Nav::DramaHome);
            }
        });
        ui.add_space(8.0);

        if let Some(Err(ref e)) = series_res {
            ui.label(RichText::new(format!("剧集加载失败：{e}")).color(p.danger));
        }
        let episodes = if let Some(Ok(ref v)) = series_res {
            ui.label(RichText::new(str_of(&v["title"])).size(16.0).strong());
            ui.add_space(8.0);
            v["episodes"].as_array().cloned().unwrap_or_default()
        } else {
            Vec::new()
        };

        let mut streams = Vec::new();
        if let Some(Ok(ref v)) = play_res {
            streams = v["streams"].as_array().cloned().unwrap_or_default();
            if self.quality.is_empty() {
                self.quality = str_of(&streams[0]["definition"]);
            }
            let src = streams.iter()
                .find(|s| str_of(&s["definition"]) == self.quality)
                .or_else(|| streams.first())
                .map(|s| str_of(&s["src"]))
                .unwrap_or_default();
            if play_res.is_some() {
                self.auto_next_pending = false;
            }
            if !src.is_empty() && src != self.loaded_source {
                self.loaded_source = src.clone();
                if let Some(player) = c.media.as_deref_mut() {
                    self.initialized_player = true;
                    player.load(&src);
                    if !player.last_error.is_empty() {
                        self.toast = Some(player.last_error.clone());
                    }
                    player.set_rate(self.rate as f64);
                    player.set_volume(self.volume as f64);
                }
                self.load_danmaku();
            }
        } else if let Some(Err(ref e)) = play_res {
            ui.label(RichText::new(format!("播放源加载失败：{e}")).color(p.danger));
        }

        // 原生视频画面区域（剧场模式放大 / 全屏）
        let avail_w = ui.available_width();
        let video_h = if self.theater || self.fullscreen {
            (avail_w * 0.5625).max(360.0)
        } else {
            (avail_w * 0.5625).min(460.0).max(180.0)
        };
        let video_rect = ui.allocate_response(Vec2::new(avail_w, video_h), Sense::hover()).rect;
        ui.painter().rect_filled(video_rect, CornerRadius::same(8), egui::Color32::from_gray(18));

        if let Some(player) = c.media.as_deref_mut() {
            let ppp = ui.ctx().pixels_per_point();
            let x = (video_rect.min.x * ppp) as i32;
            let y = (video_rect.min.y * ppp) as i32;
            let w = (video_rect.width() * ppp) as i32;
            let h = (video_rect.height() * ppp) as i32;
            player.set_rect(x, y, w, h, true);

            if player.ended() && self.auto_next && !self.auto_next_pending {
                let idx = episodes.iter().position(|e| str_of(&e["videoId"]) == self.video_id);
                if let Some(next) = idx.and_then(|i| episodes.get(i + 1)) {
                    self.video_id = str_of(&next["videoId"]);
                    self.loaded_source.clear();
                    self.auto_next_pending = true;
                    self.play_data.reset();
                }
            }
            if !player.last_error.is_empty() {
                self.toast = Some(player.last_error.clone());
            }
            if self.show_danmaku && !self.danmaku_items.is_empty() {
                let t = player.current_time();
                let mut lane = 0usize;
                for (tm, text) in &self.danmaku_items {
                    if *tm <= t && t - *tm < 8.0 {
                        let progress = ((t - *tm) / 8.0) as f32;
                        let tx = video_rect.right() - progress * (video_rect.width() + 260.0);
                        let ty = video_rect.top() + 18.0 + (lane % 6) as f32 * 26.0;
                        if tx + 120.0 > video_rect.left() {
                            ui.painter().text(
                                egui::pos2(tx, ty),
                                egui::Align2::LEFT_TOP,
                                text,
                                egui::FontId::proportional(15.0),
                                egui::Color32::from_rgb(255, 255, 255),
                            );
                            lane += 1;
                        }
                    }
                }
            }
        }
        if let Some(msg) = &self.toast {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("播放提示：{msg}")).size(12.0).color(p.danger));
        }

        // 播放控制条
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if let Some(player) = c.media.as_deref_mut() {
                let label = if player.paused() { "▶ 播放" } else { "⏸ 暂停" };
                if ghost_button(ui, &p, label).clicked() {
                    let paused = player.paused();
                    player.set_paused(paused);
                }
                let dur = player.duration();
                let cur = player.current_time();
                let mut pos = cur as f32;
                if dur > 0.0 {
                    if ui.add(Slider::new(&mut pos, 0.0..=dur as f32).show_value(false)).changed() {
                        player.seek(pos as f64);
                    }
                    ui.label(format!("{:.0}s / {:.0}s", cur, dur));
                }
                ui.add_space(8.0);
                ui.label("音量");
                ui.add_sized([70.0, 18.0], Slider::new(&mut self.volume, 0.0..=1.0).show_value(false));
                player.set_volume(self.volume as f64);
            }
            ui.add_space(8.0);
            if ghost_button(ui, &p, if self.theater { "还原画面" } else { "放大画面" }).clicked() {
                self.theater = !self.theater;
            }
            if ghost_button(ui, &p, if self.fullscreen { "退出全屏" } else { "全屏" }).clicked() {
                self.fullscreen = !self.fullscreen;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
        });
        ui.horizontal(|ui| {
            ui.label("倍速");
            for r in [0.75, 1.0, 1.25, 1.5, 2.0] {
                if ui.selectable_label((self.rate - r).abs() < 0.01, format!("{r}x")).clicked() {
                    self.rate = r;
                    if let Some(player) = c.media.as_deref_mut() {
                        player.set_rate(r as f64);
                    }
                }
            }
            ui.checkbox(&mut self.show_danmaku, "弹幕");
            ui.checkbox(&mut self.auto_next, "连播");
            if !streams.is_empty() {
                ui.label("清晰度");
                for s in &streams {
                    let q = str_of(&s["definition"]);
                    if ui.selectable_label(self.quality == q, &q).clicked() {
                        self.quality = q;
                        self.loaded_source.clear();
                        self.play_data.reset();
                    }
                }
            }
        });

        // 选集
        if !episodes.is_empty() {
            ui.add_space(14.0);
            section_title(ui, &p, "选集");
            crate::gui::common::vscroll("drama-hits").max_height(260.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (i, e) in episodes.iter().enumerate() {
                        let vid = str_of(&e["videoId"]);
                        if ghost_button(ui, &p, &format!("{}", i + 1)).clicked() {
                            self.video_id = vid;
                            self.loaded_source.clear();
                            self.play_data.reset();
                        }
                    }
                });
            });
        }
        action
    }
}
