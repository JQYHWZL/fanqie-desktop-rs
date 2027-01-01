//! 本地下载、Agent、设置与扫码登录弹窗

use base64::Engine as _;
use egui::{CornerRadius, Label, RichText, Slider, Vec2};
use serde_json::{json, Value};

use crate::gui::common::{ghost_button, muted, page_title, primary_button, section_title, AsyncVal};
use crate::gui::pages::{Action, Ctx};
use crate::gui::theme::palette;
use crate::util::str_of;

pub fn quick_download(book_id: &str) -> Result<String, String> {
    let fmt = crate::settings::get_str("downloadFormat");
    let fmt = if fmt.is_empty() { "txt".to_string() } else { fmt };
    crate::runtime_block_on(crate::download::start(
        crate::api(),
        book_id,
        &fmt,
        "",
        0,
        0,
    ))
}

pub struct DownloadsPage {
    pub book_id: String,
    format: String,
    from: String,
    to: String,
    start: AsyncVal<Value>,
}

impl Default for DownloadsPage {
    fn default() -> Self {
        Self {
            book_id: String::new(),
            format: "txt".into(),
            from: String::new(),
            to: String::new(),
            start: AsyncVal::new(),
        }
    }
}

impl DownloadsPage {
    pub fn prefill(&mut self, id: &str) {
        if !id.is_empty() {
            self.book_id = id.to_string();
        }
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        page_title(ui, &p, "本地小说下载");
        muted(ui, &p, "直接导出 TXT / Markdown / EPUB 到本机，支持章节区间与后台进度；网页试读残章不会写入文件。");
        ui.add_space(14.0);

        ui.group(|ui| {
            ui.set_width(ui.available_width() - 4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("书号 / 书名");
                ui.add_sized([160.0, 32.0], egui::TextEdit::singleline(&mut self.book_id).hint_text("例如 123456 或书名"));
                ui.label("格式");
                for f in ["txt", "md", "epub"] {
                    if ui.selectable_label(self.format == f, f).clicked() { self.format = f.into(); }
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("起始章");
                ui.add_sized([70.0, 32.0], egui::TextEdit::singleline(&mut self.from).hint_text("0"));
                ui.label("结束章");
                ui.add_sized([70.0, 32.0], egui::TextEdit::singleline(&mut self.to).hint_text("0=全部"));
                if primary_button(ui, &p, "开始下载").clicked() {
                    let book = self.book_id.clone();
                    let fmt = self.format.clone();
                    let from: i64 = self.from.parse().unwrap_or(0);
                    let to: i64 = self.to.parse().unwrap_or(0);
                    let api = crate::api();
                    self.start.reset();
                    self.start.poll(move || async move {
                        let mut id = book.trim().to_string();
                        if !id.is_empty() && !id.bytes().all(|b| b.is_ascii_digit()) {
                            let found = crate::search::books(api.as_ref(), &id, 0).await;
                            id = str_of(&found["books"][0]["id"]);
                            if id.is_empty() {
                                return Err(format!("没有找到「{book}」相关书籍，请填写书号或换关键词"));
                            }
                        }
                        crate::download::start(api, &id, &fmt, "", from, to).await?;
                        Ok(json!({ "ok": true }))
                    });
                }
                if ghost_button(ui, &p, "打开下载目录").clicked() {
                    let _ = open::that(crate::settings::download_dir());
                }
            });
        });
        ui.add_space(8.0);
        if let Some(res) = self.start.take_if_ready() {
            match res {
                Ok(_) => action = Action::Toast("下载任务已创建".into()),
                Err(e) => action = Action::Toast(format!("下载失败：{e}")),
            }
        }

        section_title(ui, &p, "下载任务");
        let list = crate::download::list();
        let items = list.as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            ui.label(RichText::new("暂无下载任务").color(p.text_secondary));
            return action;
        }
        for t in items {
            ui.group(|ui| {
                ui.set_width(ui.available_width() - 4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(&t["title"])).size(14.0).strong());
                    ui.label(RichText::new(format!("[{}]", str_of(&t["format"]).to_uppercase()))
                        .size(12.0).color(p.text_secondary));
                    ui.label(RichText::new(str_of(&t["status"])).size(12.0).color(p.text_secondary));
                });
                let percent = t["percent"].as_i64().unwrap_or(0);
                ui.add(egui::ProgressBar::new((percent as f32 / 100.0).clamp(0.0, 1.0))
                    .desired_width(ui.available_width())
                    .text(format!("{}% ({}/{})", percent, str_of(&t["done"]), str_of(&t["total"]))));
                let msg = str_of(&t["message"]);
                if !msg.is_empty() { muted(ui, &p, &msg); }
                let file = str_of(&t["file"]);
                if !file.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add(Label::new(RichText::new(&file).size(11.0).color(p.text_secondary)).truncate());
                        if ui.small_button("打开所在目录").clicked() {
                            let dir = str_of(&t["dir"]);
                            if !dir.is_empty() { let _ = open::that(dir); }
                        }
                    });
                }
                if matches!(str_of(&t["status"]).as_str(), "running" | "waiting")
                    && ghost_button(ui, &p, "取消").clicked()
                {
                    crate::download::cancel(&str_of(&t["id"]));
                }
            });
            ui.add_space(8.0);
        }
        action
    }
}

pub struct AgentPage {
    input: String,
    pending: AsyncVal<Value>,
    busy: bool,
}

impl Default for AgentPage {
    fn default() -> Self {
        Self { input: String::new(), pending: AsyncVal::new(), busy: false }
    }
}

impl AgentPage {
    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        page_title(ui, &p, "Agent 助手");
        let cfg = crate::settings::get();
        let mode = if str_of(&cfg["agentApiKey"]).is_empty() { "本地意图模式（无需 API Key）" } else { "OpenAI 兼容工具调用模式" };
        muted(ui, &p, mode);
        ui.add_space(10.0);

        if let Some(res) = self.pending.take_if_ready() {
            self.busy = false;
            if let Err(e) = res {
                action = Action::Toast(format!("Agent 出错：{e}"));
            }
        }

        let hist = crate::agent::history();
        let max_h = (ui.available_height() - 96.0).max(160.0);
        crate::gui::common::vscroll("agent-hist").max_height(max_h).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if hist.as_array().map_or(true, |a| a.is_empty()) {
                ui.group(|ui| {
                    ui.set_width(ui.available_width() - 4.0);
                    ui.label(RichText::new("你好，我是番茄小说 Agent").size(15.0).strong());
                    ui.add_space(8.0);
                    ui.label(RichText::new("可以直接让我搜书、搜短剧、下载小说到本地、查看书架或读取数据目录。无需配置 API Key 即可使用。").size(13.0).color(p.text_secondary));
                    ui.add_space(10.0);
                    ui.label(RichText::new("试试：搜索三体 · 下载 12345 · 查看书架 · 找短剧").size(12.0).color(p.accent));
                });
                return;
            }
            for m in hist.as_array().into_iter().flatten() {
                let role = str_of(&m["role"]);
                let content = str_of(&m["content"]);
                let mine = role == "user";
                ui.horizontal(|ui| {
                    if !mine {
                        ui.label(RichText::new(&role).size(11.0).color(p.text_secondary));
                    }
                    ui.set_width(ui.available_width() - 60.0);
                    ui.label(RichText::new(&content).size(13.0).color(if mine { p.accent } else { p.text_primary }));
                });
                ui.add_space(8.0);
            }
        });
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let w = ui.available_width() - 180.0;
            let resp = ui.add_sized([w.max(120.0), 36.0], egui::TextEdit::singleline(&mut self.input)
                .hint_text("例如：搜索三体、下载 12345、查看书架、找短剧…（回车发送）"));
            // TextEdit 单行的 return_key 默认就是 Enter，按键事件已被引擎消费，
            // 因此直接检查原始事件列表，兼容中文输入法候选回车不误发
            let enter_submit = resp.lost_focus()
                && ui.input(|i| i.events.iter().any(|e| matches!(
                    e,
                    egui::Event::Key { key: egui::Key::Enter, pressed: true, .. }
                )));
            let send_clicked = primary_button(ui, &p, if self.busy { "思考中…" } else { "发送" }).clicked();
            if (enter_submit || send_clicked) && !self.busy && !self.input.trim().is_empty() {
                let msg = self.input.trim().to_string();
                self.input.clear();
                self.busy = true;
                self.pending.reset();
                let api = crate::api();
                self.pending.poll(move || async move { crate::agent::chat(api, msg).await.map(|_| Value::Null) });
            }
            if ghost_button(ui, &p, "清空").clicked() {
                crate::agent::clear();
                self.busy = false;
            }
        });
        let cards = crate::agent::cards();
        if !cards.is_empty() {
            action = render_cards(ui, c.covers, &p, &cards);
        }
        action
    }
}


/// 渲染本地 Agent 生成的结构化卡片（书籍/短剧/书架/命中/提示/快捷按钮）
fn render_cards(
    ui: &mut egui::Ui,
    covers: &mut crate::gui::common::CoverCache,
    p: &crate::gui::theme::Palette,
    cards: &[Value],
) -> Action {
    let mut action = Action::None;
    for card in cards {
        let kind = str_of(&card["type"]);
        let title = str_of(&card["title"]);
        let subtitle = str_of(&card["subtitle"]);
        match kind.as_str() {
            "info" => {
                ui.add_space(10.0);
                ui.group(|ui| {
                    ui.set_width(ui.available_width() - 4.0);
                    if !title.is_empty() {
                        ui.label(RichText::new(&title).size(14.0).strong().color(p.text_primary));
                    }
                    ui.label(RichText::new(str_of(&card["text"])).size(13.0).color(p.text_secondary));
                    if let Some(acts) = card["actions"].as_array() {
                        draw_action_chips(ui, p, acts, &mut action);
                    }
                });
            }
            "books" | "dramas" | "shelf" => {
                ui.add_space(10.0);
                ui.group(|ui| {
                    ui.set_width(ui.available_width() - 4.0);
                    if !title.is_empty() {
                        ui.label(RichText::new(&title).size(14.0).strong().color(p.text_primary));
                    }
                    if !subtitle.is_empty() {
                        ui.label(RichText::new(&subtitle).size(11.0).color(p.text_secondary));
                    }
                    ui.add_space(6.0);
                    for item in card["items"].as_array().into_iter().flatten() {
                        let id = str_of(&item["id"]).or_else(|| str_of(&item["book"]["id"]));
                        let name = str_of(&item["title"]).or_else(|| str_of(&item["book"]["title"]));
                        let author = str_of(&item["author"]).or_else(|| str_of(&item["book"]["author"]));
                        let cover = str_of(&item["cover"]).or_else(|| str_of(&item["book"]["cover"]));
                        let vid = str_of(&item["firstVideoId"]);
                        ui.horizontal(|ui| {
                            let tex = covers.get(ui.ctx(), &cover);
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(34.0, 46.0), egui::Sense::hover());
                            ui.painter().rect_filled(rect, CornerRadius::same(4), p.bg_card);
                            if let Some(t) = tex {
                                egui::Image::from_texture((t.id(), Vec2::new(34.0, 46.0)))
                                    .fit_to_exact_size(Vec2::new(34.0, 46.0))
                                    .corner_radius(CornerRadius::same(4))
                                    .paint_at(ui, rect);
                            }
                            ui.vertical(|ui| {
                                ui.add(Label::new(RichText::new(&name).size(13.0).strong().color(p.text_primary)).truncate());
                                if !author.is_empty() {
                                    ui.add(Label::new(RichText::new(&author).size(11.0).color(p.text_secondary)).truncate());
                                }
                                ui.horizontal(|ui| {
                                    if kind == "dramas" {
                                        if ui.small_button("播放").clicked() && !id.is_empty() {
                                            action = Action::Nav(crate::gui::Nav::Drama(id.clone(), vid.clone()));
                                        }
                                    } else {
                                        if ui.small_button("详情").clicked() && !id.is_empty() {
                                            action = Action::Nav(crate::gui::Nav::Book(id.clone()));
                                        }
                                        if ui.small_button("阅读").clicked() && !id.is_empty() {
                                            action = Action::Nav(crate::gui::Nav::Reader(id.clone(), String::new()));
                                        }
                                        if ui.small_button("离线包").clicked() && !id.is_empty() {
                                            action = Action::Offline(id.clone());
                                        }
                                    }
                                });
                            });
                        });
                        ui.separator();
                    }
                });
            }
            "hits" => {
                ui.add_space(10.0);
                ui.group(|ui| {
                    ui.set_width(ui.available_width() - 4.0);
                    ui.label(RichText::new(&title).size(14.0).strong().color(p.text_primary));
                    if !subtitle.is_empty() {
                        ui.label(RichText::new(&subtitle).size(11.0).color(p.text_secondary));
                    }
                    crate::gui::common::vscroll("agent-hits").max_height(260.0).show(ui, |ui| {
                        for hit in card["items"].as_array().into_iter().flatten() {
                            ui.label(RichText::new(format!("第 {} 章 · {}", str_of(&hit["chapterIndex"]), str_of(&hit["chapterTitle"])))
                                .size(12.0).strong().color(p.text_primary));
                            ui.label(RichText::new(str_of(&hit["snippet"])).size(11.0).color(p.text_secondary));
                            if ui.small_button("跳转").clicked() {
                                action = Action::Nav(crate::gui::Nav::Reader(
                                    str_of(&hit["bookId"]), str_of(&hit["chapterId"])));
                            }
                            ui.separator();
                        }
                    });
                });
            }
            "actions" => {
                if let Some(acts) = card["actions"].as_array() {
                    draw_action_chips(ui, p, acts, &mut action);
                }
            }
            _ => {}
        }
    }
    action
}

fn draw_action_chips(ui: &mut egui::Ui, p: &crate::gui::theme::Palette, acts: &[Value], action: &mut Action) {
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for a in acts {
            let label = str_of(&a["label"]);
            let kind = str_of(&a["kind"]);
            let id = str_of(&a["id"]);
            let video = str_of(&a["video"]);
            if ui.add_sized([label.chars().count() as f32 * 13.0 + 24.0, 32.0],
                egui::Button::new(label).fill(p.bg_secondary)).clicked() {
                *action = match kind.as_str() {
                    "book" => Action::Nav(crate::gui::Nav::Book(id)),
                    "read" => Action::Nav(crate::gui::Nav::Reader(id, String::new())),
                    "drama" => Action::Nav(crate::gui::Nav::Drama(id, video)),
                    "drama_home" => Action::Nav(crate::gui::Nav::DramaHome),
                    "shelf" => Action::Nav(crate::gui::Nav::Shelf),
                    "downloads" => Action::Nav(crate::gui::Nav::Downloads),
                    "offline" => Action::Nav(crate::gui::Nav::Offline),
                    "offline_dl" => Action::Offline(id),
                    "settings" => Action::Nav(crate::gui::Nav::Settings),
                    "login" => Action::Login,
                    "open_data" => {
                        let _ = open::that(crate::util::data_dir());
                        Action::None
                    }
                    _ => Action::None,
                };
            }
        }
    });
}

pub struct SettingsPage {
    draft: Value,
    loaded: bool,
    saved: bool,
}

impl Default for SettingsPage {
    fn default() -> Self {
        Self { draft: json!({}), loaded: false, saved: false }
    }
}

impl SettingsPage {
    pub fn reload(&mut self) {
        self.draft = crate::settings::get();
        self.loaded = true;
        self.saved = false;
    }

    pub fn show(&mut self, c: &mut Ctx<'_>) -> Action {
        let p = palette(c.dark);
        let ui = &mut c.ui;
        let mut action = Action::None;
        page_title(ui, &p, "设置");
        if !self.loaded { self.reload(); }

        section_title(ui, &p, "应用数据");
        ui.group(|ui| {
            ui.set_width(ui.available_width() - 4.0);
            muted(ui, &p, "数据目录（沿用旧版位置，启动时自动承接旧书架、设置与离线书）");
            ui.label(RichText::new(str_of(&self.draft["dataDir"])).size(13.0).color(p.text_primary));
            ui.add_space(8.0);
            muted(ui, &p, "下载目录（留空则使用 数据目录/downloads）");
            let mut dl_dir = str_of(&self.draft["downloadDir"]);
            ui.add_sized([ui.available_width() - 8.0, 32.0], egui::TextEdit::singleline(&mut dl_dir).hint_text("留空为默认目录"));
            self.draft["downloadDir"] = json!(dl_dir);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ghost_button(ui, &p, "打开数据目录").clicked() {
                    let _ = open::that(str_of(&self.draft["dataDir"]));
                }
                if ghost_button(ui, &p, "打开下载目录").clicked() {
                    let _ = open::that(crate::settings::download_dir());
                }
                if ghost_button(ui, &p, "打开日志目录").clicked() {
                    let _ = open::that(crate::applog::dir());
                }
            });
            let report = crate::settings::migration_report();
            let sources = report["sources"].as_array().map(|a| a.len()).unwrap_or(0);
            let merged = report["books_merged"].as_i64().unwrap_or(0);
            if sources > 0 || merged > 0 {
                muted(ui, &p, &format!("最近一次迁移：扫描 {sources} 个旧数据位置，合并 {merged} 本书（详见 data/migration-report.json）"));
            }
        });
        ui.add_space(14.0);

        section_title(ui, &p, "外观与搜索");
        ui.group(|ui| {
            ui.set_width(ui.available_width() - 4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("外观");
                for (mode, label) in [("system", "跟随系统"), ("light", "浅色"), ("dark", "深色")] {
                    if ui.selectable_label(crate::store::get_appearance() == mode, label).clicked() {
                        let _ = crate::store::save_appearance(mode);
                    }
                }
            });
            ui.add_space(8.0);
            let mut page_size = self.draft["searchPageSize"].as_i64().unwrap_or(20);
            ui.horizontal(|ui| {
                ui.label("每页搜索条数");
                if ui.add(Slider::new(&mut page_size, 10..=50).step_by(5.0)).changed() {
                    self.draft["searchPageSize"] = json!(page_size);
                }
            });
            let mut font_size = self.draft["fontSize"].as_i64().unwrap_or(19);
            ui.horizontal(|ui| {
                ui.label("阅读字号");
                if ui.add(Slider::new(&mut font_size, 12..=36).step_by(1.0)).changed() {
                    self.draft["fontSize"] = json!(font_size);
                }
            });
            let mut fmt = str_of(&self.draft["downloadFormat"]);
            ui.horizontal(|ui| {
                ui.label("默认下载格式");
                for f in ["txt", "md", "epub"] {
                    if ui.selectable_label(fmt == f, f).clicked() { fmt = f.into(); }
                }
                self.draft["downloadFormat"] = json!(fmt);
            });
            let mut remember = self.draft["downloadRememberDir"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut remember, "下载时记住所选目录，不再逐次询问").changed() {
                self.draft["downloadRememberDir"] = json!(remember);
            }
            let mut offline_only = self.draft["offlineOnly"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut offline_only, "仅离线模式：只读取已下载离线书，不联网").changed() {
                self.draft["offlineOnly"] = json!(offline_only);
            }
            let mut max_ch = self.draft["bookSearchMaxChapters"].as_i64().unwrap_or(500);
            ui.horizontal(|ui| {
                ui.label("书内搜索最多扫描章数");
                if ui.add(Slider::new(&mut max_ch, 50..=1000).step_by(50.0)).changed() {
                    self.draft["bookSearchMaxChapters"] = json!(max_ch);
                }
                ui.label(format!("{max_ch} 章"));
            });
            let mut speed = self.draft["scrollSpeed"].as_f64().unwrap_or(1.0) as f32;
            ui.horizontal(|ui| {
                ui.label("滚轮滚动速度");
                if ui.add(Slider::new(&mut speed, 0.4..=3.0).step_by(0.1)).changed() {
                    self.draft["scrollSpeed"] = json!(speed);
                }
                ui.label(format!("{:.1}×", speed));
            });
        });
        ui.add_space(14.0);

        section_title(ui, &p, "阅读排版（默认）");
        ui.group(|ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut val = str_of(&self.draft["readingMode"]);
            ui.horizontal_wrapped(|ui| {
                ui.label("翻页方式");
                for (k, label) in [("scroll", "滚动"), ("paged", "翻页")] {
                    if ui.selectable_label(val == k, label).clicked() { val = k.into(); }
                }
            });
            self.draft["readingMode"] = json!(val);

            let mut val = str_of(&self.draft["lineHeight"]);
            ui.horizontal_wrapped(|ui| {
                ui.label("行距     ");
                for (k, label) in [("compact", "紧凑"), ("standard", "标准"), ("loose", "宽松")] {
                    if ui.selectable_label(val == k, label).clicked() { val = k.into(); }
                }
            });
            self.draft["lineHeight"] = json!(val);

            let mut val = str_of(&self.draft["paraSpacing"]);
            ui.horizontal_wrapped(|ui| {
                ui.label("段距     ");
                for (k, label) in [("compact", "紧凑"), ("standard", "标准"), ("loose", "宽松")] {
                    if ui.selectable_label(val == k, label).clicked() { val = k.into(); }
                }
            });
            self.draft["paraSpacing"] = json!(val);

            let mut indent = self.draft["indent"].as_bool().unwrap_or(true);
            ui.horizontal_wrapped(|ui| {
                ui.label("段首缩进");
                if ui.selectable_label(indent, "空两字").clicked() { indent = true; }
                if ui.selectable_label(!indent, "顶格").clicked() { indent = false; }
            });
            self.draft["indent"] = json!(indent);

            let mut val = str_of(&self.draft["pageWidth"]);
            ui.horizontal_wrapped(|ui| {
                ui.label("页面宽度");
                for (k, label) in [("narrow", "窄"), ("medium", "中"), ("wide", "宽"), ("full", "满屏")] {
                    if ui.selectable_label(val == k, label).clicked() { val = k.into(); }
                }
            });
            self.draft["pageWidth"] = json!(val);

            let mut val = str_of(&self.draft["fontFamily"]);
            ui.horizontal_wrapped(|ui| {
                ui.label("正文字体");
                for (k, label) in [("serif", "宋体"), ("sans", "黑体"), ("kai", "楷体")] {
                    if ui.selectable_label(val == k, label).clicked() { val = k.into(); }
                }
            });
            self.draft["fontFamily"] = json!(val);

            let mut val = str_of(&self.draft["readerTheme"]);
            ui.horizontal_wrapped(|ui| {
                ui.label("阅读主题");
                for (k, label) in [
                    ("system", "跟随应用"), ("ivory", "象牙"), ("paper", "纸张"),
                    ("sepia", "羊皮纸"), ("green", "护眼绿"), ("mist", "雾蓝"),
                    ("night", "夜间"), ("ink", "墨黑"),
                ] {
                    if ui.selectable_label(val == k, label).clicked() { val = k.into(); }
                }
            });
            self.draft["readerTheme"] = json!(val);
        });
        ui.add_space(14.0);

        section_title(ui, &p, "MCP 服务（供外部 AI 客户端调用）");
        ui.group(|ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut enabled = self.draft["mcpEnabled"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut enabled, "启用本地 MCP HTTP 服务（127.0.0.1）").changed() {
                self.draft["mcpEnabled"] = json!(enabled);
            }
            let mut port = str_of(&self.draft["mcpPort"]);
            if port.is_empty() { port = "3333".into(); }
            ui.horizontal(|ui| {
                ui.label("监听端口");
                ui.add_sized([100.0, 30.0], egui::TextEdit::singleline(&mut port));
            });
            self.draft["mcpPort"] = json!(port);
            muted(ui, &p, "协议：MCP Streamable HTTP（JSON-RPC 2.0），地址 http://127.0.0.1:<端口>/mcp；提供搜索、详情、目录、正文、书架、下载、短剧等工具。也可用 --mcp 参数以 stdio 模式独立启动。");
            if ghost_button(ui, &p, "复制 MCP 客户端配置").clicked() {
                ui.ctx().copy_text(format!(
                    "{{\"mcpServers\":{{\"fanqie-desktop\":{{\"url\":\"http://127.0.0.1:{}/mcp\"}}}}}}",
                    port
                ));
            }
        });
        ui.add_space(14.0);

        section_title(ui, &p, "Agent（可选）");
        ui.group(|ui| {
            ui.set_width(ui.available_width() - 4.0);
            let mut base = str_of(&self.draft["agentBaseUrl"]);
            let mut key = str_of(&self.draft["agentApiKey"]);
            let mut model = str_of(&self.draft["agentModel"]);
            ui.horizontal(|ui| {
                ui.label("接口地址");
                ui.add_sized([300.0, 30.0], egui::TextEdit::singleline(&mut base));
            });
            ui.horizontal(|ui| {
                ui.label("API Key ");
                ui.add_sized([300.0, 30.0], egui::TextEdit::singleline(&mut key).password(true));
            });
            ui.horizontal(|ui| {
                ui.label("模型     ");
                ui.add_sized([300.0, 30.0], egui::TextEdit::singleline(&mut model));
            });
            self.draft["agentBaseUrl"] = json!(base);
            self.draft["agentApiKey"] = json!(key);
            self.draft["agentModel"] = json!(model);
            muted(ui, &p, "留空 API Key 即使用内置本地意图 Agent；填写后启用 10 个工具的多步调用。");
        });
        ui.add_space(14.0);

        ui.horizontal(|ui| {
            if primary_button(ui, &p, "保存设置").clicked() {
                match crate::settings::patch(self.draft.clone()) {
                    Ok(_) => {
                        self.saved = true;
                        crate::mcp::start_http_if_enabled();
                        action = Action::Toast("设置已保存".into());
                    }
                    Err(e) => action = Action::Toast(format!("保存失败：{e}")),
                }
            }
            if self.saved {
                ui.label(RichText::new("已保存").color(p.accent));
            }
            if crate::gate::logged_in() {
                if ghost_button(ui, &p, "退出番茄账号").clicked() {
                    crate::runtime_block_on(crate::account::logout());
                    action = Action::Toast("已退出登录".into());
                }
            } else if ghost_button(ui, &p, "登录番茄账号").clicked() {
                *c.login_open = true;
            }
        });
        if let Action::None = action {
            crate::gui::pages::action_from_login(c.login_open)
        } else {
            action
        }
    }
}

pub struct LoginModal {
    qr: AsyncVal<Value>,
    qr_image: String,
    token: String,
    status: String,
    poll_tick: u64,
}

impl Default for LoginModal {
    fn default() -> Self {
        Self {
            qr: AsyncVal::new(),
            qr_image: String::new(),
            token: String::new(),
            status: "正在获取二维码…".into(),
            poll_tick: 0,
        }
    }
}

impl LoginModal {
    pub fn reset(&mut self) {
        self.qr.reset();
        self.qr_image.clear();
        self.token.clear();
        self.status = "正在获取二维码…".into();
        self.poll_tick = 0;
    }

    pub fn show(&mut self, ctx: &egui::Context, dark: bool, open: &mut bool) -> bool {
        if !*open {
            return false;
        }
        let p = palette(dark);
        let mut logged_in = false;
        egui::Window::new("登录番茄账号")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(340.0)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new("请用番茄小说 App 扫码登录").size(15.0).strong());
                    ui.add_space(6.0);
                    ui.label(RichText::new("解锁「新上架」「发现好书」、云书架与完整正文").size(12.0).color(p.text_secondary));
                    ui.add_space(12.0);
                });
                if self.token.is_empty() {
                    if let Some(res) = self.qr.poll(|| async move { crate::account::get_qrcode().await }) {
                        match res {
                            Ok(v) => {
                                self.token = str_of(&v["token"]);
                                self.qr_image = str_of(&v["image"]);
                                self.status = "等待扫码…".into();
                            }
                            Err(e) => self.status = format!("获取二维码失败：{e}"),
                        }
                    }
                }
                let img = self.qr_image.clone();
                if !img.is_empty() {
                    if let Some(bytes) = base64::Engine::decode(
                        &base64::engine::general_purpose::STANDARD,
                        img.trim_start_matches("data:image/png;base64,"),
                    ).ok() {
                        if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                            let rgba = dyn_img.to_rgba8();
                            let color = egui::ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            );
                            let tex = ctx.load_texture("login-qr", color, egui::TextureOptions::LINEAR);
                            ui.vertical_centered(|ui| {
                                ui.add(
                                    egui::Image::from_texture((
                                        tex.id(),
                                        Vec2::new(rgba.width() as f32, rgba.height() as f32),
                                    ))
                                    .fit_to_exact_size(Vec2::new(200.0, 200.0))
                                    .corner_radius(CornerRadius::same(8)),
                                );
                            });
                        }
                    }
                }
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(&self.status).size(13.0).color(p.text_secondary));
                    ui.add_space(12.0);
                    if ghost_button(ui, &p, "关闭").clicked() {
                        *open = false;
                    }
                });
                if !self.token.is_empty() {
                    self.poll_tick += 1;
                    if self.poll_tick % 15 == 1 {
                        let token = self.token.clone();
                        let r = crate::runtime_block_on(crate::account::check_qrcode(&token));
                        match r {
                            Ok(v) => match str_of(&v["status"]).as_str() {
                                "success" => {
                                    self.status = "登录成功".into();
                                    logged_in = true;
                                    *open = false;
                                }
                                "scanned" => self.status = "已扫码，请在手机上确认…".into(),
                                "expired" => {
                                    self.status = "二维码已过期，请重新获取".into();
                                    self.token.clear();
                                    self.qr.reset();
                                }
                                _ => self.status = "等待扫码…".into(),
                            },
                            Err(e) => self.status = format!("查询状态失败：{e}"),
                        }
                    }
                }
            });
        logged_in
    }
}

/// 下载前确认弹窗：先询问保存位置与格式，可勾选「记住该目录，下次不再询问」
#[derive(Default)]
pub struct DownloadPrompt {
    pub open: bool,
    pub book_id: String,
    pub dir: String,
    pub format: String,
    pub remember: bool,
}

impl DownloadPrompt {
    pub fn ask(&mut self, book_id: &str) {
        self.book_id = book_id.to_string();
        self.dir = crate::settings::get_str("downloadDir");
        if self.dir.is_empty() {
            self.dir = crate::settings::download_dir().to_string_lossy().to_string();
        }
        self.format = crate::settings::get_str("downloadFormat");
        if self.format.is_empty() {
            self.format = "txt".into();
        }
        self.remember = crate::settings::get_bool("downloadRememberDir", false);
        self.open = true;
    }

    /// 返回 Some(提示文本) 表示已确认或取消
    pub fn show(&mut self, ctx: &egui::Context, dark: bool) -> Option<String> {
        if !self.open {
            return None;
        }
        let p = palette(dark);
        let mut result = None;
        egui::Window::new("下载小说到本地")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label(RichText::new(format!("书号：{}", self.book_id)).size(13.0).color(p.text_secondary));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label("保存格式");
                    for f in ["txt", "md", "epub"] {
                        if ui.selectable_label(self.format == f, f.to_uppercase()).clicked() {
                            self.format = f.into();
                        }
                    }
                });
                ui.add_space(10.0);
                ui.label("保存位置");
                ui.add_sized([ui.available_width(), 34.0], egui::TextEdit::singleline(&mut self.dir));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add_sized([100.0, 30.0], egui::Button::new("打开目录")).clicked() {
                        let d = if self.dir.trim().is_empty() {
                            crate::settings::download_dir()
                        } else {
                            std::path::PathBuf::from(self.dir.trim())
                        };
                        let _ = std::fs::create_dir_all(&d);
                        let _ = open::that(d);
                    }
                    ui.checkbox(&mut self.remember, "记住此目录，下次不再询问");
                });
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, &p, "开始下载").clicked() {
                        let dir = self.dir.trim().to_string();
                        if self.remember {
                            let _ = crate::settings::patch(json!({
                                "downloadDir": dir,
                                "downloadFormat": self.format,
                                "downloadRememberDir": true,
                            }));
                        }
                        let book = self.book_id.clone();
                        let fmt = self.format.clone();
                        let api = crate::api();
                        crate::spawn_bg(async move {
                            match crate::download::start(api, &book, &fmt, &dir, 0, 0).await {
                                Ok(_) => crate::applog!("下载任务已创建：{book} ({fmt})"),
                                Err(e) => crate::applog!("下载创建失败：{e}"),
                            }
                        });
                        self.open = false;
                        result = Some("已开始后台下载".into());
                    }
                    if ghost_button(ui, &p, "取消").clicked() {
                        self.open = false;
                        result = Some(String::new());
                    }
                });
            });
        result
    }
}

trait OrEmpty {
    fn or_else(self, fallback: impl FnOnce() -> String) -> String;
}
impl OrEmpty for String {
    fn or_else(self, fallback: impl FnOnce() -> String) -> String {
        if self.is_empty() { fallback() } else { self }
    }
}
