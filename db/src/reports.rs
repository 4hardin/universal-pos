use crate::{Error, Result, auth::require, catalog::typed, common::*};
use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};
use pos_core::{allocate, period, round_ratio};
use pos_shared::{Actor, Currency, Label};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};
use std::collections::BTreeMap;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Filters {
    currency: i64,
    user: Option<i64>,
    category: Option<i64>,
    item: Option<i64>,
    item_query: String,
    order_type: Option<i64>,
    from: String,
    to: String,
    compare_month: String,
}

#[derive(Serialize, Default)]
struct Group {
    name: Label,
    amount: i64,
    count: i64,
}
#[derive(Default)]
struct Summary {
    gross: i64,
    refunds: i64,
    total: i64,
    transactions: i64,
    units: i64,
    items: BTreeMap<i64, Group>,
    categories: BTreeMap<i64, Group>,
    methods: BTreeMap<i64, Group>,
    users: BTreeMap<i64, Group>,
    types: BTreeMap<i64, Group>,
    days: BTreeMap<String, i64>,
}

fn add(value: &mut i64, amount: i64) -> Result<()> {
    *value = value
        .checked_add(amount)
        .filter(|v| v.unsigned_abs() <= 9_000_000_000_000_000)
        .ok_or(Error::Code("amount_invalid"))?;
    Ok(())
}
fn bump(
    groups: &mut BTreeMap<i64, Group>,
    id: i64,
    name: Label,
    n: i64,
    amount: i64,
) -> Result<()> {
    let group = groups.entry(id).or_insert_with(|| Group {
        name,
        ..Default::default()
    });
    add(&mut group.count, n)?;
    add(&mut group.amount, amount)
}

fn ranked(groups: BTreeMap<i64, Group>) -> Vec<Group> {
    let mut result = groups.into_values().collect::<Vec<_>>();
    result.sort_by_key(|v| std::cmp::Reverse(v.amount));
    result
}

impl Summary {
    fn finish(self) -> Value {
        let average =
            round_ratio(i128::from(self.total), i128::from(self.transactions)).unwrap_or_default();
        json!({"gross_sales":self.gross,"refunds":self.refunds,"net_sales":self.total,"transactions":self.transactions,
            "sold_units":self.units,"average":average,"top_items":ranked(self.items),"by_category":ranked(self.categories),
            "by_user":ranked(self.users),"by_type":ranked(self.types),"by_method":ranked(self.methods),
            "by_day":self.days.into_iter().map(|(day,amount)|json!({"day":day,"amount":amount})).collect::<Vec<_>>()})
    }
}

fn start(day: NaiveDate) -> Result<i64> {
    Local
        .from_local_datetime(
            &day.and_hms_opt(0, 0, 0)
                .ok_or(Error::Code("date_invalid"))?,
        )
        .earliest()
        .map(|time| time.timestamp())
        .ok_or(Error::Code("date_invalid"))
}

#[derive(Deserialize)]
struct SalesLine {
    item: i64,
    name: Label,
    category: Option<i64>,
    category_name: Option<Label>,
    qty: i64,
    amount: i64,
    sku: Option<String>,
    barcode: Option<String>,
}
#[derive(Deserialize)]
struct SalesPayment {
    method: i64,
    name: Label,
    amount: i64,
}

fn matches(line: &SalesLine, filters: &Filters) -> bool {
    if filters.category.is_some_and(|id| Some(id) != line.category)
        || filters.item.is_some_and(|id| id != line.item)
    {
        return false;
    }
    if filters.item_query.is_empty() {
        return true;
    }
    [&line.name.en, &line.name.ar]
        .into_iter()
        .chain(line.sku.iter())
        .chain(line.barcode.iter())
        .any(|name| name.to_lowercase().contains(&filters.item_query))
}

fn account_for(
    summary: &mut Summary,
    row: &sqlx::sqlite::SqliteRow,
    filters: &Filters,
) -> Result<()> {
    let lines: Vec<SalesLine> = serde_json::from_str(row.get("lines"))?;
    let payments: Vec<SalesPayment> = serde_json::from_str(row.get("payments"))?;
    let refunded: i64 = row.get("refunded");
    let order_total: i64 = row.get("total");
    let portions = allocate(
        refunded,
        &lines.iter().map(|l| l.amount).collect::<Vec<_>>(),
    )
    .map_err(Error::Code)?;
    let mut net = 0_i64;
    let mut any = false;
    for (line, refund) in lines.into_iter().zip(portions) {
        if !matches(&line, filters) {
            continue;
        }
        any = true;
        let amount = line.amount - refund;
        add(&mut net, amount)?;
        add(&mut summary.gross, line.amount)?;
        add(&mut summary.refunds, refund)?;
        add(&mut summary.units, line.qty)?;
        bump(&mut summary.items, line.item, line.name, line.qty, amount)?;
        bump(
            &mut summary.categories,
            line.category.unwrap_or_default(),
            line.category_name.unwrap_or_default(),
            line.qty,
            amount,
        )?;
    }
    if !any {
        return Ok(());
    }
    add(&mut summary.total, net)?;
    add(&mut summary.transactions, 1)?;
    add(summary.days.entry(row.get("day")).or_default(), net)?;
    bump(
        &mut summary.users,
        row.get("paid_by"),
        Label::both(row.get("display_name")),
        1,
        net,
    )?;
    bump(
        &mut summary.types,
        row.get("order_type"),
        serde_json::from_str(row.get("type_name"))?,
        1,
        net,
    )?;
    let by_item =
        filters.item.is_some() || filters.category.is_some() || !filters.item_query.is_empty();
    let portions = if by_item && net != order_total - refunded {
        allocate(
            net,
            &payments.iter().map(|p| p.amount.max(0)).collect::<Vec<_>>(),
        )
        .map_err(Error::Code)?
    } else {
        payments.iter().map(|p| p.amount).collect()
    };
    for (payment, amount) in payments.into_iter().zip(portions) {
        if amount != 0 {
            bump(
                &mut summary.methods,
                payment.method,
                payment.name,
                1,
                amount,
            )?;
        }
    }
    Ok(())
}

/// Bound memory even for long sales periods. Each batch reads complete orders
/// so item filtering, payment allocations and refunds stay in reconciliation.
async fn summary(
    c: &mut SqliteConnection,
    filters: &Filters,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Summary> {
    let mut result = Summary::default();
    let begin = start(from)?;
    let finish = start(to.succ_opt().ok_or(Error::Code("date_invalid"))?)?;
    for day in from.iter_days().take_while(|d| *d <= to) {
        result.days.insert(day.to_string(), 0);
    }
    let mut last = 0_i64;
    loop {
        let rows=sqlx::query("SELECT o.id,o.total,o.refunded,o.paid_by,o.order_type,u.display_name,
            date(o.paid_at,'unixepoch','localtime') AS day, json_extract(k.data,'$.name') AS type_name,
            (SELECT json_group_array(json_object('item',l.item_id,'name',json_extract(l.snapshot,'$.name'),
                'category',l.category,'category_name',json_extract(cat.data,'$.name'),
                'qty',l.quantity,'amount',l.line_total,'sku',json_extract(i.data,'$.sku'),'barcode',json_extract(i.data,'$.barcode')))
                FROM order_lines l JOIN records i ON i.id=l.item_id LEFT JOIN records cat ON cat.id=l.category WHERE l.order_id=o.id) AS lines,
            (SELECT json_group_array(json_object('method',p.method,'name',json_extract(m.data,'$.name'),'amount',p.amount))
                FROM payments p JOIN records m ON m.id=p.method WHERE p.order_id=o.id) AS payments
            FROM orders o JOIN users u ON o.paid_by=u.id JOIN records k ON k.id=o.order_type
            WHERE o.id>?1 AND o.paid_at>=?2 AND o.paid_at<?3 AND o.currency=?4 AND o.status IN ('paid','refunded')
                AND (?5 IS NULL OR o.paid_by=?5) AND (?6 IS NULL OR o.order_type=?6)
            ORDER BY o.id LIMIT 96")
            .bind(last).bind(begin).bind(finish).bind(filters.currency).bind(filters.user).bind(filters.order_type)
            .fetch_all(&mut *c).await?;
        for row in &rows {
            account_for(&mut result, row, filters)?;
            last = row.get("id");
        }
        if rows.len() < 96 {
            break;
        }
    }
    Ok(result)
}

pub(crate) async fn report(c: &mut SqliteConnection, me: &Actor, data: Value) -> Result<Value> {
    require(me, "reports")?;
    let mut filters: Filters = serde_json::from_value(data)?;
    let retail = retail_mode(c).await?;
    if retail {
        filters.order_type = None;
    }
    let (from, to) = period(&filters.from, &filters.to).map_err(Error::Code)?;
    filters.item_query = filters.item_query.trim().to_lowercase();
    check(valid_text(&filters.item_query, 140), "invalid")?;
    if filters.currency == 0 {
        filters.currency = get_setting(c, "base").await?;
    }
    let currency: Currency = typed(c, "currency", filters.currency).await?;
    let previous = if filters.compare_month.is_empty() {
        from.with_day(1)
            .and_then(|d| d.pred_opt())
            .and_then(|d| d.with_day(1))
            .ok_or(Error::Code("date_invalid"))?
    } else {
        pos_core::date(&format!("{}-01", filters.compare_month)).map_err(Error::Code)?
    };
    let end = (previous + Days::new(32))
        .with_day(1)
        .and_then(|d| d.pred_opt())
        .ok_or(Error::Code("date_invalid"))?;
    let mut selected = summary(c, &filters, from, to).await?.finish();
    let mut comparison = summary(c, &filters, previous, end).await?.finish();
    if retail {
        selected["by_type"] = Value::Null;
        comparison["by_type"] = Value::Null;
    }
    let users = sqlx::query("SELECT id,display_name FROM users ORDER BY display_name")
        .fetch_all(c)
        .await?
        .iter()
        .map(|r| json!({"id":r.get::<i64,_>("id"),"name":r.get::<String,_>("display_name")}))
        .collect::<Vec<_>>();
    Ok(
        json!({"from":from,"to":to,"currency":currency,"currency_id":filters.currency,
        "compare_month":previous.format("%Y-%m").to_string(),"result":selected,"comparison":comparison,"users":users}),
    )
}

pub(crate) async fn dashboard(c: &mut SqliteConnection, me: &Actor, data: &Value) -> Result<Value> {
    let today = Local::now().date_naive();
    let midnight = start(today)?;
    let tomorrow = start(today + Days::new(1))?;
    let base: i64 = get_setting(c, "base").await?;
    let currency_id = data["currency"]
        .as_i64()
        .filter(|id| *id > 0)
        .unwrap_or(base);
    let currency: Currency = typed(c, "currency", currency_id).await?;
    let user = (!me.can("reports")).then_some(me.id);
    let mut sales = Vec::new();
    let mut recent = Vec::new();
    if me.can("sell") || me.can("reports") {
        let first = today - Days::new(6);
        let amounts=sqlx::query("SELECT date(paid_at,'unixepoch','localtime') AS day,sum(total-refunded) AS net,count(*) AS n
            FROM orders WHERE paid_at>=?1 AND paid_at<?2 AND currency=?3 AND (?4 IS NULL OR paid_by=?4)
            AND status IN ('paid','refunded') GROUP BY day")
            .bind(start(first)?).bind(tomorrow).bind(currency_id).bind(user).fetch_all(&mut *c).await?;
        for day in first.iter_days().take(7) {
            let date = day.to_string();
            let found = amounts.iter().find(|r| r.get::<&str, _>("day") == date);
            sales.push(
                json!({"day":date,"amount":found.map(|r|r.get::<i64,_>("net")).unwrap_or_default(),
                "count":found.map(|r|r.get::<i64,_>("n")).unwrap_or_default()}),
            );
        }
        recent=sqlx::query("SELECT id,paid_at,total-refunded AS net,order_type,customer,status FROM orders
            WHERE currency=?1 AND paid_at IS NOT NULL AND (?2 IS NULL OR paid_by=?2) ORDER BY paid_at DESC,id DESC LIMIT 6")
            .bind(currency_id).bind(user).fetch_all(&mut *c).await?.iter()
            .map(|r|json!({"id":r.get::<i64,_>("id"),"paid_at":r.get::<i64,_>("paid_at"),"net":r.get::<i64,_>("net"),
                "order_type":r.get::<i64,_>("order_type"),"customer":r.get::<String,_>("customer"),"status":r.get::<String,_>("status")})).collect();
    }
    let low=sqlx::query("SELECT json_extract(data,'$.name') AS name,json_extract(data,'$.stock') AS stock,
        json_extract(data,'$.low') AS threshold,json_extract(data,'$.photos[0]') AS photo,count(*) OVER() AS n
        FROM records WHERE kind='item' AND json_extract(data,'$.active')=1 AND json_extract(data,'$.track')=1
        AND json_extract(data,'$.stock')<=json_extract(data,'$.low') ORDER BY stock ASC,id LIMIT 6")
        .fetch_all(&mut *c).await?;
    let count = low
        .first()
        .map(|r| r.get::<i64, _>("n"))
        .unwrap_or_default();
    let items=low.iter().map(|r|{
        let name:Label=serde_json::from_str(r.get("name"))?;
        Ok(json!({"name":name,"stock":r.get::<i64,_>("stock"),"low":r.get::<i64,_>("threshold"),"photo":r.get::<Option<String>,_>("photo")}))
    }).collect::<Result<Vec<_>>>()?;
    let present:i64=sqlx::query_scalar("SELECT count(DISTINCT employee) FROM attendance WHERE clock_in<?1 AND (clock_out IS NULL OR clock_out>=?2)")
        .bind(tomorrow).bind(midnight).fetch_one(&mut *c).await?;
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM orders WHERE status IN ('open','held') AND table_id IS NOT NULL",
    )
    .fetch_one(c)
    .await?;
    Ok(
        json!({"from":today,"currency":currency,"currency_id":currency_id,"sales":sales,"current":sales.last(),
        "recent":recent,"low_count":count,"low":items,"present":present,"open":open}),
    )
}
