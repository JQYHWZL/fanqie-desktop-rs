//! 纯 Rust 原生界面（eframe / egui）：复刻原版布局与交互，无浏览器内核。

pub mod common;
pub mod media;
pub mod pages;
pub mod theme;

use egui::{pos2, Align, Color32, CornerRadius, Frame, Label, Pos2, Rect, RichText, Shape, SidePanel, Stroke, StrokeKind, Vec2};

use common::CoverCache;
use pages::home::{HomePage, SearchPage, ShelfPage};
use pages::offline::OfflinePage;
use pages::reading::{BookPage, DramaPage, ReaderPage};
use pages::tools::{AgentPage, DownloadPrompt, DownloadsPage, LoginModal, SettingsPage};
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
    Offline,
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
    offline: OfflinePage,
    downloads: DownloadsPage,
    agent: AgentPage,
    settings: SettingsPage,
    download_prompt: DownloadPrompt,
    login: LoginModal,
    login_open: bool,
    about_open: bool,
    covers: CoverCache,
    media: media::NativePlayer,
    toast: Option<(String, f64)>,
    dark: bool,
    appearance: String,
    centered: bool,
    started_at: std::time::Instant,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::install_fonts(ctx);
        let appearance = crate::store::get_appearance();
        let dark = appearance == "dark";
        theme::apply_style(ctx, dark);
        Self {
            nav: Nav::Home,
            back: Vec::new(),
            home: HomePage::default(),
            shelf: ShelfPage::default(),
            search: SearchPage::default(),
            book: BookPage::default(),
            reader: ReaderPage::default(),
            drama: DramaPage::default(),
            offline: OfflinePage::default(),
            downloads: DownloadsPage::default(),
            agent: AgentPage::default(),
            settings: SettingsPage::default(),
            download_prompt: DownloadPrompt::default(),
            login: LoginModal::default(),
            login_open: false,
            about_open: false,
            covers: CoverCache::default(),
            media: {
                let player = media::NativePlayer::new();
                crate::applog!(
                    "原生媒体引擎初始化：{}",
                    if player.last_error.is_empty() { "OK".to_string() } else { player.last_error.clone() }
                );
                player
            },
            toast: None,
            dark,
            appearance,
            centered: false,
            started_at: std::time::Instant::now(),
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
            Nav::Offline => {}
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
            Action::Download(id) => self.download_prompt.ask(&id),
            Action::Offline(id) => {
                let api = crate::api();
                crate::spawn_bg(async move {
                    match crate::offline::start(api, &id).await {
                        Ok(_) => crate::applog!("离线下载已创建：{id}"),
                        Err(e) => crate::applog!("离线下载失败：{e}"),
                    }
                });
                self.toast = Some(("已开始下载离线包，可在「离线书架」查看进度".into(), now_secs() + 4.0));
            }
            Action::Toast(msg) => self.toast = Some((msg, now_secs() + 4.0)),
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let p = palette(self.dark);
        SidePanel::left("sidebar")
            .exact_width(220.0)
            .resizable(false)
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let panel = ui.max_rect();
                ui.painter().rect_filled(panel, 0, p.bg_secondary);
                ui.painter().line_segment(
                    [panel.right_top(), panel.right_bottom()],
                    Stroke::new(1.0, p.border),
                );

                // 与原版 .sidebar-nav 完全一致：padding 60px 12px 12px
                let nav_rect = Rect::from_min_max(
                    pos2(panel.left() + 12.0, panel.top() + 60.0),
                    pos2(panel.right() - 12.0, panel.bottom() - 150.0),
                );
                let mut nav = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(nav_rect)
                        .layout(egui::Layout::top_down(Align::LEFT)),
                );
                let items = [
                    (0u8, "发现", Nav::Home),
                    (1, "搜索", Nav::Search),
                    (2, "书架", Nav::Shelf),
                    (3, "短剧", Nav::DramaHome),
                    (7, "离线书架", Nav::Offline),
                    (4, "本地下载", Nav::Downloads),
                    (5, "Agent", Nav::Agent),
                    (6, "设置", Nav::Settings),
                ];
                for (i, (icon, name, target)) in items.iter().enumerate() {
                    if i == 4 {
                        nav.add_space(10.0);
                        nav.separator();
                        nav.add_space(10.0);
                    }
                    let active = std::mem::discriminant(&self.nav) == std::mem::discriminant(target);
                    let (rect, r) = nav.allocate_exact_size(Vec2::new(196.0, 38.0), egui::Sense::click());
                    let bg = if active {
                        p.active_fill
                    } else if r.hovered() {
                        p.hover_fill
                    } else {
                        Color32::TRANSPARENT
                    };
                    nav.painter().rect_filled(rect, CornerRadius::same(8), bg);
                    let fg = if active { p.text_primary } else { p.text_secondary };
                    draw_nav_icon(nav.painter(), rect.min + Vec2::new(14.0, 11.0), *icon, fg);
                    nav.painter().text(
                        pos2(rect.left() + 40.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        *name,
                        egui::FontId::proportional(14.0),
                        if active { p.text_primary } else { fg },
                    );
                    if r.clicked() {
                        self.go(target.clone());
                    }
                }

                // 底部账号区：固定高度，绝不挤压导航
                let bottom_rect = Rect::from_min_max(
                    pos2(panel.left() + 12.0, panel.bottom() - 140.0),
                    pos2(panel.right() - 12.0, panel.bottom() - 12.0),
                );
                let mut foot = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(bottom_rect)
                        .layout(egui::Layout::top_down(Align::LEFT)),
                );
                let logged = crate::gate::logged_in();
                let name = if logged {
                    crate::runtime_block_on(crate::account::get_user())["name"]
                        .as_str()
                        .unwrap_or("已登录")
                        .to_string()
                } else {
                    "登录番茄账号".to_string()
                };
                let (acct_rect, acct_resp) = foot.allocate_exact_size(Vec2::new(196.0, 36.0), egui::Sense::click());
                foot.painter().rect_filled(
                    acct_rect,
                    CornerRadius::same(8),
                    if acct_resp.hovered() { p.hover_fill } else { p.bg_card },
                );
                foot.painter().rect_stroke(
                    acct_rect,
                    CornerRadius::same(8),
                    Stroke::new(1.0, p.border),
                    StrokeKind::Inside,
                );
                let avatar_center = pos2(acct_rect.left() + 20.0, acct_rect.center().y);
                foot.painter().circle_filled(avatar_center, 11.0, p.bg_secondary);
                foot.painter().circle_stroke(avatar_center, 11.0, Stroke::new(1.0, p.border));
                foot.painter().circle_filled(pos2(avatar_center.x, avatar_center.y - 3.0), 3.0, p.text_secondary);
                foot.painter().circle_filled(pos2(avatar_center.x, avatar_center.y + 6.0), 5.5, p.text_secondary);
                foot.painter().text(
                    pos2(acct_rect.left() + 40.0, acct_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &name,
                    egui::FontId::proportional(13.0),
                    p.text_primary,
                );
                if acct_resp.clicked() {
                    if logged {
                        self.go(Nav::Settings);
                    } else {
                        self.login.reset();
                        self.login_open = true;
                    }
                }
                foot.add_space(8.0);
                foot.horizontal(|ui| {
                    let mode_label = if self.dark { "☀ 白天" } else { "☾ 黑夜" };
                    if ui.add_sized([72.0, 30.0], egui::Button::new(mode_label)).clicked() {
                        let next = if self.dark { "light" } else { "dark" };
                        let _ = crate::store::save_appearance(next);
                    }
                    if ui.add_sized([58.0, 30.0], egui::Button::new("关于")).clicked() {
                        self.about_open = true;
                    }
                    if ui.add_sized([58.0, 30.0], egui::Button::new("日志")).clicked() {
                        let _ = open::that(crate::applog::dir());
                    }
                });
                foot.add_space(6.0);
                foot.label(RichText::new("数据目录").size(11.0).color(p.text_secondary));
                foot.add(
                    Label::new(
                        RichText::new(crate::util::data_dir().to_string_lossy())
                            .size(10.0)
                            .color(p.text_secondary),
                    )
                    .truncate(),
                );
            });
    }
}

/// 用矢量线条绘制线性导航图标，避免生僻字符缺字形变成方框
fn draw_nav_icon(painter: &egui::Painter, origin: Pos2, kind: u8, color: Color32) {
    let c = origin + Vec2::new(7.0, 7.0);
    let stroke = Stroke::new(1.4, color);
    match kind {
        0 => {
            painter.line_segment([pos2(c.x - 6.0, c.y - 1.0), pos2(c.x, c.y - 6.0)], stroke);
            painter.line_segment([pos2(c.x, c.y - 6.0), pos2(c.x + 6.0, c.y - 1.0)], stroke);
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - 4.5, c.y - 1.0), pos2(c.x + 4.5, c.y + 6.0)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        1 => {
            painter.circle_stroke(pos2(c.x - 1.5, c.y - 1.5), 4.5, stroke);
            painter.line_segment([pos2(c.x + 1.8, c.y + 1.8), pos2(c.x + 6.0, c.y + 6.0)], stroke);
        }
        2 => {
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - 6.0, c.y - 5.0), pos2(c.x - 1.0, c.y + 5.0)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x + 1.0, c.y - 5.0), pos2(c.x + 6.0, c.y + 5.0)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
        }
        3 => {
            painter.add(Shape::convex_polygon(
                vec![pos2(c.x - 4.0, c.y - 5.0), pos2(c.x - 4.0, c.y + 5.0), pos2(c.x + 5.0, c.y)],
                color,
                Stroke::NONE,
            ));
        }
        4 => {
            painter.line_segment([pos2(c.x, c.y - 5.0), pos2(c.x, c.y + 3.0)], stroke);
            painter.line_segment([pos2(c.x - 3.5, c.y), pos2(c.x, c.y + 3.5)], stroke);
            painter.line_segment([pos2(c.x + 3.5, c.y), pos2(c.x, c.y + 3.5)], stroke);
            painter.line_segment([pos2(c.x - 5.0, c.y + 6.0), pos2(c.x + 5.0, c.y + 6.0)], stroke);
        }
        5 => {
            painter.circle_stroke(c, 4.5, stroke);
            painter.circle_filled(c, 1.5, color);
            for d in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.line_segment(
                    [c + Vec2::new(d.0 * 3.5, d.1 * 3.5), c + Vec2::new(d.0 * 6.5, d.1 * 6.5)],
                    stroke,
                );
            }
        }
        7 => {
            // 离线书架：方框 + 向下箭头
            painter.rect_stroke(
                Rect::from_min_max(pos2(c.x - 5.5, c.y - 2.0), pos2(c.x + 5.5, c.y + 5.5)),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment([pos2(c.x, c.y - 6.0), pos2(c.x, c.y + 2.0)], stroke);
            painter.line_segment([pos2(c.x - 3.0, c.y - 1.0), pos2(c.x, c.y + 2.0)], stroke);
            painter.line_segment([pos2(c.x + 3.0, c.y - 1.0), pos2(c.x, c.y + 2.0)], stroke);
        }
        _ => {
            painter.circle_stroke(c, 4.5, stroke);
            painter.circle_filled(c, 1.5, color);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 后台异步请求（榜单、搜索、封面）完成后需要及时刷新，避免卡在「正在加载」直到有鼠标交互
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
        if !self.centered && self.started_at.elapsed() > std::time::Duration::from_millis(400) {
            self.centered = true;
            center_window_once();
        }
        let appearance = crate::store::get_appearance();
        if appearance != self.appearance {
            self.appearance = appearance;
            self.dark = self.appearance == "dark";
            theme::apply_style(ctx, self.dark);
        }
        let p = palette(self.dark);

        self.sidebar(ctx);

        egui::CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.painter().rect_filled(ui.max_rect(), 0, p.bg_primary);
            let full = ui.max_rect();
            let content_rect = egui::Rect::from_min_max(
                full.min + egui::vec2(28.0, 24.0),
                full.max - egui::vec2(28.0, 20.0),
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

            // 阅读器自己管理滚动，避免外层与正文双层滚动互相抢滚轮；其余页面统一外层滚动
            let mut at_bottom = false;
            let action = if matches!(self.nav, Nav::Reader(_, _)) {
                content.set_width(content_rect.width());
                let mut c = pages::Ctx {
                    ui: &mut content,
                    covers: &mut self.covers,
                    dark: self.dark,
                    login_open: &mut self.login_open,
                    media: None,
                };
                self.reader.show(&mut c)
            } else {
                let scroll = common::vscroll("main-page")
                    .show(&mut content, |ui| {
                        ui.set_width(content_rect.width());
                        let mut c = pages::Ctx {
                            ui,
                            covers: &mut self.covers,
                            dark: self.dark,
                            login_open: &mut self.login_open,
                            media: None,
                        };
                        match &self.nav {
                            Nav::Home => self.home.show(&mut c),
                            Nav::Shelf => self.shelf.show(&mut c),
                            Nav::Search => self.search.show(&mut c),
                            Nav::DramaHome | Nav::Drama(_, _) => {
                                c.media = Some(&mut self.media);
                                self.drama.show(&mut c)
                            }
                            Nav::Book(_) => self.book.show(&mut c),
                            Nav::Offline => self.offline.show(&mut c),
                            Nav::Downloads => self.downloads.show(&mut c),
                            Nav::Agent => self.agent.show(&mut c),
                            Nav::Settings => self.settings.show(&mut c),
                            Nav::Reader(_, _) => unreachable!(),
                        }
                    });
                at_bottom = scroll.state.offset.y + scroll.inner_rect.height()
                    >= scroll.content_size.y - 60.0;
                scroll.inner
            };
            self.handle(action);
            // 滑到底部自动续载搜索结果 / 短剧榜单
            if at_bottom {
                match self.nav {
                    Nav::Search => self.search.auto_more(),
                    Nav::DramaHome => self.drama.auto_more(),
                    _ => {}
                }
            }
        });

        if !matches!(self.nav, Nav::DramaHome | Nav::Drama(_, _)) {
            DramaPage::hide_player(&mut self.media);
        }

        if let Some(msg) = self.download_prompt.show(ctx, self.dark) {
            if !msg.is_empty() {
                self.toast = Some((msg, now_secs() + 4.0));
            }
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

/// 用物理像素把主窗口居中，避开 DPI 缩放导致的位置偏移
#[cfg(windows)]
fn center_window_once() {
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowThreadProcessId, SetWindowPos,
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    };

    struct Finder {
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let f = &mut *(lparam.0 as *mut Finder);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == f.pid {
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok()
                && (r.right - r.left) > 400
                && (r.bottom - r.top) > 300
            {
                f.found = Some(hwnd);
                return windows::core::BOOL(0);
            }
        }
        windows::core::BOOL(1)
    }
    unsafe {
        let mut f = Finder { pid: GetCurrentProcessId(), found: None };
        let _ = EnumWindows(Some(cb), LPARAM(&mut f as *mut _ as isize));
        if let Some(hwnd) = f.found {
            let mut r = RECT::default();
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if GetWindowRect(hwnd, &mut r).is_ok() && GetMonitorInfoW(monitor, &mut mi).as_bool() {
                let w = r.right - r.left;
                let h = r.bottom - r.top;
                let m = &mi.rcMonitor;
                // 同一坐标系内计算中心，避免 DPI 缩放造成偏移
                let x = (m.left + m.right - w) / 2;
                let y = (m.top + m.bottom - h) / 2;
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

#[cfg(not(windows))]
fn center_window_once() {}

pub fn run() {
    let viewport = egui::ViewportBuilder::default()
        .with_title("番茄小说")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([820.0, 600.0])
        .with_icon(load_icon());
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        vsync: true,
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
