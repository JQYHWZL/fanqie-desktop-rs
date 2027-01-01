//! 离线书架：把整本书正文缓存到 data/offline/<书 id>/，断网也能阅读与书内搜索。

use egui::{Label, RichText};
use serde_json::{json, Value};

use crate::gui::common::{ghost_button, muted, page_title, primary_button, section_title, AsyncVal};
use crate::gui::pages::{Action, Ctx, Nav};
use crate::gui::theme::palette;
use crate::util::str_of;

pub struct OfflinePage {
    input: String,
    start: AsyncVal<Value>,
}

impl Default for OfflinePage {
    fn default() -> Self {
        Self { input: String::new(), start: AsyncVal::new() }
    }
}

impl OfflinePage {
    pub fn prefill(&mut self, id: &str) {
        if !id.is_empty() {
            self.input = id.to_string();
        }
    }

    fn start_download(&mut self, book_id: &str) {
        let id = book_id.trim().to_string();
        if id.is_empty() {
            return;
        }
        let api = crate::api();
        self.start.reset();
        self.start.poll(move || async move {
            let mut bid = id.clone();
            if !bid.bytes().all(|b| b.is_ascii_digit()) {
                let found = crate::search::books(api.as_ref(), &bid, 0).await;
                bid = str_of(&found["books"][0]["id"]);
                if bid.is_empty() {
                    return Err(format!("没有找到「{id}」相关书籍"));
                }
            }
            crate::offline::start(api, &bid).await?;
            Ok(json!({ "ok": true }))
        });
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        let offline_only = crate::settings::get_bool("offlineOnly", false);

        ui.horizontal(|ui| {
            ui.label(RichText::new("离线书架").size(20.0).strong().color(p.text_primary));
            ui.add_space(16.0);
            let label = if offline_only { "☁ 仅离线模式：开" } else { "☁ 仅离线模式：关" };
            if ui.add_sized([168.0, 32.0], egui::Button::new(label)).clicked() {
                let _ = crate::settings::patch(json!({ "offlineOnly": !offline_only }));
                action = Action::Toast(if offline_only {
                    "已关闭仅离线模式，恢复联网阅读".into()
                } else {
                    "已开启仅离线模式：只读取已下载章节，不联网".into()
                });
            }
        });
        ui.add_space(6.0);
        muted(ui, &p, "离线包保存在应用数据目录的 offline/ 下，包含目录与正文；断网时可直接阅读，书内搜索也从本地秒级命中。");
        if offline_only {
            ui.add_space(6.0);
            ui.label(RichText::new("当前仅离线：发现、搜索、短剧与未下载章节不会联网加载。")
                .size(12.0).color(p.accent));
        }
        ui.add_space(12.0);

        if let Some(res) = self.start.take_if_ready() {
            match res {
                Ok(_) => action = Action::Toast("离线下载已开始，可在下方查看进度".into()),
                Err(e) => action = Action::Toast(format!("离线下载失败：{e}")),
            }
        }

        ui.group(|ui| {
            ui.set_width(ui.available_width() - 4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("书号 / 书名");
                ui.add_sized([200.0, 34.0], egui::TextEdit::singleline(&mut self.input).hint_text("输入书号或书名"));
                if primary_button(ui, &p, "下载离线包").clicked() {
                    let id = self.input.clone();
                    self.start_download(&id);
                }
                if ghost_button(ui, &p, "打开离线目录").clicked() {
                    let dir = crate::util::data_dir().join("offline");
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that(dir);
                }
            });
        });
        ui.add_space(14.0);

        section_title(ui, &p, "已下载的离线书");
        let list = crate::offline::list();
        let items = list.as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            ui.label(RichText::new("还没有离线书。可以从下方书架一键下载，或输入书号下载。").color(p.text_secondary));
        }
        for t in &items {
            ui.group(|ui| {
                ui.set_width(ui.available_width() - 4.0);
                let title = str_of(&t["title"]);
                let author = str_of(&t["author"]);
                let state = str_of(&t["state"]);
                let done = t["done"].as_u64().unwrap_or(0);
                let total = t["total"].as_u64().unwrap_or(0);
                let bid = str_of(&t["bookId"]);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if title.is_empty() { bid.clone() } else { title })
                        .size(14.0).strong().color(p.text_primary));
                    if !author.is_empty() {
                        ui.label(RichText::new(author).size(12.0).color(p.text_secondary));
                    }
                    ui.label(RichText::new(format!("{state} · {done}/{total}"))
                        .size(12.0).color(p.text_secondary));
                });
                if total > 0 {
                    ui.add(egui::ProgressBar::new((done as f32 / total as f32).clamp(0.0, 1.0))
                        .desired_width(ui.available_width()));
                }
                ui.horizontal(|ui| {
                    if ui.add_sized([74.0, 30.0], egui::Button::new("离线阅读")).clicked() {
                        action = Action::Nav(Nav::Reader(bid.clone(), String::new()));
                    }
                    if state == "downloading" {
                        if ghost_button(ui, &p, "暂停").clicked() {
                            crate::offline::pause(&bid);
                        }
                    } else if ghost_button(ui, &p, if state == "paused" { "继续" } else { "重新下载" }).clicked() {
                        let api = crate::api();
                        let id = bid.clone();
                        crate::spawn_bg(async move { let _ = crate::offline::start(api, &id).await; });
                    }
                    if ghost_button(ui, &p, "删除").clicked() {
                        let _ = crate::offline::delete(&bid);
                    }
                });
            });
            ui.add_space(8.0);
        }

        ui.add_space(10.0);
        section_title(ui, &p, "从书架选择书籍下载离线包");
        let shelf = crate::store::get_bookshelf();
        let offline_ids: std::collections::HashSet<String> = items
            .iter()
            .map(|i| str_of(&i["bookId"]))
            .collect();
        for item in shelf.as_array().into_iter().flatten() {
            let book = &item["book"];
            let bid = str_of(&book["id"]);
            let title = str_of(&book["title"]);
            let st = crate::offline::status(&bid);
            let state = str_of(&st["state"]);
            ui.horizontal(|ui| {
                ui.add(Label::new(RichText::new(&title).size(13.0).color(p.text_primary)).truncate());
                ui.label(RichText::new(str_of(&book["author"])).size(11.0).color(p.text_secondary));
                if offline_ids.contains(&bid) {
                    ui.label(RichText::new(format!("[{state}]")).size(11.0).color(p.text_secondary));
                    if state == "downloading" {
                        if ui.small_button("暂停").clicked() {
                            crate::offline::pause(&bid);
                        }
                    } else if ui.small_button("继续").clicked() {
                        let api = crate::api();
                        let id = bid.clone();
                        crate::spawn_bg(async move { let _ = crate::offline::start(api, &id).await; });
                    }
                } else if ui.add_sized([92.0, 30.0], egui::Button::new("下载离线包")).clicked() {
                    self.start_download(&bid);
                }
            });
        }
        action
    }
}
