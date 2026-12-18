use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const PERMISSIONS: &[&str] = &[
    "sell",
    "items",
    "prices",
    "discounts",
    "refunds",
    "voids",
    "transfers",
    "moves",
    "tables",
    "reports",
    "employees",
    "payroll",
    "users",
    "settings",
    "audit",
    "backup",
];

#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    pub discount_bps: Option<i64>,
    pub refund: Option<i64>,
    pub daily_cash: Option<i64>,
    pub daily_voids: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Role {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub permissions: BTreeSet<String>,
    #[serde(default)]
    pub owner: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Actor {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub language: String,
    pub theme: String,
    pub role: Role,
    pub limits: Limits,
    pub enabled: bool,
    pub has_pin: bool,
}
impl Actor {
    pub fn can(&self, permission: &str) -> bool {
        self.role.owner || self.role.permissions.contains(permission)
    }
}

#[derive(Deserialize)]
pub struct UserEdit {
    #[serde(default)]
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role_id: i64,
    pub language: String,
    pub theme: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub pin: Option<String>,
    #[serde(default)]
    pub limits: Limits,
    pub enabled: bool,
}

#[derive(Deserialize)]
pub struct Setup {
    pub username: String,
    pub display_name: String,
    pub password: String,
    #[serde(default)]
    pub pin: Option<String>,
    pub language: String,
    pub business: String,
    pub code: String,
    pub symbol: String,
    pub decimals: u8,
    #[serde(default)]
    pub table: String,
    #[serde(default)]
    pub item: String,
    #[serde(default)]
    pub price: i64,
}
