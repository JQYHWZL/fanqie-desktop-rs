//! 发现（榜单 / 频道）、书架、搜索三个主页面

use egui::{Label, RichText, Ui, Vec2};
use serde_json::{json, Value};

use crate::gui::common::{book_grid, ghost_button, login_gate, muted, page_title, primary_button, underline_tabs, AsyncVal, CoverCache};
use crate::gui::pages::{books_of, first_id, Action, Ctx};
use crate::gui::theme::palette;
use crate::gui::Nav;
use crate::util::str_of;

const CHANNELS: &[(i64, &str)] = &[
    (11, "经典"),
    (12, "知识"),
    (5, "听书"),
    (9, "漫画"),
    (3, "新上架"),
    (-1, "发现好书"),
];

pub struct HomePage {
    pub board: String,
    pub channel: Option<i64>,
    channel_sel: String,
    board_data: AsyncVal<Value>,
    channel_data: AsyncVal<Value>,
}

impl Default for HomePage {
    fn default() -> Self {
        Self {
            board: "recommend".into(),
            channel: None,
            channel_sel: "榜单".into(),
            board_data: AsyncVal::new(),
            channel_data: AsyncVal::new(),
        }
    }
}

impl HomePage {
    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;

        // 频道条（与原版一致的暖调下划线 tab）
        let channel_tabs: Vec<(String, String)> = std::iter::once(("榜单".to_string(), "榜单".to_string()))
            .chain(CHANNELS.iter().map(|(t, n)| (t.to_string(), n.to_string())))
            .collect();
        let refs: Vec<(&str, &str)> = channel_tabs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        if underline_tabs(ui, &p, &refs, &mut self.channel_sel) {
            if self.channel_sel == "榜单" {
                self.channel = None;
            } else {
                self.channel = self.channel_sel.parse::<i64>().ok();
                self.channel_data.reset();
            }
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(8.0);

        if let Some(tab) = self.channel {
            let name = CHANNELS.iter().find(|(t, _)| *t == tab).map(|(_, n)| *n).unwrap_or("频道");
            let api = crate::api();
            if let Some(res) = self.channel_data.poll(move || {
                let a = api.clone();
                async move { crate::rank::get_channel_gated(a.as_ref(), tab, name).await }
            }) {
                match res {
                    Ok(v) => {
                        if v["requiresLogin"].as_bool().unwrap_or(false) {
                            let reason = str_of(&v["reason"]);
                            login_gate(
                                ui,
                                &p,
                                name,
                                if reason.is_empty() { "该频道需要登录番茄账号后才能查看" } else { &reason },
                                c.login_open,
                            );
                            return crate::gui::pages::action_from_login(c.login_open);
                        }
                        let sections = v["sections"].as_array().cloned().unwrap_or_default();
                        if sections.is_empty() {
                            let empty = books_of(&v).is_empty();
                            let gate = crate::gate::empty_or_login(name, empty, Some(&v));
                            if let crate::gate::Gate::LoginRequired { reason, .. } = gate {
                                login_gate(ui, &p, name, &reason, c.login_open);
                                return crate::gui::pages::action_from_login(c.login_open);
                            }
                            ui.label(RichText::new("暂无内容，请稍后再试").color(p.text_secondary));
                        } else {
                            for sec in &sections {
                                let title = str_of(&sec["title"]);
                                if !title.is_empty() {
                                    crate::gui::common::section_title(ui, &p, &title);
                                }
                                let books = books_of(sec);
                                let mut on_open = None;
                                let mut on_download = None;
                                let ctx = ui.ctx().clone();
                                book_grid(ui, &ctx, &books, c.covers, c.dark, &mut on_open, &mut on_download);
                                if let Some(id) = on_open { action = Action::Nav(Nav::Book(id)); }
                                if let Some(id) = on_download {
                    action = Action::Download(id);
                }
                                ui.add_space(16.0);
                            }
                        }
                    }
                    Err(e) => {
                        let gate = crate::gate::classify_error(name, &e);
                        if let crate::gate::Gate::LoginRequired { reason, .. } = gate {
                            login_gate(ui, &p, name, &reason, c.login_open);
                            return crate::gui::pages::action_from_login(c.login_open);
                        }
                        ui.label(RichText::new(format!("加载失败：{e}")).color(p.danger));
                    }
                }
                return action;
            }
            ui.label(RichText::new(format!("正在加载「{name}」…")).color(p.text_secondary));
            return action;
        }

        // 榜单 tab
        let boards = crate::rank::get_rank_boards();
        let board_tabs: Vec<(String, String)> = boards
            .as_array()
            .into_iter()
            .flatten()
            .map(|b| (str_of(&b["id"]), str_of(&b["name"])))
            .collect();
        let refs: Vec<(&str, &str)> = board_tabs.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        if underline_tabs(ui, &p, &refs, &mut self.board) {
            self.board_data.reset();
        }
        ui.add_space(8.0);

        let board = self.board.clone();
        if let Some(v) = self.board_data.poll(move || async move {
            Ok(crate::rank::get_rank_board(&board).await)
        }) {
            let v = v.unwrap_or_else(|e| json!({ "error": e }));
            let desc = str_of(&v["desc"]);
            if !desc.is_empty() {
                muted(ui, &p, &desc);
                ui.add_space(8.0);
            }
            let books = books_of(&v);
            if books.is_empty() {
                let gate = crate::gate::empty_or_login("榜单", true, Some(&v));
                if let crate::gate::Gate::LoginRequired { reason, .. } = gate {
                    login_gate(ui, &p, "榜单", &reason, c.login_open);
                    return crate::gui::pages::action_from_login(c.login_open);
                }
                ui.label(RichText::new("暂无榜单数据").color(p.text_secondary));
            } else {
                let mut on_open = None;
                let mut on_download = None;
                let ctx = ui.ctx().clone();
                book_grid(ui, &ctx, &books, c.covers, c.dark, &mut on_open, &mut on_download);
                if let Some(id) = on_open { action = Action::Nav(Nav::Book(id)); }
                if let Some(id) = on_download {
                    action = Action::Download(id);
                }
            }
            return action;
        }
        ui.label(RichText::new("正在加载榜单…").color(p.text_secondary));
        action
    }
}

pub struct ShelfPage {
    cloud: AsyncVal<Value>,
    syncing: bool,
}

impl Default for ShelfPage {
    fn default() -> Self {
        Self { cloud: AsyncVal::new(), syncing: false }
    }
}

impl ShelfPage {
    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        // 标题与操作按钮平列在同一行
        ui.horizontal(|ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("书架").size(20.0).strong().color(p.text_primary));
            ui.add_space(16.0);
            if self.syncing {
                ui.label(RichText::new("同步中…").color(p.text_secondary));
            } else if ghost_button(ui, &p, "同步云书架").clicked() {
                self.syncing = true;
                self.cloud.reset();
            }
            // 只在用户主动点击「同步云书架」后才请求，避免启动时误弹登录窗
            if self.syncing {
                if let Some(res) = self.cloud.poll(|| async move { crate::account::get_cloud_shelf().await }) {
                    self.syncing = false;
                    match res {
                        Ok(list) => {
                            let mut n = 0;
                            for item in list.as_array().into_iter().flatten() {
                                let id = str_of(&item["book"]["id"]);
                                if !id.is_empty() {
                                    let _ = crate::store::add_to_bookshelf(item.clone());
                                    n += 1;
                                }
                            }
                            action = Action::Toast(format!("已同步 {n} 本云书架书籍"));
                        }
                        Err(e) => {
                            let gate = crate::gate::classify_error("云书架", &e);
                            if let crate::gate::Gate::LoginRequired { .. } = gate {
                                *c.login_open = true;
                            } else {
                                action = Action::Toast(format!("同步失败：{e}"));
                            }
                        }
                    }
                }
            }
        });
        ui.add_space(16.0);

        let shelf = crate::store::get_bookshelf();
        let items = shelf.as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            ui.label(RichText::new("书架还是空的，去「发现」或「搜索」找本书吧").color(p.text_secondary));
            return action;
        }

        let avail = (ui.available_width() - 8.0).max(160.0);
        let cols = ((avail + 20.0) / 180.0).floor().max(1.0) as usize;
        let card_w = (avail - 20.0 * (cols - 1) as f32) / cols as f32;
        let cover_h = card_w * 4.0 / 3.0;
        let covers: &mut CoverCache = &mut *c.covers;
        for row in items.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                for item in row {
                    let book = &item["book"];
                    let id = str_of(&book["id"]);
                    let title = str_of(&book["title"]);
                    let author = str_of(&book["author"]);
                    let cover = str_of(&book["cover"]);
                    let last = str_of(&item["lastReadChapterTitle"]);
                    let progress = item["progress"].as_f64().unwrap_or(0.0);
                    let tex = covers.get(ui.ctx(), &cover);
                    ui.allocate_ui_with_layout(
                        Vec2::new(card_w, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(card_w);
                            let r = ui.allocate_response(Vec2::new(card_w, cover_h), egui::Sense::click());
                            ui.painter().rect_filled(r.rect, egui::CornerRadius::same(8), p.bg_card);
                            if let Some(t) = tex {
                                egui::Image::from_texture((t.id(), Vec2::new(card_w, cover_h)))
                                    .fit_to_exact_size(Vec2::new(card_w, cover_h))
                                    .corner_radius(egui::CornerRadius::same(8))
                                    .paint_at(ui, r.rect);
                            } else {
                                ui.painter().rect_stroke(
                                    r.rect,
                                    egui::CornerRadius::same(8),
                                    egui::Stroke::new(1.0, p.border),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if r.clicked() {
                                let last_id = str_of(&item["lastReadChapterId"]);
                                action = Action::Nav(Nav::Reader(id.clone(), last_id));
                            }
                            ui.add_space(8.0);
                            ui.set_width(card_w);
                            ui.add(Label::new(RichText::new(&title).size(14.0).color(p.text_primary)).truncate());
                            ui.add(Label::new(RichText::new(&author).size(12.0).color(p.text_secondary)).truncate());
                            if !last.is_empty() {
                                ui.add(Label::new(RichText::new(&last).size(11.0).color(p.text_secondary)).truncate());
                            }
                            if progress >= 1.0 {
                                ui.add(Label::new(
                                    RichText::new(format!("已读 {:.0}%", progress))
                                        .size(11.0)
                                        .color(p.text_secondary),
                                ));
                            }
                            ui.horizontal(|ui| {
                                if ui.add_sized([60.0, 28.0], egui::Button::new("详情")).clicked() {
                                    action = Action::Nav(Nav::Book(id.clone()));
                                }
                                if ui.add_sized([60.0, 28.0], egui::Button::new("续读")).clicked() {
                                    let last_id = str_of(&item["lastReadChapterId"]);
                                    action = Action::Nav(Nav::Reader(id.clone(), last_id));
                                }
                            });
                        },
                    );
                }
            });
            ui.add_space(22.0);
        }
        if let Action::None = action {
            crate::gui::pages::action_from_login(c.login_open)
        } else {
            action
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchTab {
    Book,
    Drama,
}

pub struct SearchPage {
    pub query: String,
    tab: SearchTab,
    books: Vec<Value>,
    dramas: Vec<Value>,
    total: String,
    book_page: i64,
    drama_offset: u64,
    has_more: bool,
    loading: bool,
    pending: AsyncVal<(Value, bool)>,
    init: bool,
}

impl Default for SearchPage {
    fn default() -> Self {
        Self {
            query: String::new(),
            tab: SearchTab::Book,
            books: Vec::new(),
            dramas: Vec::new(),
            total: String::new(),
            book_page: 0,
            drama_offset: 0,
            has_more: false,
            loading: false,
            pending: AsyncVal::new(),
            init: false,
        }
    }
}

impl SearchPage {
    pub fn start(&mut self, query: &str) {
        self.query = query.trim().to_string();
        self.books.clear();
        self.dramas.clear();
        self.book_page = 0;
        self.drama_offset = 0;
        self.has_more = false;
        self.loading = false;
        self.pending.reset();
        self.init = true;
    }

    fn submit(&mut self, append: bool) {
        let q = self.query.clone();
        if q.is_empty() {
            return;
        }
        self.loading = true;
        self.pending.reset();
        match self.tab {
            SearchTab::Book => {
                let api = crate::api();
                let page = self.book_page;
                self.pending.poll(move || async move {
                    Ok((crate::search::books(api.as_ref(), &q, page).await, append))
                });
            }
            SearchTab::Drama => {
                let offset = self.drama_offset;
                self.pending.poll(move || async move {
                    Ok((crate::search::dramas(&q, offset).await, append))
                });
            }
        }
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        page_title(ui, &p, "搜索");

        ui.horizontal(|ui| {
            let width = ui.available_width() - 96.0;
            ui.add_sized([width.max(120.0), 40.0], egui::TextEdit::singleline(&mut self.query).hint_text("搜索书名、作者或短剧"));
            if primary_button(ui, &p, "搜索").clicked() {
                self.books.clear();
                self.dramas.clear();
                self.book_page = 0;
                self.drama_offset = 0;
                self.submit(false);
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.selectable_label(self.tab == SearchTab::Book, "小说").clicked() {
                self.tab = SearchTab::Book;
                self.books.clear();
                self.book_page = 0;
                self.submit(false);
            }
            if ui.selectable_label(self.tab == SearchTab::Drama, "短剧").clicked() {
                self.tab = SearchTab::Drama;
                self.dramas.clear();
                self.drama_offset = 0;
                self.submit(false);
            }
        });
        ui.add_space(14.0);

        // 消费已完成的异步结果
        if let Some(res) = self.pending.take_if_ready() {
            self.loading = false;
            match res {
                Ok((v, append)) => {
                    if self.tab == SearchTab::Book {
                        if !append {
                            self.books.clear();
                            self.total = str_of(&v["total"]);
                        }
                        let mut seen: std::collections::HashSet<String> =
                            self.books.iter().map(|b| str_of(&b["id"])).collect();
                        for b in v["books"].as_array().into_iter().flatten() {
                            let id = str_of(&b["id"]);
                            if !id.is_empty() && seen.insert(id) {
                                self.books.push(b.clone());
                            }
                        }
                        self.has_more = v["hasMore"].as_bool().unwrap_or(false);
                        self.book_page += 1;
                    } else {
                        if !append { self.dramas.clear(); }
                        let mut seen: std::collections::HashSet<String> =
                            self.dramas.iter().map(|d| str_of(&d["id"])).collect();
                        for d in v["items"].as_array().into_iter().flatten() {
                            let id = str_of(&d["id"]);
                            if !id.is_empty() && seen.insert(id) {
                                self.dramas.push(d.clone());
                            }
                        }
                        self.drama_offset = v["offset"].as_u64().unwrap_or(self.drama_offset + 20);
                        self.has_more = v["hasMore"].as_bool().unwrap_or(false);
                    }
                }
                Err(e) => action = Action::Toast(format!("搜索失败：{e}")),
            }
        }

        if self.loading {
            ui.label(RichText::new("正在搜索…").color(p.text_secondary));
        }
        if self.tab == SearchTab::Book {
            if self.books.is_empty() && !self.loading {
                if self.init && !self.query.is_empty() {
                    ui.label(RichText::new("没有找到相关书籍").color(p.text_secondary));
                }
            } else {
                let mut on_open = None;
                let mut on_download = None;
                let ctx = ui.ctx().clone();
                book_grid(ui, &ctx, &self.books, c.covers, c.dark, &mut on_open, &mut on_download);
                if let Some(id) = on_open { action = Action::Nav(Nav::Book(id)); }
                if let Some(id) = on_download {
                    action = Action::Download(id);
                }
            }
            if self.has_more && !self.loading {
                ui.add_space(14.0);
                if primary_button(ui, &p, &format!("加载更多（已显示 {} / {} 本）", self.books.len(), self.total)).clicked() {
                    self.submit(true);
                }
            } else if !self.books.is_empty() && !self.has_more {
                muted(ui, &p, &format!("— 共 {} 本，已全部加载 —", self.total));
            }
        } else {
            let avail = (ui.available_width() - 8.0).max(160.0);
            let cols = ((avail + 20.0) / 180.0).floor().max(1.0) as usize;
            let card_w = (avail - 20.0 * (cols - 1) as f32) / cols as f32;
            let cover_h = card_w * 4.0 / 3.0;
            let covers: &mut CoverCache = &mut *c.covers;
            for row in self.dramas.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    for d in row {
                        let sid = first_id(d, &["id", "series_id"]);
                        let vid = first_id(d, &["firstVideoId", "vid", "video_id"]);
                        let title = str_of(&d["title"]);
                        let cover = str_of(&d["cover"]);
                        let tex = covers.get(ui.ctx(), &cover);
                        ui.allocate_ui_with_layout(
                            Vec2::new(card_w, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.set_width(card_w);
                                let r = ui.allocate_response(Vec2::new(card_w, cover_h), egui::Sense::click());
                                ui.painter().rect_filled(r.rect, egui::CornerRadius::same(8), p.bg_card);
                                if let Some(t) = tex {
                                    egui::Image::from_texture((t.id(), Vec2::new(card_w, cover_h)))
                                        .fit_to_exact_size(Vec2::new(card_w, cover_h))
                                        .corner_radius(egui::CornerRadius::same(8))
                                        .paint_at(ui, r.rect);
                                }
                                if r.clicked() {
                                    action = Action::Nav(Nav::Drama(sid.clone(), vid.clone()));
                                }
                                ui.add_space(8.0);
                                ui.set_width(card_w);
                                ui.add(Label::new(RichText::new(&title).size(14.0).color(p.text_primary)).truncate());
                            },
                        );
                    }
                });
                ui.add_space(22.0);
            }
            if self.has_more && !self.loading {
                ui.add_space(14.0);
                if primary_button(ui, &p, "加载更多短剧").clicked() {
                    self.submit(true);
                }
            }
        }
        action
    }
}
