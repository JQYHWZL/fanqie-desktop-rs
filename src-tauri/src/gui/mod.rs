//! 纯 Rust 原生界面（eframe / egui）：复刻原版布局与交互，无浏览器内核。

pub mod common;
pub mod media;
pub mod pages;
pub mod theme;

use egui::{Align, CornerRadius, Label, RichText, SidePanel};

use common::CoverCache;
use pages::home::{HomePage, SearchPage, ShelfPage};
use pages::reading::{BookPage, DramaPage, ReaderPage};
use pages::tools::{AgentPage, DownloadsPage, LoginModal, SettingsPage};
use pages::Action;
use theme::palette;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Nav {
    Home,
    Search,
    Shelf,
    DramaHome,
    Drama(String, String),
    Book(String),
    Reader(String, String),
    Downloads,
    Agent,
    Settings,
}

pub struct App {
    nav: Nav,
    back: Vec<Nav>,
    home: HomePage,
    shelf: ShelfPage,
    search: SearchPage,
    book: BookPage,
    reader: ReaderPage,
    drama: DramaPage,
    downloads: DownloadsPage,
    agent: AgentPage,
    settings: SettingsPage,
    login: LoginModal,
    login_open: bool,
    about_open: bool,
    covers: CoverCache,
    media: media::NativePlayer,
    toast: Option<(String, f64)>,
    dark: bool,
    appearance: String,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::install_fonts(ctx);
        let appearance = crate::store::get_appearance();
        let dark = appearance == "dark";
        theme::apply_style(ctx, dark);
        Self {
            nav: Nav::Shelf,
            back: Vec::new(),
            home: HomePage::default(),
            shelf: ShelfPage::default(),
            search: SearchPage::default(),
            book: BookPage::default(),
            reader: ReaderPage::default(),
            drama: DramaPage::default(),
            downloads: DownloadsPage::default(),
            agent: AgentPage::default(),
            settings: SettingsPage::default(),
            login: LoginModal::default(),
            login_open: false,
            about_open: false,
            covers: CoverCache::default(),
            media: media::NativePlayer::new(),
            toast: None,
            dark,
            appearance,
        }
    }

    fn go(&mut self, nav: Nav) {
        if nav == self.nav {
            return;
        }
        self.back.push(self.nav.clone());
        match &nav {
            Nav::Book(id) => self.book.open(id),
            Nav::Reader(b, c) => self.reader.open(b, c),
            Nav::Drama(s, v) => self.drama.open(s, v),
            Nav::Downloads => self.downloads.prefill(""),
            Nav::DramaHome => self.drama.home(),
            Nav::Search => {}
            _ => {}
        }
        self.nav = nav;
    }

    fn handle(&mut self, action: Action) {
        match action {
            Action::None => {}
            Action::Nav(nav) => self.go(nav),
            Action::Login => {
                self.login.reset();
                self.login_open = true;
            }
            Action::Toast(msg) => self.toast = Some((msg, now_secs() + 4.0)),
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let p = palette(self.dark);
        SidePanel::left("sidebar")
            .exact_width(220.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0, p.bg_secondary);
                ui.painter().line_segment(
                    [ui.max_rect().right_top(), ui.max_rect().right_bottom()],
                    egui::Stroke::new(1.0, p.border),
                );
                ui.add_space(60.0);
                ui.vertical(|ui| {
                    ui.set_width(220.0 - 24.0);
                    let items = [
                        ("⌂", "发现", Nav::Home),
                        ("⌕", "搜索", Nav::Search),
                        ("▤", "书架", Nav::Shelf),
                        ("▶", "短剧", Nav::DramaHome),
                    ];
                    for (icon, name, target) in items {
                        ui.add_space(2.0);
                        let active = std::mem::discriminant(&self.nav) == std::mem::discriminant(&target);
                        let btn = ui.add_sized(
                            [196.0, 38.0],
                            egui::Button::new(RichText::new(format!("{icon}   {name}")).size(14.0))
                                .fill(if active { p.active_bg } else { egui::Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(CornerRadius::same(8)),
                        );
                        if btn.clicked() {
                            self.go(target);
                        }
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(10.0);
                    for (icon, name, target) in [
                        ("↓", "本地下载", Nav::Downloads),
                        ("✦", "Agent", Nav::Agent),
                        ("⚙", "设置", Nav::Settings),
                    ] {
                        ui.add_space(2.0);
                        let active = std::mem::discriminant(&self.nav) == std::mem::discriminant(&target);
                        let btn = ui.add_sized(
                            [196.0, 38.0],
                            egui::Button::new(RichText::new(format!("{icon}   {name}")).size(14.0))
                                .fill(if active { p.active_bg } else { egui::Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(CornerRadius::same(8)),
                        );
                        if btn.clicked() {
                            self.go(target);
                        }
                    }
                });
                ui.with_layout(egui::Layout::bottom_up(Align::LEFT), |ui| {
                    ui.set_width(196.0);
                    ui.add_space(14.0);
                    let logged = crate::gate::logged_in();
                    let name = if logged {
                        crate::runtime_block_on(crate::account::get_user())["name"]
                            .as_str()
                            .unwrap_or("已登录")
                            .to_string()
                    } else {
                        "登录番茄账号".to_string()
                    };
                    if ui.add_sized(
                        [196.0, 38.0],
                        egui::Button::new(RichText::new(format!("◉   {name}")).size(13.0))
                            .fill(p.bg_card)
                            .stroke(egui::Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(8)),
                    ).clicked() {
                        if logged {
                            self.go(Nav::Settings);
                        } else {
                            self.login.reset();
                            self.login_open = true;
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.small_button("外观").clicked() {
                            let next = match self.appearance.as_str() {
                                "system" => "light",
                                "light" => "dark",
                                _ => "system",
                            };
                            let _ = crate::store::save_appearance(next);
                        }
                        if ui.small_button("关于").clicked() {
                            self.about_open = true;
                        }
                        if ui.small_button("日志").clicked() {
                            let _ = open::that(crate::applog::dir());
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new("数据目录").size(11.0).color(p.text_secondary));
                    ui.add(
                        Label::new(
                            RichText::new(crate::util::data_dir().to_string_lossy())
                                .size(10.0)
                                .color(p.text_secondary),
                        )
                        .truncate(),
                    );
                    ui.add_space(8.0);
                });
            });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let appearance = crate::store::get_appearance();
        if appearance != self.appearance {
            self.appearance = appearance;
            self.dark = self.appearance == "dark";
            theme::apply_style(ctx, self.dark);
        }
        let p = palette(self.dark);

        self.sidebar(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.painter().rect_filled(ui.max_rect(), 0, p.bg_primary);
            let full = ui.max_rect();
            let content_rect = egui::Rect::from_min_max(
                full.min + egui::vec2(32.0, 56.0),
                full.max - egui::vec2(32.0, 24.0),
            );
            let mut content = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(content_rect)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );

            // 顶部返回按钮（详情页）
            let can_back = matches!(self.nav, Nav::Book(_) | Nav::Reader(_, _) | Nav::Drama(_, _));
            if can_back {
                content.horizontal(|ui| {
                    if ui.small_button("← 返回").clicked() {
                        if let Some(prev) = self.back.pop() {
                            self.nav = prev;
                        } else {
                            self.nav = Nav::Shelf;
                        }
                    }
                });
                content.add_space(8.0);
            }

            let mut c = pages::Ctx {
                ui: &mut content,
                covers: &mut self.covers,
                dark: self.dark,
                login_open: &mut self.login_open,
                media: None,
            };

            let action = match &self.nav {
                Nav::Home => self.home.show(&mut c),
                Nav::Shelf => self.shelf.show(&mut c),
                Nav::Search => self.search.show(&mut c),
                Nav::DramaHome | Nav::Drama(_, _) => {
                    c.media = Some(&mut self.media);
                    self.drama.show(&mut c)
                }
                Nav::Book(_) => self.book.show(&mut c),
                Nav::Reader(_, _) => self.reader.show(&mut c),
                Nav::Downloads => self.downloads.show(&mut c),
                Nav::Agent => self.agent.show(&mut c),
                Nav::Settings => {
                    self.settings.show(&mut c)
                }
            };
            drop(c);
            self.handle(action);
        });

        if !matches!(self.nav, Nav::DramaHome | Nav::Drama(_, _)) {
            DramaPage::hide_player(&mut self.media);
        }

        let logged = self.login.show(ctx, self.dark, &mut self.login_open);
        if logged {
            self.toast = Some(("登录成功".into(), now_secs() + 4.0));
        }

        if self.about_open {
            egui::Window::new("关于番茄小说（Rust 原生版）")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(RichText::new(format!("版本 {}", env!("CARGO_PKG_VERSION"))).strong());
                    ui.add_space(8.0);
                    ui.label("纯 Rust 原生界面（eframe / egui）+ Windows Media Foundation 播放，无 WebView2 / Chromium / Node。");
                    ui.add_space(8.0);
                    ui.label(format!("数据目录：{}", crate::util::data_dir().display()));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new("打开日志目录")).clicked() {
                            let _ = open::that(crate::applog::dir());
                        }
                        if ui.add(egui::Button::new("关闭")).clicked() {
                            self.about_open = false;
                        }
                    });
                });
        }

        if let Some((msg, until)) = &self.toast {
            if now_secs() >= *until {
                self.toast = None;
            } else {
                egui::Window::new("提示")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -30.0])
                    .show(ctx, |ui| {
                        ui.label(msg);
                    });
            }
        }
    }
}

fn now_secs() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

fn load_icon() -> egui::IconData {
    let bytes = include_bytes!("../../icons/icon.png");
    let img = image::load_from_memory(bytes)
        .and_then(|i| Ok(i.to_rgba8()))
        .unwrap_or_else(|_| image::RgbaImage::from_pixel(32, 32, image::Rgba([201, 100, 66, 255])));
    egui::IconData {
        rgba: img.as_raw().clone(),
        width: img.width(),
        height: img.height(),
    }
}

pub fn run() {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("番茄小说")
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([820.0, 600.0])
            .with_icon(load_icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "番茄小说",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    ) {
        crate::applog!("原生界面启动失败：{e}");
    }
}
