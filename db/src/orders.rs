//! All order mutations run in the caller's single SQLite transaction.
use crate::{
    Error, Result,
    auth::require,
    catalog::{base, fetch, replace, typed},
    common::*,
};
use pos_core::{calculate, convert, line_from_item, selling_price};
use pos_shared::*;
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};
use std::collections::{BTreeMap, HashSet};

mod payment;
mod transfer;

pub async fn request(
    c: &mut SqliteConnection,
    me: &Actor,
    action: &str,
    data: Value,
) -> Result<Value> {
    match action {
        "orders" | "sale" | "history" => check(me.can("sell") || me.can("reports"), "denied")?,
        _ => require(me, "sell")?,
    }
    match action {
        "checkout" => Ok(json!(checkout(c, me, serde_json::from_value(data)?).await?)),
        "sale" => Ok(json!(read(c, id(&data, "id")?).await?)),
        "orders" => list(c, &data).await,
        "transfer" => {
            check(!retail_mode(c).await?, "denied")?;
            transfer::run(c, me, &data).await
        }
        "history" => transfer::history(c, &data).await,
        "refund" | "void" => payment::adjust(c, me, action, &data).await,
        _ => Err(Error::Code("invalid")),
    }
}

pub(crate) async fn read(c: &mut SqliteConnection, id: i64) -> Result<Sale> {
    let row = sqlx::query(
        "SELECT o.*, u.display_name, json_extract(t.data,'$.name') AS table_name,
        json_extract(k.data,'$.name') AS type_name FROM orders o
        JOIN users u ON u.id=coalesce(o.paid_by,o.created_by)
        LEFT JOIN records t ON t.id=o.table_id JOIN records k ON k.id=o.order_type WHERE o.id=?",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(Error::Code("missing"))?;
    let lines = sqlx::query_scalar::<_, String>(
        "SELECT snapshot FROM order_lines WHERE order_id=? ORDER BY position",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?
    .iter()
    .enumerate()
    .map(|(pos, value)| {
        let mut line: Line = serde_json::from_str(value)?;
        line.source = Some(pos);
        Ok(line)
    })
    .collect::<Result<Vec<_>>>()?;
    let cart = Cart {
        id,
        token: row.get("token"),
        revision: row.get("revision"),
        order_type: row.get("order_type"),
        table_id: row.get("table_id"),
        customer: row.get("customer"),
        number: row.get("number"),
        currency: row.get("currency"),
        discount: serde_json::from_str(row.get("discount"))?,
        lines,
    };
    let payments = sqlx::query("SELECT * FROM payments WHERE order_id=? ORDER BY id")
        .bind(id)
        .fetch_all(c)
        .await?
        .iter()
        .map(|r| Tender {
            method: r.get("method"),
            amount: r.get("amount"),
            tendered: r.get("tendered"),
            share: r.get("share"),
        })
        .collect::<Vec<_>>();
    let bill = calculate(&cart).map_err(Error::Code)?;
    check(bill.totals.total == row.get::<i64, _>("total"), "database")?;
    Ok(Sale {
        cart,
        bill,
        payments,
        status: row.get("status"),
        currency: serde_json::from_str(row.get("currency_snapshot"))?,
        refunded: row.get("refunded"),
        created_at: row.get("created_at"),
        paid_at: row.get("paid_at"),
        operator: row.get("display_name"),
        type_name: serde_json::from_str(row.get("type_name"))?,
        table_name: row
            .get::<Option<&str>, _>("table_name")
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default(),
    })
}

async fn list(c: &mut SqliteConnection, data: &Value) -> Result<Value> {
    let (limit, offset) = page(data);
    let status = data["status"].as_str().unwrap_or("all");
    let query = data["query"].as_str().unwrap_or("").trim();
    check(valid_text(query, 120), "invalid")?;
    let rows=sqlx::query("SELECT o.id,o.revision,o.status,o.table_id,o.customer,o.created_at,o.paid_at,o.number,o.total,
        o.currency_snapshot,o.refunded,o.order_type,u.display_name FROM orders o JOIN users u ON u.id=coalesce(o.paid_by,o.created_by)
        WHERE (?1='all' OR o.status=?1 OR (?1='current' AND o.status IN ('open','held'))) AND
        (?2='' OR instr(lower(o.customer),lower(?2))>0 OR CAST(o.id AS TEXT)=?2 OR CAST(o.number AS TEXT)=?2)
        ORDER BY o.id DESC LIMIT ?3 OFFSET ?4")
        .bind(status).bind(query).bind(limit+1).bind(offset).fetch_all(c).await?;
    let items=rows.iter().take(limit as usize).map(|r|{
        let currency:Value=serde_json::from_str(r.get("currency_snapshot"))?;
        Ok(json!({"id":r.get::<i64,_>("id"),"revision":r.get::<i64,_>("revision"),"status":r.get::<String,_>("status"),
            "order_type":r.get::<i64,_>("order_type"),"table_id":r.get::<Option<i64>,_>("table_id"),
            "customer":r.get::<String,_>("customer"),"created_at":r.get::<i64,_>("created_at"),"paid_at":r.get::<Option<i64>,_>("paid_at"),
            "number":r.get::<Option<i64>,_>("number"),"total":r.get::<i64,_>("total"),"currency":currency,
            "refunded":r.get::<i64,_>("refunded"),"operator":r.get::<String,_>("display_name")}))
    }).collect::<Result<Vec<_>>>()?;
    Ok(json!({"rows":items,"more":rows.len()>limit as usize}))
}

async fn destination(c: &mut SqliteConnection, cart: &Cart, retail: bool) -> Result<()> {
    let kind: OrderType = typed(c, "order_type", cart.order_type).await?;
    check(
        kind.active && (kind.service == "retail") == retail,
        "order_type_invalid",
    )?;
    if kind.service == "dine_in" {
        let table_id = cart.table_id.ok_or(Error::Code("table_required"))?;
        let table: DiningTable = typed(c, "table", table_id).await?;
        let area: Area = typed(c, "area", table.area).await?;
        check(
            table.active && area.active && table.merged_into.is_none(),
            "table_invalid",
        )?;
        let occupied:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM orders WHERE table_id=? AND status IN ('open','held') AND id<>?)")
            .bind(table_id).bind(cart.id).fetch_one(c).await?;
        check(!occupied, "table_busy")?;
    } else {
        check(cart.table_id.is_none(), "table_invalid")?;
    }
    Ok(())
}

async fn next_number(c: &mut SqliteConnection) -> Result<i64> {
    let current: i64 = get_setting(c, "last_number").await?;
    let next = current.checked_add(1).ok_or(Error::Code("invalid"))?;
    set_setting(c, "last_number", next).await?;
    Ok(next)
}

fn check_edit(sale: &Sale, revision: i64) -> Result<()> {
    check(
        matches!(sale.status.as_str(), "open" | "held"),
        "order_closed",
    )?;
    check(sale.cart.revision == revision, "conflict")
}

async fn normalize(
    c: &mut SqliteConnection,
    me: &Actor,
    cart: &mut Cart,
    old: Option<&Sale>,
    currency: &Currency,
) -> Result<Bill> {
    check(
        !cart.lines.is_empty() && cart.lines.len() <= 400 && valid_text(&cart.customer, 120),
        "empty_order",
    )?;
    let base = base(c).await?;
    let mut sources = HashSet::new();
    let mut changed_discount =
        old.map(|o| &o.cart.discount) != Some(&cart.discount) && cart.discount.amount != 0;
    for line in &mut cart.lines {
        check(valid_text(&line.note, 500), "invalid")?;
        let original = if let Some(index) = line.source {
            check(sources.insert(index), "invalid")?;
            let prior = old
                .and_then(|o| o.cart.lines.get(index))
                .ok_or(Error::Code("conflict"))?;
            check(prior.item == line.item, "conflict")?;
            if prior.carried.is_some() {
                check(
                    line.quantity == prior.quantity
                        && line.price == prior.price
                        && line.discount == prior.discount,
                    "carried_line",
                )?;
            }
            if old.is_some_and(|s| s.status == "open") {
                check(line.quantity >= prior.quantity, "sent_line")?;
            }
            prior.clone()
        } else {
            let item: Item = typed(c, "item", line.item).await?;
            check(item.active, "item_inactive")?;
            let tax = if let Some(id) = item.tax {
                typed(c, "tax", id).await?
            } else {
                Tax::default()
            };
            line_from_item(
                line.item,
                &item,
                selling_price(&item, &base, currency).map_err(Error::Code)?,
                tax,
            )
        };
        if line.price != original.price {
            require(me, "prices")?;
        }
        if line.discount != original.discount && line.discount.amount != 0 {
            changed_discount = true;
        }
        *line = Line {
            quantity: line.quantity,
            price: line.price,
            note: std::mem::take(&mut line.note),
            discount: line.discount.clone(),
            ..original
        };
    }
    if let Some(sale) = old
        && sale.status == "open"
    {
        check(sources.len() == sale.cart.lines.len(), "sent_line")?;
    }
    if changed_discount {
        require(me, "discounts")?;
    }
    let bill = calculate(cart).map_err(Error::Code)?;
    if let Some(max) = me.limits.discount_bps {
        for totals in &bill.lines {
            check(
                i128::from(totals.discounts) * 10000
                    <= i128::from(totals.subtotal) * i128::from(max),
                "discount_limit",
            )?;
        }
    }
    Ok(bill)
}

fn stock_delta(old: &[Line], new: &[Line]) -> Result<BTreeMap<i64, i64>> {
    let mut delta = BTreeMap::new();
    for (lines, direction) in [(old, 1_i64), (new, -1_i64)] {
        for line in lines.iter().filter(|line| line.track) {
            let change = delta.entry(line.item).or_insert(0_i64);
            *change = change
                .checked_add(direction * line.quantity)
                .ok_or(Error::Code("invalid"))?;
        }
    }
    Ok(delta)
}

async fn stock(c: &mut SqliteConnection, actor: i64, old: &[Line], new: &[Line]) -> Result<()> {
    for (id, delta) in stock_delta(old, new)? {
        if delta == 0 {
            continue;
        }
        let record = fetch(c, "item", id).await?;
        let mut item: Item = serde_json::from_value(record["data"].clone())?;
        item.stock = item
            .stock
            .checked_add(delta)
            .filter(|v| (0..=1_000_000_000).contains(v))
            .ok_or(Error::Code("not_enough_stock"))?;
        replace(
            c,
            actor,
            "item",
            id,
            record["revision"].as_i64().ok_or(Error::Code("invalid"))?,
            &item,
        )
        .await?;
    }
    Ok(())
}

async fn store(
    c: &mut SqliteConnection,
    actor: i64,
    cart: &Cart,
    currency: &Currency,
    status: &str,
    bill: &Bill,
) -> Result<i64> {
    let totals = bill.totals;
    let paid = (status == "paid").then_some(actor);
    let when = paid.map(|_| chrono::Utc::now().timestamp());
    let discount = serde_json::to_string(&cart.discount)?;
    let id = if cart.id == 0 {
        sqlx::query("INSERT INTO orders(token,status,order_type,table_id,number,customer,currency,currency_snapshot,
             discount,subtotal,discounts,tax,total,created_by,paid_by,paid_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
            .bind(&cart.token).bind(status).bind(cart.order_type).bind(cart.table_id).bind(cart.number).bind(&cart.customer)
            .bind(cart.currency).bind(serde_json::to_string(currency)?).bind(discount).bind(totals.subtotal)
            .bind(totals.discounts).bind(totals.tax).bind(totals.total).bind(actor).bind(paid).bind(when)
            .execute(&mut *c).await?.last_insert_rowid()
    } else {
        let changed=sqlx::query("UPDATE orders SET status=?,order_type=?,table_id=?,number=?,customer=?,discount=?,
            subtotal=?,discounts=?,tax=?,total=?,paid_by=?,paid_at=?,revision=revision+1 WHERE id=? AND revision=? AND status IN ('open','held')")
            .bind(status).bind(cart.order_type).bind(cart.table_id).bind(cart.number).bind(&cart.customer)
            .bind(discount).bind(totals.subtotal).bind(totals.discounts).bind(totals.tax).bind(totals.total).bind(paid).bind(when)
            .bind(cart.id).bind(cart.revision).execute(&mut *c).await?.rows_affected();
        check(changed == 1, "conflict")?;
        sqlx::query("DELETE FROM order_lines WHERE order_id=?")
            .bind(cart.id)
            .execute(&mut *c)
            .await?;
        cart.id
    };
    for (position, (line, amount)) in cart.lines.iter().zip(&bill.lines).enumerate() {
        sqlx::query("INSERT INTO order_lines(order_id,position,item_id,category,quantity,snapshot,line_total) VALUES (?,?,?,?,?,?,?)")
            .bind(id).bind(position as i64).bind(line.item).bind(line.category).bind(line.quantity)
            .bind(serde_json::to_string(line)?).bind(amount.total).execute(&mut *c).await?;
    }
    Ok(id)
}

async fn checkout(c: &mut SqliteConnection, me: &Actor, input: Checkout) -> Result<Sale> {
    let Checkout {
        mut cart,
        mode,
        expected_total,
        payments,
    } = input;
    check(matches!(mode.as_str(), "held" | "open" | "paid"), "invalid")?;
    let retail = retail_mode(c).await?;
    check(!retail || mode != "open", "denied")?;
    check(
        cart.id >= 0
            && (8..=100).contains(&cart.token.len())
            && cart
                .token
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || v == b'-'),
        "invalid",
    )?;
    let (prior, currency) = if cart.id > 0 {
        let sale = read(c, cart.id).await?;
        check_edit(&sale, cart.revision)?;
        check(
            sale.cart.token == cart.token
                && sale.cart.order_type == cart.order_type
                && sale.cart.table_id == cart.table_id
                && sale.cart.currency == cart.currency,
            "use_transfer",
        )?;
        check(sale.status != "open" || mode != "held", "sent_line")?;
        cart.number = sale.cart.number;
        let currency = sale.currency.clone();
        (Some(sale), currency)
    } else {
        if let Some(id) = sqlx::query_scalar::<_, i64>("SELECT id FROM orders WHERE token=?")
            .bind(&cart.token)
            .fetch_optional(&mut *c)
            .await?
        {
            let result = read(c, id).await?;
            check(
                result.status == mode && result.bill.totals.total == expected_total,
                "conflict",
            )?;
            return Ok(result);
        }
        let currency: Currency = typed(c, "currency", cart.currency).await?;
        check(currency.active, "currency_invalid")?;
        cart.number = if !retail && cart.table_id.is_none() {
            Some(next_number(c).await?)
        } else {
            None
        };
        (None, currency)
    };
    destination(c, &cart, retail).await?;
    let bill = normalize(c, me, &mut cart, prior.as_ref(), &currency).await?;
    check(bill.totals.total == expected_total, "price_changed")?;
    if mode == "paid" {
        payment::validate(c, me, &currency, bill.totals.total, &payments).await?;
    } else {
        check(payments.is_empty(), "payment_invalid")?;
    }
    let before = prior
        .as_ref()
        .map(|s| s.cart.lines.as_slice())
        .unwrap_or_default();
    stock(c, me.id, before, &cart.lines).await?;
    let id = store(c, me.id, &cart, &currency, &mode, &bill).await?;
    for tender in payments {
        payment::insert(c, me.id, id, &tender).await?;
    }
    let saved = read(c, id).await?;
    audit(
        c,
        Some(me.id),
        "checkout",
        &format!("order/{id}"),
        prior,
        &saved,
    )
    .await?;
    Ok(saved)
}
