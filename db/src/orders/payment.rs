use super::*;

pub(super) async fn insert(
    c: &mut SqliteConnection,
    actor: i64,
    id: i64,
    payment: &Tender,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO payments(order_id,method,amount,tendered,share,actor) VALUES(?,?,?,?,?,?)",
    )
    .bind(id)
    .bind(payment.method)
    .bind(payment.amount)
    .bind(payment.tendered)
    .bind(&payment.share)
    .bind(actor)
    .execute(c)
    .await?;
    Ok(())
}

async fn in_base(c: &mut SqliteConnection, currency: &Currency, amount: i64) -> Result<i64> {
    let base = base(c).await?;
    if base.code == currency.code {
        return Ok(amount);
    }
    let active: Option<String> = sqlx::query_scalar(
        "SELECT data FROM records WHERE kind='currency' AND json_extract(data,'$.code')=?",
    )
    .bind(&currency.code)
    .fetch_optional(c)
    .await?;
    let source: Currency = serde_json::from_str(&active.ok_or(Error::Code("exchange_required"))?)?;
    convert(amount, &source, &base).ok_or(Error::Code("exchange_required"))
}

pub(super) async fn validate(
    c: &mut SqliteConnection,
    me: &Actor,
    currency: &Currency,
    total: i64,
    payments: &[Tender],
) -> Result<()> {
    check(
        payments.len() <= 100 && (!payments.is_empty() || total == 0),
        "payment_invalid",
    )?;
    let mut sum = 0_i64;
    let mut cash = 0_i64;
    for tender in payments {
        let method: Method = typed(c, "method", tender.method).await?;
        check(
            method.active
                && (tender.amount > 0 || (total == 0 && tender.amount == 0))
                && tender.amount <= total
                && tender.tendered >= tender.amount
                && tender.tendered <= 9_000_000_000_000_000
                && (method.cash || tender.amount == tender.tendered)
                && valid_text(&tender.share, 120),
            "payment_invalid",
        )?;
        sum = sum
            .checked_add(tender.amount)
            .filter(|amount| *amount <= total)
            .ok_or(Error::Code("payment_invalid"))?;
        if method.cash {
            cash += tender.amount;
        }
    }
    check(sum == total, "payment_invalid")?;
    if let Some(limit) = me.limits.daily_cash
        && cash > 0
    {
        let rows = sqlx::query(
            "SELECT sum(p.amount) AS amount, o.currency_snapshot AS currency
            FROM payments p JOIN orders o ON p.order_id=o.id JOIN records m ON m.id=p.method
            WHERE p.actor=? AND p.occurred>=unixepoch('now','localtime','start of day','utc')
            AND p.amount>0 AND json_extract(m.data,'$.cash')=1 GROUP BY o.currency",
        )
        .bind(me.id)
        .fetch_all(&mut *c)
        .await?;
        let mut today = in_base(c, currency, cash).await?;
        for row in rows {
            let currency: Currency = serde_json::from_str(row.get("currency"))?;
            today = today
                .checked_add(in_base(c, &currency, row.get("amount")).await?)
                .ok_or(Error::Code("cash_limit"))?;
        }
        check(today <= limit, "cash_limit")?;
    }
    Ok(())
}

pub(super) async fn adjust(
    c: &mut SqliteConnection,
    me: &Actor,
    action: &str,
    data: &Value,
) -> Result<Value> {
    require(me, if action == "void" { "voids" } else { "refunds" })?;
    let order = id(data, "id")?;
    let prior = read(c, order).await?;
    let revision = id(data, "revision")?;
    check(prior.cart.revision == revision, "conflict")?;
    let reason = data["reason"].as_str().unwrap_or("").trim();
    required(reason, 500)?;
    let total = prior.bill.totals.total;
    let amount = if action == "void" {
        check_edit(&prior, revision)?;
        if let Some(limit) = me.limits.daily_voids {
            let used:i64=sqlx::query_scalar("SELECT count(*) FROM adjustments WHERE actor=? AND kind='void' AND occurred>=unixepoch('now','localtime','start of day','utc')")
                .bind(me.id).fetch_one(&mut *c).await?;
            check(used < limit, "void_limit")?;
        }
        stock(c, me.id, &prior.cart.lines, &[]).await?;
        sqlx::query("UPDATE orders SET status='void',revision=revision+1 WHERE id=?")
            .bind(order)
            .execute(&mut *c)
            .await?;
        total
    } else {
        check(prior.status == "paid", "order_closed")?;
        let amount = id(data, "amount")?;
        check(amount <= total - prior.refunded, "refund_invalid")?;
        if let Some(limit) = me.limits.refund {
            let previous:i64=sqlx::query_scalar("SELECT coalesce(sum(amount),0) FROM adjustments WHERE order_id=? AND kind='refund' AND actor=?")
                .bind(order).bind(me.id).fetch_one(&mut *c).await?;
            check(
                in_base(c, &prior.currency, amount + previous).await? <= limit,
                "refund_limit",
            )?;
        }
        let method = id(data, "method")?;
        check(
            typed::<Method>(c, "method", method).await?.active,
            "payment_invalid",
        )?;
        let full = prior.refunded + amount == total;
        if full && data["restock"] == true {
            stock(c, me.id, &prior.cart.lines, &[]).await?;
        }
        insert(
            c,
            me.id,
            order,
            &Tender {
                method,
                amount: -amount,
                tendered: -amount,
                share: "refund".into(),
            },
        )
        .await?;
        sqlx::query(
            "UPDATE orders SET status=?,refunded=refunded+?,revision=revision+1 WHERE id=?",
        )
        .bind(if full { "refunded" } else { "paid" })
        .bind(amount)
        .bind(order)
        .execute(&mut *c)
        .await?;
        amount
    };
    sqlx::query("INSERT INTO adjustments(order_id,kind,amount,reason,actor) VALUES(?,?,?,?,?)")
        .bind(order)
        .bind(action)
        .bind(amount)
        .bind(reason)
        .bind(me.id)
        .execute(&mut *c)
        .await?;
    let result = read(c, order).await?;
    audit(
        c,
        Some(me.id),
        action,
        &format!("order/{order}"),
        prior,
        json!({"order":result,"reason":reason,"restock":data["restock"]}),
    )
    .await?;
    Ok(json!(result))
}
