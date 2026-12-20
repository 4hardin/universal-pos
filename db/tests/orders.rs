mod common;
use common::{first_run, start};
use pos_db::Register;
use pos_shared::{Cart, Line, Sale};
use serde_json::{Value, json};

struct Fixture {
    db: Register,
    _dir: tempfile::TempDir,
    dine: i64,
    take: i64,
    table: i64,
    second: i64,
    currency: i64,
    item: i64,
    cash: i64,
    card: i64,
}
impl Fixture {
    async fn start() -> Self {
        let (dir, db) = start().await;
        let cfg = db.request("config", json!({})).await.unwrap();
        let records = cfg["records"].as_array().unwrap();
        let key = |kind: &str, field: &str, value: Value| {
            records
                .iter()
                .find(|r| r["kind"] == kind && r["data"][field] == value)
                .unwrap()["id"]
                .as_i64()
                .unwrap()
        };
        let area = key("area", "active", json!(true));
        let mut tables = Vec::new();
        for name in ["A", "B"] {
            let result=db.request("record_save",json!({"kind":"table","data":{"area":area,"name":{"en":name},"seats":4,"active":true}})).await.unwrap();
            tables.push(result["id"].as_i64().unwrap());
        }
        let item=db.request("record_save",json!({"kind":"item","data":{"name":{"en":"Book"},"stock":9,"track":true,"prices":{"IQD":1250}}})).await.unwrap();
        Self {
            db,
            _dir: dir,
            dine: key("order_type", "service", json!("dine_in")),
            take: key("order_type", "service", json!("takeaway")),
            table: tables[0],
            second: tables[1],
            item: item["id"].as_i64().unwrap(),
            currency: cfg["base"].as_i64().unwrap(),
            cash: key("method", "cash", json!(true)),
            card: key("method", "cash", json!(false)),
        }
    }
    fn cart(&self, table: Option<i64>, qty: i64) -> Cart {
        Cart {
            token: format!("receipt-{}-{qty}", table.unwrap_or(0)),
            order_type: if table.is_some() {
                self.dine
            } else {
                self.take
            },
            currency: self.currency,
            table_id: table,
            lines: vec![Line {
                item: self.item,
                quantity: qty,
                price: 1250,
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    fn checkout(&self, cart: &Cart, mode: &str) -> Value {
        let amount = pos_core::calculate(cart).unwrap().totals.total;
        let payments = if mode == "paid" {
            json!([{"method":self.cash,"amount":amount,"tendered":amount+250}])
        } else {
            json!([])
        };
        json!({"cart":cart,"mode":mode,"payments":payments,"expected_total":amount})
    }
    async fn submit(&self, cart: &Cart, mode: &str) -> Sale {
        serde_json::from_value(
            self.db
                .request("checkout", self.checkout(cart, mode))
                .await
                .unwrap(),
        )
        .unwrap()
    }
    async fn available(&self) -> i64 {
        self.db
            .request("record", json!({"kind":"item","id":self.item}))
            .await
            .unwrap()["data"]["stock"]
            .as_i64()
            .unwrap()
    }
}

#[tokio::test]
async fn dine_in_add_items_and_split_tenders() {
    let f = Fixture::start().await;
    let mut open = f.submit(&f.cart(Some(f.table), 2), "open").await;
    assert_eq!(f.available().await, 7);
    assert_eq!(
        f.db.request("checkout", f.checkout(&f.cart(Some(f.table), 1), "open"))
            .await
            .unwrap_err()
            .to_string(),
        "table_busy"
    );
    open.cart.lines[0].quantity += 1;
    let mut input = f.checkout(&open.cart, "paid");
    input["payments"] = json!([{"method":f.cash,"amount":1750,"tendered":2000},{"method":f.card,"amount":2000,"tendered":2000}]);
    let paid = f.db.request("checkout", input.clone()).await.unwrap();
    assert_eq!(paid["bill"]["totals"]["total"], 3750);
    assert_eq!(f.available().await, 6);
    assert!(f.db.request("checkout", input).await.is_err());
    assert_eq!(f.available().await, 6);
    assert_eq!(
        f.db.request("config", json!({})).await.unwrap()["occupied"],
        json!({})
    );
}

#[tokio::test]
async fn takeaway_retry_rollback_refund_and_reopen() {
    let f = Fixture::start().await;
    let mut failed = f.checkout(&f.cart(None, 2), "paid");
    failed["payments"][0]["amount"] = json!(123);
    assert!(f.db.request("checkout", failed).await.is_err());
    assert_eq!(f.available().await, 9);
    let a = f.submit(&f.cart(None, 2), "paid").await;
    let retry = f.submit(&f.cart(None, 2), "paid").await;
    assert_eq!(a.cart.number, Some(1));
    assert_eq!(a.cart.id, retry.cart.id);
    assert_eq!(f.available().await, 7);
    let input = json!({"id":a.cart.id,"revision":1,"method":f.cash,"amount":2500,"reason":"Returned","restock":true});
    assert_eq!(
        f.db.request("refund", input.clone()).await.unwrap()["status"],
        "refunded"
    );
    assert!(f.db.request("refund", input).await.is_err());
    assert_eq!(f.available().await, 9);
    let id = a.cart.id;
    f.db.pool.close().await;
    drop(f.db);
    let db = Register::open(f._dir.path()).await.unwrap();
    let owner = first_run();
    db.request("login", json!({"user_id":1,"secret":owner["pin"]}))
        .await
        .unwrap();
    assert_eq!(
        db.request("sale", json!({"id":id})).await.unwrap()["refunded"],
        2500
    );
}

#[tokio::test]
async fn transfer_split_merge_and_void_preserve_stock_and_totals() {
    let f = Fixture::start().await;
    let original = f.submit(&f.cart(Some(f.table), 3), "open").await;
    let id = original.cart.id;
    let take =
        f.db.request(
            "transfer",
            json!({"mode":"move","id":id,"revision":1,"order_type":f.take,"table_id":null}),
        )
        .await
        .unwrap();
    assert_eq!(take["cart"]["number"], 1);
    assert_eq!(take["bill"]["totals"]["total"], 3750);
    assert!(take["cart"]["table_id"].is_null());
    assert_eq!(f.available().await, 6);
    f.db.request(
        "transfer",
        json!({"mode":"move","id":id,"revision":2,"order_type":f.dine,"table_id":f.second}),
    )
    .await
    .unwrap();
    let split =
        f.db.request(
            "transfer",
            json!({"mode":"split","id":id,"revision":3,"table_id":f.table,"quantities":[1]}),
        )
        .await
        .unwrap();
    let merged=f.db.request("transfer",json!({"mode":"merge","id":split["cart"]["id"],"revision":1,"target":id,"target_revision":4})).await.unwrap();
    assert_eq!(merged["bill"]["totals"]["total"], 3750);
    assert_eq!(f.available().await, 6);
    let events = f.db.request("history", json!({"id":id})).await.unwrap();
    assert_eq!(events["transfers"].as_array().unwrap().len(), 4);
    f.db.request("void", json!({"id":id,"revision":5,"reason":"Cancelled"}))
        .await
        .unwrap();
    assert_eq!(f.available().await, 9);
}

#[tokio::test]
async fn native_price_stock_and_user_limits_cannot_be_bypassed() {
    let f = Fixture::start().await;
    let mut invalid = f.cart(None, 1);
    invalid.lines.push(Line {
        item: f.item,
        price: 1250,
        quantity: 10,
        ..Default::default()
    });
    assert!(
        f.db.request("checkout", f.checkout(&invalid, "paid"))
            .await
            .is_err()
    );
    assert_eq!(f.available().await, 9);
    let role =
        f.db.request(
            "role_save",
            json!({"name":"Staff","permissions":["sell","discounts","voids","refunds"]}),
        )
        .await
        .unwrap();
    let staff=f.db.request("user_save",json!({"display_name":"Sam","role_id":role["id"],"language":"en",
        "theme":"system","enabled":true,"pin":"3481","limits":{"discount_bps":500,"refund":500,"daily_cash":1500,"daily_voids":0}})).await.unwrap();
    f.db.request("logout", json!({})).await.unwrap();
    f.db.request("login", json!({"user_id":staff["id"],"secret":"3481"}))
        .await
        .unwrap();
    let mut cart = f.cart(None, 1);
    cart.lines[0].price = 1;
    assert_eq!(
        f.db.request("checkout", f.checkout(&cart, "paid"))
            .await
            .unwrap_err()
            .to_string(),
        "denied"
    );
    cart.lines[0].price = 1250;
    cart.discount = pos_shared::Reduction {
        mode: "percent".into(),
        amount: 1000,
    };
    assert_eq!(
        f.db.request("checkout", f.checkout(&cart, "paid"))
            .await
            .unwrap_err()
            .to_string(),
        "discount_limit"
    );
    let paid = f.submit(&f.cart(None, 1), "paid").await;
    assert_eq!(
        f.db.request("checkout", f.checkout(&f.cart(None, 2), "paid"))
            .await
            .unwrap_err()
            .to_string(),
        "cash_limit"
    );
    let held = f.submit(&f.cart(None, 2), "held").await;
    assert_eq!(
        f.db.request(
            "void",
            json!({"id":held.cart.id,"revision":1,"reason":"Void"})
        )
        .await
        .unwrap_err()
        .to_string(),
        "void_limit"
    );
    assert_eq!(
        f.db.request(
            "refund",
            json!({"id":paid.cart.id,"revision":1,"reason":"Refund","method":f.cash,"amount":1000})
        )
        .await
        .unwrap_err()
        .to_string(),
        "refund_limit"
    );
}

#[tokio::test]
async fn reports_reconcile_refunds_filters_and_daily_metrics() {
    let f = Fixture::start().await;
    let today = chrono::Local::now().date_naive().to_string();
    let mut cart = f.cart(None, 2);
    let second =
        f.db.request(
            "record_save",
            json!({"kind":"item","data":{"name":{"en":"Orange"},"sku":"fruit-07",
        "track":true,"stock":2,"low":1,"prices":{"IQD":500}}}),
        )
        .await
        .unwrap();
    cart.lines.push(Line {
        item: second["id"].as_i64().unwrap(),
        quantity: 1,
        price: 500,
        ..Default::default()
    });
    let paid = f.submit(&cart, "paid").await;
    f.db.request("refund",json!({"id":paid.cart.id,"revision":paid.cart.revision,"amount":600,"method":f.cash,"reason":"Review"})).await.unwrap();
    let mut filter = json!({"from":today,"to":today,"currency":f.currency});
    let report = f.db.request("report", filter.clone()).await.unwrap();
    let summary = &report["result"];
    assert_eq!(summary["net_sales"], 2400);
    assert_eq!(summary["average"], 2400);
    assert_eq!(summary["gross_sales"], 3000);
    assert_eq!(summary["by_method"][0]["amount"], 2400);
    assert_eq!(summary["by_type"][0]["amount"], 2400);
    assert_eq!(summary["top_items"][0]["amount"], 2000);
    assert_eq!(summary["by_category"][0]["amount"], 2400);
    assert_eq!(report["comparison"]["transactions"], 0);
    filter["item_query"] = json!("FRUIT-07");
    let filtered = f.db.request("report", filter.clone()).await.unwrap();
    assert_eq!(filtered["result"]["net_sales"], 400);
    filter["order_type"] = json!(f.dine);
    assert_eq!(
        f.db.request("report", filter).await.unwrap()["result"]["transactions"],
        0
    );
    let dashboard = f.db.request("dashboard", json!({})).await.unwrap();
    assert_eq!(dashboard["current"]["amount"], 2400);
    assert_eq!(dashboard["low_count"], 1);
}

#[tokio::test]
async fn retail_checkout_is_independent_and_switching_preserves_restaurant_data() {
    let f = Fixture::start().await;
    let mode = |value: &str| json!({"key":"business_mode","value":value});
    let mut policy = f.db.request("config", json!({})).await.unwrap()["policy"].clone();
    policy["kitchen"] = json!(true);
    f.db.request("settings_save", json!({"key":"policy","value":policy}))
        .await
        .unwrap();
    let dining = f.submit(&f.cart(Some(f.table), 1), "open").await;
    assert_eq!(
        f.db.request("settings_save", mode("retail"))
            .await
            .unwrap_err()
            .to_string(),
        "finish_orders"
    );
    f.submit(&dining.cart, "paid").await;
    let retail = f.db.request("settings_save", mode("retail")).await.unwrap();
    assert_eq!(retail["business_mode"], "retail");
    assert_eq!(retail["policy"]["kitchen"], false);
    assert!(
        retail["records"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["kind"] != "table"
                && r["kind"] != "area"
                && (r["kind"] != "order_type" || r["data"]["service"] == "retail"))
    );
    f.db.request(
        "settings_save",
        json!({"key":"policy","value":retail["policy"]}),
    )
    .await
    .unwrap();
    for kind in ["table", "area", "order_type"] {
        assert_eq!(
            f.db.request("record_save", json!({"kind":kind,"data":{}}))
                .await
                .unwrap_err()
                .to_string(),
            "denied"
        );
    }
    let mut cart = f.cart(None, 1);
    assert!(
        f.db.request("checkout", f.checkout(&cart, "paid"))
            .await
            .is_err()
    );
    cart.order_type = retail["retail_type"].as_i64().unwrap();
    cart.table_id = Some(f.table);
    assert!(
        f.db.request("checkout", f.checkout(&cart, "paid"))
            .await
            .is_err()
    );
    cart.table_id = None;
    assert!(
        f.db.request("checkout", f.checkout(&cart, "open"))
            .await
            .is_err()
    );
    let held = f.submit(&cart, "held").await;
    assert!(held.cart.number.is_none());
    assert_eq!(
        f.db.request("transfer", json!({"id":held.cart.id}))
            .await
            .unwrap_err()
            .to_string(),
        "denied"
    );
    assert!(
        f.db.request("settings_save", mode("restaurant"))
            .await
            .is_err()
    );
    let paid = f.submit(&held.cart, "paid").await;
    assert_eq!(paid.status, "paid");
    assert_eq!(f.available().await, 7);
    let today = chrono::Local::now().date_naive().to_string();
    let report =
        f.db.request("report", json!({"from":today,"to":today}))
            .await
            .unwrap();
    assert!(report["result"]["by_type"].is_null());
    assert_eq!(report["result"]["transactions"], 2);
    let restaurant =
        f.db.request("settings_save", mode("restaurant"))
            .await
            .unwrap();
    assert_eq!(restaurant["policy"]["kitchen"], true);
    let records = restaurant["records"].as_array().unwrap();
    assert!(
        records
            .iter()
            .any(|r| r["id"] == f.table && r["data"]["name"]["en"] == "A")
    );
    assert!(records.iter().all(|r| r["data"]["service"] != "retail"));
    cart.token = "different-order".into();
    assert!(
        f.db.request("checkout", f.checkout(&cart, "paid"))
            .await
            .is_err()
    );
    assert_eq!(
        f.db.request("sale", json!({"id":paid.cart.id}))
            .await
            .unwrap()["status"],
        "paid"
    );
    assert_eq!(
        f.db.request("settings_save", mode("retail")).await.unwrap()["retail_type"],
        cart.order_type
    );
}
