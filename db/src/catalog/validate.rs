use super::*;
use pos_core::{convert, round_ratio};

pub(super) fn label(name: &Label, required: bool, max: usize) -> Result<()> {
    check(
        valid_text(&name.en, max)
            && valid_text(&name.ar, max)
            && (!required || !name.en.trim().is_empty() || !name.ar.trim().is_empty()),
        "invalid",
    )
}

pub(super) fn currency(data: &Currency) -> Result<()> {
    label(&data.name, true, 140)?;
    check(
        (2..=8).contains(&data.code.len())
            && data.code.bytes().all(|b| b.is_ascii_uppercase())
            && matches!(data.position.as_str(), "before" | "after")
            && data.decimals <= 4
            && (0..=1_000_000_000_000).contains(&data.rate),
        "currency_invalid",
    )?;
    required(&data.symbol, 12)
}

async fn item(
    c: &mut SqliteConnection,
    me: &Actor,
    edit: &Edit,
    old: &Value,
    dir: &Path,
) -> Result<Value> {
    let mut entry: Item = serde_json::from_value(edit.data.clone())?;
    entry.sku = entry.sku.trim().to_owned();
    entry.barcode = entry.barcode.trim().to_owned();
    label(&entry.name, true, 140)?;
    label(&entry.description, false, 2000)?;
    check(
        valid_text(&entry.sku, 100)
            && valid_text(&entry.barcode, 100)
            && entry.photos.len() <= 8
            && (0..=MAX_VALUE).contains(&entry.cost)
            && [entry.stock, entry.low]
                .iter()
                .all(|q| (0..=1_000_000_000).contains(q)),
        "invalid",
    )?;
    for key in &entry.photos {
        photos::verify(dir, key)?;
    }
    if let Some(id) = entry.category {
        fetch(c, "category", id).await?;
    }
    if let Some(id) = entry.tax {
        fetch(c, "tax", id).await?;
    }
    if !me.can("prices") {
        check(
            json!(entry.prices) == old["prices"] && json!(entry.cost) == old["cost"],
            "denied",
        )?;
    }
    let base = base(c).await?;
    check(
        entry.prices.get(&base.code).is_some_and(|p| *p >= 0),
        "price_required",
    )?;
    for (code, price) in &entry.prices {
        let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM records WHERE kind='currency' AND json_extract(data,'$.code')=?)")
            .bind(code).fetch_one(&mut *c).await?;
        check(exists && (0..=MAX_VALUE).contains(price), "price_required")?;
    }
    if !entry.sku.is_empty() || !entry.barcode.is_empty() {
        let dup: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM records WHERE kind='item' AND id<>?1 AND
            ((json_extract(data,'$.barcode')<>'' AND json_extract(data,'$.barcode')=?2 COLLATE NOCASE)
            OR (json_extract(data,'$.sku')<>'' AND json_extract(data,'$.sku')=?3 COLLATE NOCASE)))",
        )
        .bind(edit.id)
        .bind(&entry.sku)
        .bind(&entry.barcode)
        .fetch_one(&mut *c)
        .await?;
        check(!dup, "duplicate")?;
    }
    if edit.id > 0 && old["track"] != entry.track {
        let open: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM order_lines l JOIN orders o ON o.id=l.order_id
            WHERE item_id=? AND o.status IN ('open','held'))",
        )
        .bind(edit.id)
        .fetch_one(&mut *c)
        .await?;
        check(!open, "in_use")?;
    }
    Ok(json!(entry))
}

pub(super) async fn record(
    c: &mut SqliteConnection,
    me: &Actor,
    edit: &mut Edit,
    old: &Value,
    dir: &Path,
) -> Result<Value> {
    check(edit.id >= 0, "invalid")?;
    match edit.kind.as_str() {
        "employee" => {
            let employee: Employee = serde_json::from_value(edit.data.take())?;
            label(&employee.name, true, 140)?;
            required(&employee.role, 120)?;
            check(
                valid_text(&employee.contact, 300)
                    && employee.custom.len() <= 100
                    && employee
                        .custom
                        .iter()
                        .all(|(k, v)| !k.is_empty() && valid_text(k, 60) && valid_text(v, 300)),
                "invalid",
            )?;
            if !employee.photo.is_empty() {
                photos::verify(dir, &employee.photo)?;
            }
            let hire = pos_core::date(&employee.hire_date).map_err(Error::Code)?;
            if !employee.end_date.is_empty() {
                check(
                    pos_core::date(&employee.end_date).map_err(Error::Code)? >= hire,
                    "date_invalid",
                )?;
            }
            if edit.id > 0 && !employee.active {
                let open:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM attendance WHERE employee=? AND clock_out IS NULL)")
                    .bind(edit.id).fetch_one(c).await?;
                check(!open, "clock_out_required")?;
            }
            Ok(json!(employee))
        }
        "order_type" => {
            let kind: OrderType = serde_json::from_value(edit.data.take())?;
            label(&kind.name, true, 100)?;
            check(
                matches!(kind.service.as_str(), "dine_in" | "takeaway"),
                "invalid",
            )?;
            if edit.id > 0 {
                if old["service"] != kind.service {
                    check(
                        !get_setting::<Vec<i64>>(c, "builtin_types")
                            .await?
                            .contains(&edit.id),
                        "in_use",
                    )?;
                    let used: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM orders WHERE order_type=?)",
                    )
                    .bind(edit.id)
                    .fetch_one(&mut *c)
                    .await?;
                    check(!used, "in_use")?;
                }
                if !kind.active {
                    let open:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM orders WHERE order_type=? AND status IN ('open','held'))")
                        .bind(edit.id).fetch_one(&mut *c).await?;
                    check(!open, "in_use")?;
                }
            }
            Ok(json!(kind))
        }
        "area" => {
            let area: Area = serde_json::from_value(edit.data.take())?;
            label(&area.name, true, 100)?;
            if !area.active {
                let occupied: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM orders o JOIN records t ON t.id=o.table_id
                    WHERE json_extract(t.data,'$.area')=? AND o.status IN ('open','held'))",
                )
                .bind(edit.id)
                .fetch_one(c)
                .await?;
                check(!occupied, "in_use")?;
            }
            Ok(json!(area))
        }
        "table" => {
            let table: DiningTable = serde_json::from_value(edit.data.take())?;
            label(&table.name, true, 80)?;
            check(
                (1..=1000).contains(&table.seats)
                    && (0..=1000).contains(&table.x)
                    && (0..=1000).contains(&table.y),
                "invalid",
            )?;
            let area: Area = typed(c, "area", table.area).await?;
            check(!table.active || area.active, "table_invalid")?;
            if let Some(target) = table.merged_into {
                let parent: DiningTable = typed(c, "table", target).await?;
                check(
                    target != edit.id
                        && table.active
                        && parent.active
                        && parent.area == table.area
                        && parent.merged_into.is_none(),
                    "table_merge_invalid",
                )?;
            }
            if edit.id > 0
                && (!table.active || table.merged_into.is_some() || old["area"] != table.area)
            {
                let children:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM records WHERE kind='table' AND json_extract(data,'$.merged_into')=?)")
                    .bind(edit.id).fetch_one(&mut *c).await?;
                check(!children, "table_merge_invalid")?;
                let occupied:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM orders WHERE table_id=? AND status IN ('open','held'))")
                    .bind(edit.id).fetch_one(&mut *c).await?;
                check(!occupied, "table_busy")?;
            }
            Ok(json!(table))
        }
        "currency" => {
            let mut data: Currency = serde_json::from_value(edit.data.take())?;
            data.code = data.code.trim().to_ascii_uppercase();
            currency(&data)?;
            if edit.id == get_setting::<i64>(c, "base").await? {
                check(data.active && data.rate == 1_000_000, "base_required")?;
            }
            if edit.id > 0 && (old["code"] != data.code || old["decimals"] != data.decimals) {
                let used:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM orders WHERE currency=?) OR
                    EXISTS(SELECT 1 FROM records WHERE kind='item' AND json_extract(data,?) IS NOT NULL)")
                    .bind(edit.id).bind(format!("$.prices.{}",old["code"].as_str().unwrap_or_default())).fetch_one(&mut *c).await?;
                check(
                    !used && edit.id != get_setting::<i64>(c, "base").await?,
                    "in_use",
                )?;
            }
            if edit.id > 0 && !data.active {
                let open:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM orders WHERE currency=? AND status IN ('open','held'))")
                    .bind(edit.id).fetch_one(&mut *c).await?;
                check(!open, "in_use")?;
            }
            Ok(json!(data))
        }
        "item" => item(c, me, edit, old, dir).await,
        "category" => {
            let data: Category = serde_json::from_value(edit.data.take())?;
            label(&data.name, true, 140)?;
            check(
                data.color.len() == 7
                    && data.color.starts_with('#')
                    && data.color[1..].bytes().all(|b| b.is_ascii_hexdigit())
                    && valid_text(&data.icon, 16),
                "invalid",
            )?;
            let mut parent = data.parent;
            let mut seen = std::collections::HashSet::from([edit.id]);
            while let Some(id) = parent {
                check(seen.insert(id), "category_cycle")?;
                parent = typed::<Category>(c, "category", id).await?.parent;
            }
            Ok(json!(data))
        }
        "tax" => {
            let data: Tax = serde_json::from_value(edit.data.take())?;
            label(&data.name, true, 140)?;
            check((0..=10000).contains(&data.bps), "invalid")?;
            Ok(json!(data))
        }
        "method" => {
            let data: Method = serde_json::from_value(edit.data.take())?;
            label(&data.name, true, 140)?;
            if edit.id > 0 && old["cash"] != data.cash {
                let used: bool =
                    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payments WHERE method=?)")
                        .bind(edit.id)
                        .fetch_one(c)
                        .await?;
                check(!used, "in_use")?;
            }
            Ok(json!(data))
        }
        "discount" => {
            let data: Discount = serde_json::from_value(edit.data.take())?;
            label(&data.name, true, 140)?;
            check(
                matches!(data.mode.as_str(), "percent" | "fixed" | "unit")
                    && (1..=if data.mode == "percent" {
                        10000
                    } else {
                        MAX_VALUE
                    })
                        .contains(&data.amount),
                "invalid",
            )?;
            Ok(json!(data))
        }
        _ => Err(Error::Code("invalid")),
    }
}

pub(super) async fn rebase(c: &mut SqliteConnection, me: &Actor, new_id: i64) -> Result<()> {
    let next: Currency = typed(c, "currency", new_id).await?;
    let old = base(c).await?;
    if old.code == next.code {
        return Ok(());
    }
    check(next.active && next.rate > 0, "exchange_required")?;
    let open: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM orders WHERE status IN ('open','held'))")
            .fetch_one(&mut *c)
            .await?;
    check(!open, "close_orders")?;
    let amount = |n: i64| {
        convert(n, &old, &next)
            .filter(|v| *v <= MAX_VALUE)
            .ok_or(Error::Code("currency_invalid"))
    };
    let rows = sqlx::query("SELECT * FROM records WHERE kind IN ('currency','item','discount')")
        .fetch_all(&mut *c)
        .await?;
    for row in rows {
        let kind = row.get::<&str, _>("kind");
        let id = row.get("id");
        let v: Value = serde_json::from_str(row.get("data"))?;
        let data = match kind {
            "item" => {
                let mut item: Item = serde_json::from_value(v)?;
                if !item.prices.contains_key(&next.code) {
                    let price = *item
                        .prices
                        .get(&old.code)
                        .ok_or(Error::Code("price_required"))?;
                    item.prices.insert(next.code.clone(), amount(price)?);
                }
                item.cost = amount(item.cost)?;
                json!(item)
            }
            "currency" => {
                let mut currency: Currency = serde_json::from_value(v)?;
                if currency.rate > 0 {
                    currency.rate =
                        round_ratio(i128::from(currency.rate) * 1_000_000, i128::from(next.rate))
                            .filter(|n| (1..=1_000_000_000_000).contains(n))
                            .ok_or(Error::Code("currency_invalid"))?;
                    add_rate(c, me.id, id, currency.rate).await?;
                }
                json!(currency)
            }
            _ => {
                let mut discount: Discount = serde_json::from_value(v)?;
                if discount.mode == "percent" {
                    continue;
                }
                discount.amount = amount(discount.amount)?;
                json!(discount)
            }
        };
        replace(c, me.id, kind, id, row.get("revision"), data).await?;
    }
    let users = sqlx::query("SELECT id,limits FROM users")
        .fetch_all(&mut *c)
        .await?;
    for row in users {
        let mut limits: Limits = serde_json::from_str(row.get("limits"))?;
        if limits.refund.is_none() && limits.daily_cash.is_none() {
            continue;
        }
        let before = limits.clone();
        limits.refund = limits.refund.map(amount).transpose()?;
        limits.daily_cash = limits.daily_cash.map(amount).transpose()?;
        let uid: i64 = row.get("id");
        sqlx::query("UPDATE users SET limits=? WHERE id=?")
            .bind(serde_json::to_string(&limits)?)
            .bind(uid)
            .execute(&mut *c)
            .await?;
        audit(
            c,
            Some(me.id),
            "base",
            &format!("user/{uid}"),
            before,
            limits,
        )
        .await?;
    }
    for (select, update, key) in [
        (
            "SELECT id,amount FROM salaries",
            "UPDATE salaries SET amount=? WHERE id=?",
            "salary",
        ),
        (
            "SELECT id,amount FROM rewards",
            "UPDATE rewards SET amount=? WHERE id=?",
            "reward",
        ),
    ] {
        for row in sqlx::query(select).fetch_all(&mut *c).await? {
            let id: i64 = row.get("id");
            let before: i64 = row.get("amount");
            let after = amount(before)?;
            sqlx::query(update)
                .bind(after)
                .bind(id)
                .execute(&mut *c)
                .await?;
            audit(
                c,
                Some(me.id),
                "base",
                &format!("{key}/{id}"),
                before,
                after,
            )
            .await?;
        }
    }
    Ok(())
}
