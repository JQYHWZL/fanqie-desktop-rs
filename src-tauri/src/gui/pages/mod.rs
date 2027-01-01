pub mod home;
pub mod offline;
pub mod reading;
pub mod tools;

use egui::Ui;
use serde_json::Value;

use crate::gui::common::{AsyncVal, CoverCache};
use crate::gui::Nav;
use crate::util::str_of;

pub enum Action {
    None,
    Nav(Nav),
    Login,
    Download(String),
    Offline(String),
    Toast(String),
}

impl Default for Action {
    fn default() -> Self {
        Self::None
    }
}

pub struct Ctx<'a> {
    pub ui: &'a mut Ui,
    pub covers: &'a mut CoverCache,
    pub dark: bool,
    pub login_open: &'a mut bool,
    pub media: Option<&'a mut crate::gui::media::NativePlayer>,
}

impl<'a> Ctx<'a> {
    pub fn palette(&self) -> crate::gui::theme::Palette {
        crate::gui::theme::palette(self.dark)
    }
}

pub fn books_of(v: &Value) -> Vec<Value> {
    v["books"]
        .as_array()
        .or_else(|| v["data"]["books"].as_array())
        .map(|a| a.clone())
        .unwrap_or_default()
}

pub fn first_id(v: &Value, keys: &[&str]) -> String {
    for k in keys {
        let s = str_of(&v[*k]);
        if !s.is_empty() {
            return s;
        }
    }
    String::new()
}

pub fn fmt_count(v: &Value) -> String {
    let s = str_of(v);
    if s.is_empty() || s == "0" {
        return String::new();
    }
    if let Ok(n) = s.parse::<f64>() {
        if n >= 10000.0 {
            return format!("{:.1}万", n / 10000.0);
        }
    }
    s
}

pub fn action_nav(nav: Nav) -> Action {
    Action::Nav(nav)
}

pub fn action_from_login(login: &mut bool) -> Action {
    if *login {
        *login = false;
        Action::Login
    } else {
        Action::None
    }
}

pub fn poll_res<T>(v: &mut AsyncVal<T>) -> Option<Result<T, String>> {
    // 占位，实际页面直接调用 poll
    let _ = v;
    None
}
