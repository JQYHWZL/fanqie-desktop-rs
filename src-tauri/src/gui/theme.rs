//! 与原版完全一致的暖调象牙白 / 暖炭灰视觉系统（Claude 风格 + 陶土橙强调色）。

use egui::{Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, Style, Visuals};

pub struct Palette {
    pub bg_primary: Color32,
    pub bg_secondary: Color32,
    pub bg_card: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub border: Color32,
    pub hover_bg: Color32,
    pub active_bg: Color32,
    pub hover_fill: Color32,
    pub active_fill: Color32,
    pub danger: Color32,
}

fn hex(h: &str) -> Color32 {
    let v = u32::from_str_radix(h.trim_start_matches('#'), 16).unwrap_or(0xFAF9F5);
    Color32::from_rgb(((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8)
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg_primary: hex("#262624"),
            bg_secondary: hex("#1F1E1D"),
            bg_card: hex("#30302E"),
            text_primary: hex("#E8E6DC"),
            text_secondary: hex("#9C9A92"),
            accent: hex("#D97757"),
            accent_hover: hex("#E38A6D"),
            accent_soft: Color32::from_rgba_premultiplied(217, 119, 87, 40),
            on_accent: hex("#FFFFFF"),
            border: hex("#3A3936"),
            hover_bg: Color32::from_rgba_premultiplied(255, 255, 255, 13),
            active_bg: Color32::from_rgba_premultiplied(255, 255, 255, 20),
            hover_fill: hex("#2B2A28"),
            active_fill: hex("#343330"),
            danger: hex("#E5796A"),
        }
    } else {
        Palette {
            bg_primary: hex("#FAF9F5"),
            bg_secondary: hex("#F0EEE6"),
            bg_card: hex("#E8E6DC"),
            text_primary: hex("#3D3929"),
            text_secondary: hex("#78766D"),
            accent: hex("#C96442"),
            accent_hover: hex("#B4583A"),
            accent_soft: Color32::from_rgba_premultiplied(201, 100, 66, 30),
            on_accent: hex("#FFFFFF"),
            border: hex("#E3E0D5"),
            hover_bg: Color32::from_rgba_premultiplied(61, 57, 41, 13),
            active_bg: Color32::from_rgba_premultiplied(61, 57, 41, 20),
            hover_fill: hex("#EAE7DE"),
            active_fill: hex("#E3E0D5"),
            danger: hex("#B5412F"),
        }
    }
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let candidates = [
        #[cfg(windows)]
        "C:\\Windows\\Fonts\\Deng.ttf",
        #[cfg(windows)]
        "C:\\Windows\\Fonts\\simhei.ttf",
        #[cfg(windows)]
        "C:\\Windows\\Fonts\\msyh.ttc",
        #[cfg(target_os = "macos")]
        "/System/Library/Fonts/PingFang.ttc",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(_) = std::panic::catch_unwind(|| {
                let _: std::sync::Arc<FontData> = FontData::from_owned(bytes.clone()).into();
            }) {
                fonts.font_data.insert("CJK".to_owned(), FontData::from_owned(bytes).into());
                if let Some(p) = fonts.families.get_mut(&FontFamily::Proportional) {
                    p.insert(0, "CJK".to_owned());
                }
                if let Some(m) = fonts.families.get_mut(&FontFamily::Monospace) {
                    m.insert(0, "CJK".to_owned());
                }
                ctx.set_fonts(fonts);
                return;
            }
        }
    }
}

pub fn apply_style(ctx: &Context, dark: bool) {
    let p = palette(dark);
    let mut style = Style::default();
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.dark_mode = dark;
    v.override_text_color = Some(p.text_primary);
    v.window_fill = p.bg_primary;
    v.panel_fill = p.bg_primary;
    v.faint_bg_color = p.bg_secondary;
    v.extreme_bg_color = p.bg_card;
    v.code_bg_color = p.bg_secondary;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = egui::Stroke::new(1.0, p.accent);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.bg_fill = p.bg_card;
        w.weak_bg_fill = p.bg_secondary;
        w.bg_stroke = egui::Stroke::new(1.0, p.border);
        w.corner_radius = CornerRadius::same(8);
        w.fg_stroke = egui::Stroke::new(1.0, p.text_primary);
    }
    v.widgets.hovered.bg_fill = p.hover_bg;
    v.widgets.active.bg_fill = p.active_bg;
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0, p.accent);
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, p.border);
    style.visuals = v;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.window_margin = egui::Margin::same(16);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    ctx.set_style(style);
}

/// 阅读器主题配色，与原版 CSS 的 reader-theme 变量一致
pub struct ReaderPalette {
    pub bg: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub border: Color32,
    pub accent_soft: Color32,
}

pub fn reader_palette(name: &str, dark: bool) -> ReaderPalette {
    let (bg, text, secondary, border) = match name {
        "paper" => ("#F0EEE6", "#3D3929", "#78766D", "#DCD8CB"),
        "sepia" => ("#F4ECD8", "#5B4636", "#7A6553", "#DDCFAF"),
        "green" => ("#CCE8CF", "#2E3B2F", "#5A6B5B", "#ABCDAF"),
        "mist" => ("#DCE4EC", "#2F3A45", "#5E6A76", "#BDC9D5"),
        "night" => ("#262624", "#E8E6DC", "#9C9A92", "#3A3936"),
        "ink" => ("#000000", "#B8B6AE", "#7A7872", "#262626"),
        "ivory" | "light" => ("#FAF9F5", "#3D3929", "#78766D", "#E3E0D5"),
        _ => if dark { ("#262624", "#E8E6DC", "#9C9A92", "#3A3936") }
             else { ("#FAF9F5", "#3D3929", "#78766D", "#E3E0D5") },
    };
    ReaderPalette {
        bg: hex(bg), text: hex(text), secondary: hex(secondary), border: hex(border),
        accent_soft: hex("#EAD9CF"),
    }
}
