use crate::bridge;
use leptos::prelude::*;
use pos_i18n::Locale;
use serde_json::{Value, json};

pub struct Model {
    pub boot: Value,
    pub locale: Locale,
    pub wizard: Value,
    pub step: usize,
    pub page: String,
    pub data: Value,
    pub config: Value,
    pub filter: Value,
    pub cart: pos_shared::Cart,
    pub saved_status: String,
    pub cart_currency: Value,
}
impl Default for Model {
    fn default() -> Self {
        Self {
            boot: Value::Null,
            locale: Locale::new("en", &Value::Null, &Value::Null),
            wizard: json!({"code":"IQD","symbol":"د.ع","decimals":0,"language":"en","business_mode":"retail"}),
            step: 0,
            page: "dashboard".into(),
            data: Value::Null,
            config: Value::Null,
            filter: json!({}),
            cart: Default::default(),
            saved_status: String::new(),
            cart_currency: Value::Null,
        }
    }
}

impl Model {
    pub fn signed_in(&self) -> bool {
        !self.boot["user"].is_null()
    }
    pub fn retail(&self) -> bool {
        self.config["business_mode"] != "restaurant"
    }
    pub fn can(&self, permission: &str) -> bool {
        let role = &self.boot["user"]["role"];
        role["owner"] == true || array(&role["permissions"]).iter().any(|v| v == permission)
    }
    pub fn t(&self, key: &str) -> String {
        self.locale.t(key)
    }
    pub fn name(&self, value: &Value) -> String {
        self.locale.name(value)
    }
    pub fn apply_locale(&mut self) {
        self.locale = Locale::new(
            text(&self.boot["language"]),
            &self.boot["languages"],
            &self.boot["appearance"],
        );
        bridge::set_theme(
            &self.locale.code,
            self.locale.rtl,
            text(&self.boot["theme"]),
            &self.boot["appearance"].to_string(),
        );
    }
    pub fn error(&self, key: &str) -> String {
        if self.locale.words.contains_key(key) {
            self.t(key)
        } else {
            self.t("invalid")
        }
    }
}

pub fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn scalar(v: &Value) -> String {
    if v.is_null() {
        String::new()
    } else if let Some(s) = v.as_str() {
        s.to_owned()
    } else {
        v.to_string()
    }
}
pub fn number(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| text(v).parse().ok())
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
pub struct Ui {
    pub model: RwSignal<Model>,
    pub modal: RwSignal<Value>,
    pub busy: RwSignal<bool>,
    pub message: RwSignal<String>,
    pub success: RwSignal<String>,
}
impl Ui {
    pub fn new() -> Self {
        Self {
            model: RwSignal::new(Model::default()),
            modal: RwSignal::new(Value::Null),
            busy: RwSignal::new(false),
            message: RwSignal::new(String::new()),
            success: RwSignal::new(String::new()),
        }
    }
    pub fn show(self, modal: Value) {
        self.message.set(String::new());
        self.modal.set(modal);
        bridge::dialog(true);
    }
    pub fn close(self) {
        bridge::dialog(false);
        self.modal.set(Value::Null);
        self.message.set(String::new());
    }
    pub fn notify(self, key: &str) {
        let label = self.model.with_untracked(|m| m.t(key));
        self.success.set(label.clone());
        set_timeout(
            move || {
                if self.success.get_untracked() == label {
                    self.success.set(String::new());
                }
            },
            std::time::Duration::from_millis(2800),
        );
    }
    pub fn load(self, boot: Value) {
        self.close();
        self.model.update(|m| {
            if boot["configured"] == true {
                m.wizard = Value::Null;
            }
            if boot["user"].is_null() && boot["locked"] != true {
                *m = Model::default();
            }
            m.boot = boot;
            m.apply_locale();
        });
        if !self.model.with_untracked(Model::signed_in) {
            bridge::focus(".signin-form [name=secret]");
        }
    }
}

impl Model {
    pub fn tab<'a>(&'a self, default: &'a str) -> &'a str {
        self.filter["tab"].as_str().unwrap_or(default)
    }
    pub fn records<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Value> {
        array(&self.config["records"])
            .iter()
            .filter(move |r| r["kind"] == kind)
    }
    pub fn find(&self, id: i64) -> &Value {
        array(&self.config["records"])
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or(&Value::Null)
    }
    pub fn label(&self, id: &Value) -> String {
        if number(id) > 0 && id == &self.config["retail_type"] {
            return self.t("retail_sale");
        }
        self.name(&self.find(number(id))["data"]["name"])
    }
    pub fn base(&self) -> &Value {
        &self.find(number(&self.config["base"]))["data"]
    }
    pub fn decimals(&self) -> u8 {
        number(&self.base()["decimals"]) as u8
    }
    pub fn money(&self, n: i64) -> String {
        self.locale.money(n, self.base())
    }
    pub fn items(&self) -> &[Value] {
        array(&self.data["rows"])
    }
    pub fn options(&self, kind: &str, blank: bool) -> Vec<(String, String)> {
        let mut result = Vec::new();
        if blank {
            result.push(("".into(), self.t("none")));
        }
        result.extend(
            self.records(kind)
                .map(|r| (scalar(&r["id"]), self.name(&r["data"]["name"]))),
        );
        result
    }
    pub fn timestamp(&self, value: &Value) -> String {
        if value.is_null() {
            return String::new();
        }
        let value = bridge::local_time(number(value) as f64);
        format!(
            "{} {}",
            self.locale.date(&value[..10]),
            self.locale.digits(&value[11..])
        )
    }
}

pub fn parse(v: &Value, decimals: u8) -> Result<i64, String> {
    if v.is_null() || text(v).trim().is_empty() && !v.is_number() {
        return Ok(0);
    }
    pos_core::parse_amount(&scalar(v), decimals).ok_or_else(|| "amount_invalid".into())
}
pub fn optional_id(v: &Value) -> Value {
    let id = number(v);
    if id == 0 { Value::Null } else { json!(id) }
}
