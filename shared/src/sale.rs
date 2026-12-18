use crate::{Currency, Label, Tax};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reduction {
    pub mode: String,
    pub amount: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub subtotal: i64,
    pub discounts: i64,
    pub tax: i64,
    pub total: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Line {
    pub item: i64,
    pub name: Label,
    pub category: Option<i64>,
    pub quantity: i64,
    pub price: i64,
    pub note: String,
    pub track: bool,
    pub tax: Tax,
    pub discount: Reduction,
    /// A saved line is linked to its original database snapshot by position.
    pub source: Option<usize>,
    /// Exact shares of already-rounded discounts and taxes after a split or merge.
    pub carried: Option<Totals>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cart {
    pub token: String,
    pub id: i64,
    pub revision: i64,
    pub order_type: i64,
    pub table_id: Option<i64>,
    pub number: Option<i64>,
    pub customer: String,
    pub currency: i64,
    pub discount: Reduction,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bill {
    pub totals: Totals,
    pub lines: Vec<Totals>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tender {
    pub method: i64,
    pub amount: i64,
    pub tendered: i64,
    #[serde(default)]
    pub share: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checkout {
    pub cart: Cart,
    pub mode: String,
    pub expected_total: i64,
    #[serde(default)]
    pub payments: Vec<Tender>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Sale {
    pub cart: Cart,
    pub status: String,
    pub currency: Currency,
    pub bill: Bill,
    pub payments: Vec<Tender>,
    pub refunded: i64,
    pub created_at: i64,
    pub paid_at: Option<i64>,
    pub operator: String,
    pub table_name: Label,
    pub type_name: Label,
}
