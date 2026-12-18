use crate::Label;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn active() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Employee {
    pub name: Label,
    pub photo: String,
    pub role: String,
    pub contact: String,
    pub hire_date: String,
    pub end_date: String,
    pub custom: BTreeMap<String, String>,
    #[serde(default = "active")]
    pub active: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Salary {
    pub effective: String,
    pub amount: i64,
    pub frequency: String,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Reward {
    pub day: String,
    pub amount: i64,
    pub kind: String,
    pub reason: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Workday {
    pub date: String,
    pub minutes: i64,
    pub scheduled: i64,
    pub late: i64,
    pub absent: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq, Eq)]
pub struct Pay {
    pub regular: i64,
    pub overtime: i64,
    pub overtime_minutes: i64,
    pub minutes: i64,
    pub days: i64,
    pub late: i64,
    pub absences: i64,
    pub bonus: i64,
    pub commission: i64,
    pub deduction: i64,
    pub gross: i64,
    pub net: i64,
}
