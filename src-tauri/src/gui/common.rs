//! 界面共用组件：异步请求容器、封面缓存、书卡网格、按钮与登录门禁提示。

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{mpsc, Arc, Mutex};

use egui::{Align, Color32, Context, CornerRadius, Layout, Response, RichText, Stroke, StrokeKind, Ui, Vec2};
use serde_json::Value;

use crate::gui::theme::{palette, Palette};
use crate::util::str_of;

/// 把一次异步请求的结果安全地交给立即模式 UI。
///
/// 关键：结果取到后**保留在缓存里并标记 done**，之后每帧直接返回缓存，
/// 不会重新发请求、也不会闪回「正在加载」。只有参数变化调用 `reset()` 才重新请求。
pub struct AsyncVal<T> {
    slot: Arc<Mutex<Option<Result<T, String>>>>,
    busy: bool,
    done: bool,
}

impl<T> Default for AsyncVal<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> AsyncVal<T> {
    pub fn new() -> Self {
        Self { slot: Arc::new(Mutex::new(None)), busy: false, done: false }
    }

    pub fn reset(&mut self) {
        self.busy = false;
        self.done = false;
        if let Ok(mut g) = self.slot.lock() {
            *g = None;
        }
    }
}

impl<T: Clone + Send + 'static> AsyncVal<T> {
    /// 已完成时返回缓存结果；否则若有新结果到达则缓存并返回；否则启动一次请求
    pub fn poll<F, Fut>(&mut self, f: F) -> Option<Result<T, String>>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
    {
        if self.done {
            return self.slot.lock().ok().and_then(|g| g.clone());
        }
        if let Ok(mut g) = self.slot.lock() {
            if let Some(v) = g.take() {
                self.busy = false;
                self.done = true;
                *g = Some(v.clone());
                return Some(v);
            }
        }
        if !self.busy {
            self.busy = true;
            let slot = self.slot.clone();
            crate::spawn_bg(async move {
                let r = f().await;
                if let Ok(mut g) = slot.lock() {
                    *g = Some(r);
                }
            });
        }
        None
    }

    /// 事件型结果：只消费一次（用于「加载更多」「提交任务」等递增场景）
    pub fn take_if_ready(&mut self) -> Option<Result<T, String>> {
        if let Ok(mut g) = self.slot.lock() {
            if let Some(v) = g.take() {
                self.busy = false;
                return Some(v);
            }
        }
        None
    }
}

/// 远程封面异步解码与缓存
pub struct CoverCache {
    textures: HashMap<String, egui::TextureHandle>,
    pending: HashSet<String>,
    tx: mpsc::Sender<(String, Vec<u8>)>,
    rx: mpsc::Receiver<(String, Vec<u8>)>,
}

impl Default for CoverCache {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { textures: HashMap::new(), pending: HashSet::new(), tx, rx }
    }
}

impl CoverCache {
    pub fn get(&mut self, ctx: &Context, url: &str) -> Option<egui::TextureHandle> {
        if url.is_empty() {
            return None;
        }
        // 旧书架里带签名的地址次日过期，规范化为无签名 CDN 地址
        let url = crate::account::normalize_cover(url);
        if let Some(t) = self.textures.get(&url) {
            return Some(t.clone());
        }
        if !self.pending.contains(&url) {
            self.pending.insert(url.clone());
            let u = url.clone();
            let tx = self.tx.clone();
            crate::spawn_bg(async move {
                let bytes = match reqwest::get(&u).await {
                    Ok(r) => r.bytes().await.map(|b| b.to_vec()).unwrap_or_default(),
                    Err(_) => vec![],
                };
                let _ = tx.send((u, bytes));
            });
        }
        while let Ok((u, bytes)) = self.rx.try_recv() {
            self.pending.remove(&u);
            if !bytes.is_empty() {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let img = img.to_rgba8();
                    let color = egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    );
                    let tex = ctx.load_texture(&u, color, egui::TextureOptions::LINEAR);
                    self.textures.insert(u, tex);
                    ctx.request_repaint();
                }
            }
        }
        None
    }
}

pub fn primary_button(ui: &mut Ui, p: &Palette, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(p.on_accent).size(14.0))
            .fill(p.accent)
            .stroke(egui::Stroke::NONE)
            .corner_radius(CornerRadius::same(8)),
    )
}

pub fn ghost_button(ui: &mut Ui, p: &Palette, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(p.text_primary).size(13.0))
            .fill(p.bg_secondary)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(8)),
    )
}

pub fn section_title(ui: &mut Ui, p: &Palette, title: &str) {
    ui.label(RichText::new(title).size(16.0).color(p.text_secondary));
    ui.add_space(10.0);
}

pub fn page_title(ui: &mut Ui, p: &Palette, title: &str) {
    ui.label(RichText::new(title).size(20.0).strong().color(p.text_primary));
    ui.add_space(20.0);
}

/// 原版下划线 tab（选中态为陶土橙下划线，无背景块）
pub fn underline_tabs(ui: &mut Ui, p: &Palette, items: &[(&str, &str)], selected: &mut String) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        for (id, label) in items {
            let active = *id == selected.as_str();
            let w = label.chars().count() as f32 * 14.0 + 8.0;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), egui::Sense::click());
            let color = if active { p.text_primary } else { p.text_secondary };
            ui.painter().text(
                egui::pos2(rect.left(), rect.center().y),
                egui::Align2::LEFT_CENTER,
                *label,
                egui::FontId::proportional(14.0),
                color,
            );
            if active {
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left(), rect.bottom() - 2.0),
                        egui::pos2(rect.right(), rect.bottom() - 2.0),
                    ],
                    Stroke::new(2.0, p.accent),
                );
            }
            if resp.clicked() {
                *selected = (*id).to_string();
                changed = true;
            }
        }
    });
    changed
}

pub fn muted(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(p.text_secondary));
}

/// 登录门禁提示（对应原版「新上架 / 发现好书」需要登录的场景）
pub fn login_gate(ui: &mut Ui, p: &Palette, feature: &str, reason: &str, on_login: &mut bool) {
    ui.group(|ui| {
        ui.set_width(ui.available_width() - 4.0);
        ui.vertical_centered(|ui| {
            ui.add_space(36.0);
            ui.label(RichText::new(format!("「{feature}」需要登录番茄账号")).size(18.0).strong());
            ui.add_space(10.0);
            ui.label(RichText::new(reason).size(13.0).color(p.text_secondary));
            ui.add_space(18.0);
            if primary_button(ui, p, "登录番茄账号").clicked() {
                *on_login = true;
            }
            ui.add_space(36.0);
        });
    });
}

/// 与原版一致的 3:4 书卡网格
pub fn book_grid(
    ui: &mut Ui,
    ctx: &Context,
    books: &[Value],
    covers: &mut CoverCache,
    dark: bool,
    on_open: &mut Option<String>,
    on_download: &mut Option<String>,
) {
    let p = palette(dark);
    // 与原版 .book-grid 一致：auto-fill minmax(160px, 1fr)，gap 20px，严格限制在可用宽度内折行
    let avail = (ui.available_width() - 4.0).max(160.0);
    let cols = ((avail + 20.0) / 180.0).floor().max(1.0) as usize;
    let card_w = (avail - 20.0 * (cols - 1) as f32) / cols as f32;
    let cover_h = card_w * 4.0 / 3.0;

    egui::Grid::new("book-grid")
        .num_columns(cols)
        .min_col_width(card_w)
        .max_col_width(card_w)
        .spacing(Vec2::new(20.0, 22.0))
        .show(ui, |ui| {
            for b in books.iter() {
                let id = str_of(&b["id"]);
                let title = str_of(&b["title"]);
                let author = str_of(&b["author"]);
                let cover = str_of(&b["cover"]);
                ui.allocate_ui_with_layout(
                    Vec2::new(card_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(card_w);
                        let tex = covers.get(ctx, &cover);
                        let cover_rect = ui.allocate_response(Vec2::new(card_w, cover_h), egui::Sense::click());
                        let painter = ui.painter();
                        painter.rect_filled(cover_rect.rect, CornerRadius::same(8), p.bg_card);
                        if let Some(t) = tex {
                            egui::Image::from_texture((t.id(), Vec2::new(card_w, cover_h)))
                                .fit_to_exact_size(Vec2::new(card_w, cover_h))
                                .corner_radius(CornerRadius::same(8))
                                .paint_at(ui, cover_rect.rect);
                        } else {
                            painter.rect_stroke(
                                cover_rect.rect,
                                CornerRadius::same(8),
                                Stroke::new(1.0, p.border),
                                StrokeKind::Inside,
                            );
                        }
                        if cover_rect.clicked() && !id.is_empty() {
                            *on_open = Some(id.clone());
                        }
                        ui.add_space(8.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&title).size(14.0).color(p.text_primary),
                            )
                            .truncate(),
                        );
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&author).size(12.0).color(p.text_secondary),
                            )
                            .truncate(),
                        );
                        ui.add_space(6.0);
                        if !id.is_empty()
                            && ui.add_sized(
                                [card_w, 30.0],
                                egui::Button::new(RichText::new("下载到本地").size(12.0))
                                    .fill(if cover_rect.hovered() { p.hover_fill } else { p.bg_secondary })
                                    .stroke(Stroke::new(1.0, p.border))
                                    .corner_radius(CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            *on_download = Some(id.clone());
                        }
                    },
                );
            }
        });
}
