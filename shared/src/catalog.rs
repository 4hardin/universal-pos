use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Label {
    pub en: String,
    pub ar: String,
}

impl Label {
    pub fn both(name: &str) -> Self {
        Self {
            en: name.to_owned(),
            ar: name.to_owned(),
        }
    }
    pub fn new(en: &str, ar: &str) -> Self {
        Self {
            en: en.into(),
            ar: ar.into(),
        }
    }
}

fn enabled() -> bool {
    true
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Currency {
    pub name: Label,
    pub code: String,
    pub symbol: String,
    pub position: String,
    pub decimals: u8,
    pub rate: i64,
    #[serde(default = "enabled")]
    pub active: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Item {
    pub name: Label,
    pub sku: String,
    pub barcode: String,
    pub description: Label,
    pub category: Option<i64>,
    pub tax: Option<i64>,
    pub cost: i64,
    pub prices: BTreeMap<String, i64>,
    pub stock: i64,
    pub low: i64,
    pub track: bool,
    #[serde(default = "enabled")]
    pub active: bool,
    pub photos: Vec<String>,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Category {
    pub name: Label,
    pub parent: Option<i64>,
    pub color: String,
    pub icon: String,
    #[serde(default = "enabled")]
    pub active: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Tax {
    pub name: Label,
    pub bps: i64,
    pub inclusive: bool,
    #[serde(default = "enabled")]
    pub active: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Discount {
    pub name: Label,
    pub mode: String,
    pub amount: i64,
    #[serde(default = "enabled")]
    pub active: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Method {
    pub name: Label,
    pub cash: bool,
    #[serde(default = "enabled")]
    pub active: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub name: Label,
    pub logo: String,
    pub address: Label,
    pub contact: Label,
    pub tax_number: Label,
    pub header: Label,
    pub footer: Label,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub theme: String,
    pub accent: String,
    pub digits: String,
    pub date_format: String,
    pub reduce_motion: bool,
    pub columns: u8,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub idle_minutes: u64,
    pub backup_hours: u64,
    pub receipt_language: String,
    pub receipt_width: u16,
    pub kitchen: bool,
    pub printer: String,
    pub destination: String,
    pub autostart: bool,
    pub overtime_bps: i64,
    pub day_minutes: i64,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OrderType {
    pub name: Label,
    pub service: String,
    #[serde(default = "enabled")]
    pub active: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Area {
    pub name: Label,
    #[serde(default = "enabled")]
    pub active: bool,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DiningTable {
    pub name: Label,
    pub area: i64,
    pub seats: i64,
    pub x: i64,
    pub y: i64,
    pub merged_into: Option<i64>,
    #[serde(default = "enabled")]
    pub active: bool,
}
