use super::*;
use rand_core::{OsRng, RngCore};

async fn log(
    c: &mut SqliteConnection,
    actor: i64,
    action: &str,
    before: &Cart,
    after: &Cart,
) -> Result<()> {
    sqlx::query("INSERT INTO transfers(order_id,other_order,action,from_type,to_type,from_table,to_table,actor) VALUES(?,?,?,?,?,?,?,?)")
        .bind(before.id).bind((before.id!=after.id).then_some(after.id)).bind(action)
        .bind(before.order_type).bind(after.order_type).bind(before.table_id).bind(after.table_id).bind(actor).execute(c).await?;
    Ok(())
}

pub(super) async fn run(c: &mut SqliteConnection, me: &Actor, data: &Value) -> Result<Value> {
    let order = id(data, "id")?;
    let sale = read(c, order).await?;
    check_edit(&sale, id(data, "revision")?)?;
    let action = data["mode"].as_str().unwrap_or("");
    let mut draft = sale.cart.clone();
    let target = match action {
        "move" => {
            draft.order_type = id(data, "order_type")?;
            draft.table_id = data["table_id"].as_i64();
            check(
                draft.table_id != sale.cart.table_id || draft.order_type != sale.cart.order_type,
                "invalid",
            )?;
            if draft.order_type != sale.cart.order_type {
                require(me, "transfers")?;
            }
            if draft.table_id.is_some()
                && sale.cart.table_id.is_some()
                && draft.table_id != sale.cart.table_id
            {
                require(me, "moves")?;
            }
            destination(c, &draft, false).await?;
            if draft.table_id.is_some() {
                draft.number = None;
            } else if draft.number.is_none() {
                draft.number = Some(next_number(c).await?);
            }
            store(c, me.id, &draft, &sale.currency, &sale.status, &sale.bill).await?
        }
        "merge" => {
            require(me, "transfers")?;
            require(me, "moves")?;
            let dest = read(c, id(data, "target")?).await?;
            check_edit(&dest, id(data, "target_revision")?)?;
            check(
                dest.cart.id != order && dest.cart.table_id.is_some() && draft.table_id.is_some(),
                "table_invalid",
            )?;
            let mut merged = dest.cart.clone();
            merged.lines = pos_core::merge_items(&dest.cart, &draft).map_err(Error::Code)?;
            merged.discount = Reduction::default();
            let bill = calculate(&merged).map_err(Error::Code)?;
            check(
                bill.totals.total == dest.bill.totals.total + sale.bill.totals.total,
                "split_invalid",
            )?;
            sqlx::query("UPDATE orders SET status='merged',revision=revision+1 WHERE id=?")
                .bind(order)
                .execute(&mut *c)
                .await?;
            let target = store(c, me.id, &merged, &dest.currency, "open", &bill).await?;
            let changed = read(c, target).await?;
            audit(
                c,
                Some(me.id),
                "merge",
                &format!("order/{target}"),
                dest,
                changed,
            )
            .await?;
            target
        }
        "split" => {
            require(me, "transfers")?;
            require(me, "moves")?;
            check(draft.table_id.is_some(), "table_required")?;
            let quantities: Vec<i64> = serde_json::from_value(data["quantities"].clone())?;
            let (left, right) = pos_core::split_items(&draft, &quantities).map_err(Error::Code)?;
            draft.lines = left;
            draft.discount = Reduction::default();
            let split = Cart {
                token: format!("split-{:016x}{:016x}", OsRng.next_u64(), OsRng.next_u64()),
                id: 0,
                revision: 0,
                table_id: Some(id(data, "table_id")?),
                lines: right,
                ..draft.clone()
            };
            destination(c, &split, false).await?;
            let original_bill = calculate(&draft).map_err(Error::Code)?;
            let new_bill = calculate(&split).map_err(Error::Code)?;
            check(
                original_bill.totals.total + new_bill.totals.total == sale.bill.totals.total,
                "split_invalid",
            )?;
            store(
                c,
                me.id,
                &draft,
                &sale.currency,
                &sale.status,
                &original_bill,
            )
            .await?;
            let target = store(c, me.id, &split, &sale.currency, &sale.status, &new_bill).await?;
            let created = read(c, target).await?;
            audit(
                c,
                Some(me.id),
                "split",
                &format!("order/{target}"),
                (),
                created,
            )
            .await?;
            target
        }
        _ => return Err(Error::Code("invalid")),
    };
    let result = read(c, target).await?;
    log(c, me.id, action, &sale.cart, &result.cart).await?;
    let after = read(c, order).await?;
    audit(
        c,
        Some(me.id),
        action,
        &format!("order/{order}"),
        sale,
        after,
    )
    .await?;
    Ok(json!(result))
}

pub(super) async fn history(c: &mut SqliteConnection, data: &Value) -> Result<Value> {
    let order = id(data, "id")?;
    let rows = sqlx::query(
        "SELECT t.*,u.display_name FROM transfers t JOIN users u ON u.id=t.actor
        WHERE order_id=? OR other_order=? ORDER BY t.id DESC LIMIT 200",
    )
    .bind(order)
    .bind(order)
    .fetch_all(&mut *c)
    .await?;
    let transfers=rows.iter().map(|r|json!({"action":r.get::<String,_>("action"),"actor":r.get::<String,_>("display_name"),
        "from_type":r.get::<i64,_>("from_type"),"to_type":r.get::<i64,_>("to_type"),
        "from_table":r.get::<Option<i64>,_>("from_table"),"to_table":r.get::<Option<i64>,_>("to_table"),
        "order_id":r.get::<i64,_>("order_id"),"other_order":r.get::<Option<i64>,_>("other_order"),
        "occurred":r.get::<i64,_>("occurred")})).collect::<Vec<_>>();
    let rows=sqlx::query("SELECT a.*,u.display_name FROM adjustments a JOIN users u ON a.actor=u.id WHERE order_id=? ORDER BY a.id DESC")
        .bind(order).fetch_all(c).await?;
    let adjustments=rows.iter().map(|r|json!({"action":r.get::<String,_>("kind"),"actor":r.get::<String,_>("display_name"),
        "amount":r.get::<i64,_>("amount"),"reason":r.get::<String,_>("reason"),"occurred":r.get::<i64,_>("occurred")})).collect::<Vec<_>>();
    Ok(json!({"transfers":transfers,"adjustments":adjustments}))
}
