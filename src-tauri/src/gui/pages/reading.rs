//! 书籍详情、阅读器、短剧原生播放三个页面

use egui::{Align, CornerRadius, Label, Layout, RichText, Sense, Slider, Vec2};
use serde_json::{json, Value};

use crate::gui::common::{ghost_button, login_gate, muted, page_title, primary_button, section_title, AsyncVal};
use crate::gui::pages::{books_of, first_id, Action, Ctx};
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
        self.chapters.poll(move || async move {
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
                        action = Action::Nav(Nav::Downloads);
                    }
                });
            });
        });
        ui.add_space(16.0);
        if !desc.is_empty() {
            ui.label(RichText::new("简介").size(15.0).strong());
            ui.add_space(6.0);
            ui.label(RichText::new(&desc).size(13.0).color(p.text_secondary).wrap_mode(
                egui::TextWrapMode::Wrap,
            ));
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
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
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
    initialized: bool,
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
            initialized: false,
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
        self.initialized = true;
    }

    fn load_chapters(&mut self) -> Option<Result<Value, String>> {
        let id = self.book_id.clone();
        self.chapters.poll(move || async move {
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
        self.content.poll(move || async move {
            if id.is_empty() {
                return Ok(json!({ "content": "", "empty": true }));
            }
            match crate::chapters::get_chapter(api, &id, false).await {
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

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        if self.book_id.is_empty() {
            ui.label("未选择书籍");
            return action;
        }
        let mut font_size = crate::settings::get_i64("fontSize", 19) as f32;

        ui.horizontal(|ui| {
            if ghost_button(ui, &p, "← 返回详情").clicked() {
                action = Action::Nav(Nav::Book(self.book_id.clone()));
            }
            ui.label(RichText::new(&self.chapter_id).size(12.0).color(p.text_secondary).truncate());
            if ghost_button(ui, &p, "目录").clicked() { self.toc_open = !self.toc_open; }
            if ui.small_button("A-").clicked() {
                font_size = (font_size - 2.0).max(12.0);
                let _ = crate::settings::patch(json!({ "fontSize": font_size as i64 }));
            }
            if ui.small_button("A+").clicked() {
                font_size = (font_size + 2.0).min(36.0);
                let _ = crate::settings::patch(json!({ "fontSize": font_size as i64 }));
            }
        });
        ui.separator();
        ui.add_space(10.0);

        let ch_res = self.load_chapters();
        let ct_res = self.load_content();
        if let Some(Ok(list)) = ch_res {
            let items: Vec<(String, String)> = list.as_array()
                .into_iter()
                .flatten()
                .map(|x| (str_of(&x["id"]), str_of(&x["title"])))
                .filter(|(id, _)| !id.is_empty())
                .collect();
            crate::chapters::register_book(
                &self.book_id,
                items.iter().map(|(id, _)| id.clone()).collect(),
            );
            self.chapter_cache = items;
            if self.chapter_id.is_empty() {
                if let Some((first, _)) = self.chapter_cache.first() {
                    self.chapter_id = first.clone();
                    self.content.reset();
                }
            }
        }

        if self.toc_open {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                let cache = self.chapter_cache.clone();
                for (idx, (id, title)) in cache.iter().enumerate() {
                    let label = if title.is_empty() { format!("第 {} 章", idx + 1) } else { title.clone() };
                    if ui.selectable_label(id == &self.chapter_id, label).clicked() {
                        self.chapter_id = id.clone();
                        self.content.reset();
                        self.toc_open = false;
                    }
                }
            });
        }

        let ids = self.chapter_ids();
        let idx = ids.iter().position(|x| x == &self.chapter_id);
        let (prev_id, next_id) = match idx {
            Some(i) => (ids.get(i.saturating_sub(1)).cloned(), ids.get(i + 1).cloned()),
            None => (None, None),
        };

        if let Some(res) = ct_res {
            match res {
                Ok(v) => {
                    if v["partial"].as_bool().unwrap_or(false) {
                        login_gate(
                            ui,
                            &p,
                            "完整正文",
                            "该章节需要登录番茄账号才能阅读全文，扫码登录即可继续",
                            c.login_open,
                        );
                        return crate::gui::pages::action_from_login(c.login_open);
                    }
                    let text = str_of(&v["content"]);
                    if text.is_empty() {
                        ui.label(RichText::new("这一章暂无正文").color(p.text_secondary));
                    } else {
                        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                            ui.set_width(ui.available_width().min(760.0));
                            ui.add_space(12.0);
                            for para in text.split('\n') {
                                if para.trim().is_empty() { continue; }
                                ui.label(RichText::new(para).size(font_size).color(p.text_primary));
                                ui.add_space(font_size * 0.45);
                            }
                            ui.add_space(30.0);
                        });
                    }
                    // 记录阅读进度
                    let _ = crate::store::update_bookshelf_item(
                        &self.book_id,
                        json!({
                            "lastReadChapterId": self.chapter_id,
                            "updatedAt": chrono::Utc::now().to_rfc3339(),
                        }),
                    );
                }
                Err(e) => {
                    ui.label(RichText::new(format!("正文加载失败：{e}")).color(p.danger));
                }
            }
        } else {
            ui.label(RichText::new("正在加载正文…").color(p.text_secondary));
        }

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if let Some(pid) = prev_id {
                if ghost_button(ui, &p, "上一章").clicked() {
                    self.chapter_id = pid;
                    self.content.reset();
                }
            }
            if let Some(nid) = next_id {
                if primary_button(ui, &p, "下一章").clicked() {
                    self.chapter_id = nid;
                    self.content.reset();
                }
            }
        });
        if let Action::None = action {
            crate::gui::pages::action_from_login(c.login_open)
        } else {
            action
        }
    }
}

pub struct DramaPage {
    rank: AsyncVal<Value>,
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
    loaded_source: String,
    danmaku_items: Vec<(f64, String)>,
    initialized_player: bool,
    toast: Option<String>,
}

impl Default for DramaPage {
    fn default() -> Self {
        Self {
            rank: AsyncVal::new(),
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
        self.loaded_source.clear();
        self.danmaku_items.clear();
    }

    pub fn home(&mut self) {
        self.series = None;
        self.video_id.clear();
        self.series_data.reset();
        self.play_data.reset();
        self.danmaku_data.reset();
        self.loaded_source.clear();
        self.danmaku_items.clear();
    }

    pub fn hide_player(player: &mut crate::gui::media::NativePlayer) {
        player.set_rect(0, 0, 0, 0, false);
        player.pause();
    }

    fn load_rank(&mut self) -> Option<Result<Value, String>> {
        self.rank.poll(|| async move {
            crate::hongguo::rank("", "", 0, "", &[]).await
        })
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
                    if !text.is_empty() {
                        items.push((t, text));
                    }
                }
                self.danmaku_items = items;
            }
        }
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        page_title(ui, &p, "短剧");

        let rank_res = self.load_rank();
        if let Some(Ok(v)) = rank_res {
            let items = v["items"].as_array().cloned().unwrap_or_default();
            if self.series.is_none() && !items.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for item in items.iter().take(12) {
                        let title = str_of(&item["title"]);
                        let sid = first_id(item, &["id", "series_id"]);
                        let vid = first_id(item, &["firstVideoId", "vid"]);
                        if ghost_button(ui, &p, &title).clicked() {
                            self.open(&sid, &vid);
                        }
                    }
                });
                ui.add_space(14.0);
            }
        }

        let series_res = self.load_series();
        let play_res = self.load_play();

        if let Some(Err(e)) = series_res {
            ui.label(RichText::new(format!("剧集加载失败：{e}")).color(p.danger));
        }
        let episodes = if let Some(Ok(v)) = series_res {
            ui.label(RichText::new(str_of(&v["title"])).size(16.0).strong());
            ui.add_space(8.0);
            v["episodes"].as_array().cloned().unwrap_or_default()
        } else {
            Vec::new()
        };

        let mut streams = Vec::new();
        if let Some(Ok(v)) = play_res {
            streams = v["streams"].as_array().cloned().unwrap_or_default();
            if self.quality.is_empty() {
                self.quality = str_of(&streams[0]["definition"]);
            }
            let src = streams.iter()
                .find(|s| str_of(&s["definition"]) == self.quality)
                .or_else(|| streams.first())
                .and_then(|s| Some(str_of(&s["src"])))
                .unwrap_or_default();
            if !src.is_empty() && src != self.loaded_source {
                self.loaded_source = src.clone();
                if let Some(player) = c.media.as_deref_mut() {
                    if !self.initialized_player {
                        if !player.last_error.is_empty() {
                            self.toast = Some(player.last_error.clone());
                        }
                        self.initialized_player = true;
                    }
                    player.load(&src);
                    player.set_rate(self.rate as f64);
                    player.set_volume(self.volume as f64);
                }
                self.load_danmaku();
            }
        } else if let Some(Err(e)) = play_res {
            ui.label(RichText::new(format!("播放源加载失败：{e}")).color(p.danger));
        }

        // 原生视频画面区域（子 HWND 覆盖在此矩形上）
        let avail_w = ui.available_width();
        let video_h = (avail_w * 0.5625).min(460.0).max(180.0);
        let video_rect = ui.allocate_response(Vec2::new(avail_w, video_h), Sense::hover()).rect;
        ui.painter().rect_filled(video_rect, CornerRadius::same(8), egui::Color32::from_gray(18));

        if let Some(player) = c.media.as_deref_mut() {
            let ppp = ui.ctx().pixels_per_point();
            let x = (video_rect.min.x * ppp) as i32;
            let y = (video_rect.min.y * ppp) as i32;
            let w = (video_rect.width() * ppp) as i32;
            let h = (video_rect.height() * ppp) as i32;
            player.set_rect(x, y, w, h, true);

            if player.ended() && self.auto_next {
                let idx = episodes.iter().position(|e| str_of(&e["videoId"]) == self.video_id);
                if let Some(next) = idx.and_then(|i| episodes.get(i + 1)) {
                    self.video_id = str_of(&next["videoId"]);
                    self.loaded_source.clear();
                    self.play_data.reset();
                }
            }
            if !player.last_error.is_empty() {
                self.toast = Some(player.last_error.clone());
            }
            // 弹幕层
            if self.show_danmaku && !self.danmaku_items.is_empty() {
                let t = player.current_time();
                let mut lane = 0usize;
                for (tm, text) in &self.danmaku_items {
                    if *tm <= t && t - *tm < 8.0 {
                        let progress = (t - *tm) / 8.0;
                        let tx = video_rect.right() - progress * (video_rect.width() + 260.0);
                        let ty = video_rect.top() + 18.0 + (lane % 6) as f32 * 26.0;
                        if tx + 120.0 > video_rect.left() {
                            ui.painter().text(
                                egui::pos2(tx, ty),
                                Align::LEFT_TOP,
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
            ui.label(RichText::new(msg).size(12.0).color(p.danger));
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
                ui.add(Slider::new(&mut self.volume, 0.0..=1.0).show_value(false).desired_width(70.0));
                player.set_volume(self.volume as f64);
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
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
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
