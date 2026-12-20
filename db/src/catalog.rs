use crate::{Error, Register, Result, auth::require, common::*, photos};
use pos_shared::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use std::path::Path;

mod validate;
const MAX_VALUE: i64 = 9_000_000_000_000;

#[derive(Deserialize)]
pub(crate) struct Edit {
    #[serde(default)]
    pub id: i64,
    pub kind: String,
    #[serde(default)]
    pub revision: i64,
    pub data: Value,
}

fn row(r: &SqliteRow) -> Result<Value> {
    let data: Value = serde_json::from_str(r.try_get("data")?)?;
    Ok(
        json!({"id":r.get::<i64,_>("id"),"kind":r.get::<String,_>("kind"),"revision":r.get::<i64,_>("revision"),"data":data}),
    )
}

pub(crate) async fn fetch(c: &mut SqliteConnection, kind: &str, id: i64) -> Result<Value> {
    let r = sqlx::query("SELECT * FROM records WHERE id=? AND kind=?")
        .bind(id)
        .bind(kind)
        .fetch_optional(c)
        .await?
        .ok_or(Error::Code("missing"))?;
    row(&r)
}

pub(crate) async fn typed<T: DeserializeOwned>(
    c: &mut SqliteConnection,
    kind: &str,
    id: i64,
) -> Result<T> {
    let row: Option<String> = sqlx::query_scalar("SELECT data FROM records WHERE id=? AND kind=?")
        .bind(id)
        .bind(kind)
        .fetch_optional(c)
        .await?;
    Ok(serde_json::from_str(&row.ok_or(Error::Code("missing"))?)?)
}

pub(crate) async fn insert(
    c: &mut SqliteConnection,
    actor: i64,
    kind: &str,
    data: impl Serialize,
) -> Result<i64> {
    let id = sqlx::query("INSERT INTO records(kind,data) VALUES (?,?)")
        .bind(kind)
        .bind(serde_json::to_string(&data)?)
        .execute(&mut *c)
        .await?
        .last_insert_rowid();
    audit(
        c,
        Some(actor),
        "record_save",
        &format!("{kind}/{id}"),
        (),
        data,
    )
    .await?;
    Ok(id)
}

pub(crate) async fn replace(
    c: &mut SqliteConnection,
    actor: i64,
    kind: &str,
    id: i64,
    revision: i64,
    data: impl Serialize,
) -> Result<()> {
    let old = fetch(c, kind, id).await?;
    let changed = sqlx::query(
        "UPDATE records SET data=?, revision=revision+1 WHERE id=? AND kind=? AND revision=?",
    )
    .bind(serde_json::to_string(&data)?)
    .bind(id)
    .bind(kind)
    .bind(revision)
    .execute(&mut *c)
    .await?
    .rows_affected();
    check(changed == 1, "conflict")?;
    audit(
        c,
        Some(actor),
        "record_save",
        &format!("{kind}/{id}"),
        &old["data"],
        data,
    )
    .await
}

async fn add_rate(c: &mut SqliteConnection, actor: i64, currency: i64, rate: i64) -> Result<()> {
    if rate > 0 {
        sqlx::query("INSERT INTO rates(currency,rate,actor) VALUES(?,?,?)")
            .bind(currency)
            .bind(rate)
            .bind(actor)
            .execute(c)
            .await?;
    }
    Ok(())
}

pub(crate) async fn base(c: &mut SqliteConnection) -> Result<Currency> {
    let id = get_setting(c, "base").await?;
    typed(c, "currency", id).await
}

async fn prepare_mode(c: &mut SqliteConnection, actor: i64, mode: &str) -> Result<()> {
    check(matches!(mode, "retail" | "restaurant"), "invalid")?;
    if mode == "retail" && get_setting::<i64>(c, "retail_type").await? == 0 {
        // Give retail sales a stable identity independent of editable restaurant services.
        let sale = OrderType {
            name: Label::new(
                &pos_i18n::bundled("en")["retail_sale"],
                &pos_i18n::bundled("ar")["retail_sale"],
            ),
            service: "retail".into(),
            active: true,
        };
        let id = insert(c, actor, "order_type", sale).await?;
        set_setting(c, "retail_type", id).await?;
    }
    Ok(())
}

pub(crate) async fn initialize(c: &mut SqliteConnection, actor: i64, setup: &Setup) -> Result<()> {
    prepare_mode(c, actor, &setup.business_mode).await?;
    set_setting(c, "business_mode", &setup.business_mode).await?;
    let code = setup.code.trim().to_ascii_uppercase();
    let currency = Currency {
        name: Label::new(
            &pos_i18n::bundled("en")
                .get(&code)
                .cloned()
                .unwrap_or(code.clone()),
            &pos_i18n::bundled("ar")
                .get(&code)
                .cloned()
                .unwrap_or(code.clone()),
        ),
        code,
        symbol: setup.symbol.clone(),
        decimals: setup.decimals,
        rate: 1_000_000,
        active: true,
        position: if !setup.symbol.is_ascii() {
            "after"
        } else {
            "before"
        }
        .into(),
    };
    validate::currency(&currency)?;
    let base = insert(c, actor, "currency", &currency).await?;
    add_rate(c, actor, base, currency.rate).await?;
    set_setting(c, "base", base).await?;
    set_setting(
        c,
        "profile",
        Profile {
            name: Label::both(&setup.business),
            ..Default::default()
        },
    )
    .await?;
    set_setting(
        c,
        "appearance",
        Appearance {
            theme: "system".into(),
            accent: "violet".into(),
            digits: "system".into(),
            date_format: "local".into(),
            columns: 0,
            ..Default::default()
        },
    )
    .await?;
    set_setting(
        c,
        "policy",
        Policy {
            idle_minutes: 15,
            backup_hours: 24,
            receipt_language: "user".into(),
            receipt_width: 80,
            printer: "dialog".into(),
            overtime_bps: 15000,
            day_minutes: 480,
            ..Default::default()
        },
    )
    .await?;
    let en = pos_i18n::bundled("en");
    let ar = pos_i18n::bundled("ar");
    let label = |key: &str| Label::new(&en[key], &ar[key]);
    for (name, cash) in [(label("cash_name"), true), (label("card_name"), false)] {
        insert(
            c,
            actor,
            "method",
            Method {
                name,
                cash,
                active: true,
            },
        )
        .await?;
    }
    let mut builtin = Vec::new();
    for service in ["takeaway", "dine_in"] {
        let kind = OrderType {
            name: label(service),
            service: service.to_owned(),
            active: true,
        };
        builtin.push(insert(c, actor, "order_type", kind).await?);
    }
    set_setting(c, "builtin_types", builtin).await?;
    let area = insert(
        c,
        actor,
        "area",
        Area {
            name: label("main_area"),
            active: true,
        },
    )
    .await?;
    if setup.business_mode == "restaurant" && !setup.table.trim().is_empty() {
        required(&setup.table, 80)?;
        let table = DiningTable {
            name: Label::both(&setup.table),
            area,
            seats: 4,
            x: 50,
            y: 80,
            active: true,
            merged_into: None,
        };
        insert(c, actor, "table", table).await?;
    }
    if !setup.item.trim().is_empty() {
        required(&setup.item, 140)?;
        check((0..=MAX_VALUE).contains(&setup.price), "invalid")?;
        let mut item = Item {
            name: Label::both(&setup.item),
            active: true,
            ..Default::default()
        };
        item.prices.insert(currency.code, setup.price);
        insert(c, actor, "item", item).await?;
    }
    Ok(())
}

fn permission(kind: &str) -> Result<&'static str> {
    match kind {
        "item" | "category" => Ok("items"),
        "employee" => Ok("employees"),
        "area" | "table" => Ok("tables"),
        "currency" | "tax" | "method" | "discount" | "order_type" => Ok("settings"),
        _ => Err(Error::Code("invalid")),
    }
}

async fn config(c: &mut SqliteConnection, actor: &Actor) -> Result<Value> {
    let mode: String = get_setting(c, "business_mode").await?;
    let retail = mode == "retail";
    let retail_type: i64 = get_setting(c, "retail_type").await?;
    let options = sqlx::query(
        "SELECT * FROM records WHERE kind NOT IN ('item','employee')
            AND (?1=0 OR kind NOT IN ('area','table'))
            AND (kind<>'order_type' OR (id=?2)=?1) ORDER BY id",
    )
    .bind(retail)
    .bind(retail_type)
    .fetch_all(&mut *c)
    .await?
    .iter()
    .map(row)
    .collect::<Result<Vec<_>>>()?;
    let mut result = json!({"business_mode":mode,"retail_type":retail_type,"records":options,"base":get_setting::<i64>(c,"base").await?,
        "profile":get_setting::<Value>(c,"profile").await?, "policy":get_setting::<Value>(c,"policy").await?,
        "appearance":get_setting::<Value>(c,"appearance").await?, "language":get_setting::<String>(c,"language").await?});
    if actor.can("settings") {
        result["extra"] = get_setting(c, "extra").await?;
    }
    if retail {
        result["policy"]["kitchen"] = json!(false);
        return Ok(result);
    }
    result["builtin_types"] = get_setting(c, "builtin_types").await?;
    if actor.can("sell") || actor.can("tables") {
        let rows=sqlx::query("SELECT id,table_id,status,total,currency_snapshot FROM orders WHERE table_id IS NOT NULL AND status IN ('open','held')")
            .fetch_all(&mut *c).await?;
        let mut occupied = json!({});
        for r in rows {
            let currency: Value = serde_json::from_str(r.get("currency_snapshot"))?;
            occupied[r.get::<i64, _>("table_id").to_string()] = json!({"id":r.get::<i64,_>("id"),"status":r.get::<String,_>("status"),
                "total":r.get::<i64,_>("total"),"currency":currency});
        }
        result["occupied"] = occupied;
    }
    Ok(result)
}

async fn list(c: &mut SqliteConnection, actor: &Actor, kind: &str, data: &Value) -> Result<Value> {
    let (limit, offset) = page(data);
    let query = data["query"].as_str().unwrap_or("").trim().to_lowercase();
    check(valid_text(&query, 140), "invalid")?;
    let category = data["category"].as_i64().filter(|v| *v > 0);
    let active = data["active"] == true || kind == "item" && !actor.can("items");
    let exact = if data["scan"] == true && kind == "item" && !query.is_empty() {
        // A scanner terminator should use the unique lookup indexes. Ordinary typing
        // can still search the full bilingual name and partial codes.
        sqlx::query("SELECT * FROM records WHERE kind='item' AND json_extract(data,'$.active')=1 AND id IN (
            SELECT id FROM records WHERE kind='item' AND json_extract(data,'$.barcode')<>''
              AND json_extract(data,'$.barcode')=?1 COLLATE NOCASE
            UNION SELECT id FROM records WHERE kind='item' AND json_extract(data,'$.sku')<>''
              AND json_extract(data,'$.sku')=?1 COLLATE NOCASE) LIMIT 2")
            .bind(&query).fetch_all(&mut *c).await?
    } else {
        Vec::new()
    };
    let rows = if !exact.is_empty() {
        exact
    } else if query.is_empty() {
        sqlx::query(
            "SELECT * FROM records WHERE kind=?1 AND (?2=0 OR json_extract(data,'$.active')=1)
            AND (?3 IS NULL OR json_extract(data,'$.category')=?3) ORDER BY id LIMIT ?4 OFFSET ?5",
        )
        .bind(kind)
        .bind(active)
        .bind(category)
        .bind(limit + 1)
        .bind(offset)
        .fetch_all(c)
        .await?
    } else {
        sqlx::query("SELECT * FROM records WHERE kind=?1 AND (?2=0 OR json_extract(data,'$.active')=1)
            AND (?3 IS NULL OR json_extract(data,'$.category')=?3)
            AND (instr(lower(json_extract(data,'$.name.en')),?4)>0 OR instr(json_extract(data,'$.name.ar'),?4)>0
            OR instr(lower(json_extract(data,'$.sku')),?4)>0 OR instr(lower(json_extract(data,'$.barcode')),?4)>0)
            ORDER BY CASE WHEN lower(json_extract(data,'$.sku'))=?4 OR lower(json_extract(data,'$.barcode'))=?4 THEN 0 ELSE 1 END,id
            LIMIT ?5 OFFSET ?6").bind(kind).bind(active).bind(category).bind(&query)
            .bind(limit+1).bind(offset).fetch_all(c).await?
    };
    let mut items = rows
        .iter()
        .take(limit as usize)
        .map(row)
        .collect::<Result<Vec<_>>>()?;
    if kind == "item" && !actor.can("items") {
        for item in &mut items {
            item["data"]["cost"] = Value::Null;
        }
    }
    Ok(json!({"rows":items,"more":rows.len()>limit as usize,"offset":offset,"limit":limit}))
}

async fn save(c: &mut SqliteConnection, me: &Actor, mut edit: Edit, dir: &Path) -> Result<Value> {
    require(me, permission(&edit.kind)?)?;
    let old = if edit.id > 0 {
        fetch(c, &edit.kind, edit.id).await?
    } else {
        Value::Null
    };
    let data = validate::record(c, me, &mut edit, &old["data"], dir).await?;
    let kind = &edit.kind;
    let id = if edit.id == 0 {
        insert(c, me.id, kind, &data).await?
    } else {
        replace(c, me.id, kind, edit.id, edit.revision, &data).await?;
        edit.id
    };
    if kind == "currency" && old["data"]["rate"] != data["rate"] {
        add_rate(c, me.id, id, data["rate"].as_i64().unwrap_or_default()).await?;
    }
    fetch(c, kind, id).await
}

async fn remove(c: &mut SqliteConnection, me: &Actor, kind: &str, data: &Value) -> Result<Value> {
    require(me, permission(kind)?)?;
    let record = id(data, "id")?;
    let old = fetch(c, kind, record).await?;
    check(old["revision"] == data["revision"], "conflict")?;
    if kind == "order_type" {
        check(
            !get_setting::<Vec<i64>>(c, "builtin_types")
                .await?
                .contains(&record),
            "in_use",
        )?;
    }
    if kind == "currency" {
        check(
            record != get_setting::<i64>(c, "base").await?,
            "base_required",
        )?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM records WHERE kind='item' AND json_extract(data,?) IS NOT NULL",
        )
        .bind(format!(
            "$.prices.{}",
            old["data"]["code"].as_str().unwrap_or_default()
        ))
        .fetch_one(&mut *c)
        .await?;
        check(count == 0, "in_use")?;
    }
    let in_use:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM records WHERE
        json_extract(data,'$.category')=?1 OR json_extract(data,'$.parent')=?1 OR json_extract(data,'$.tax')=?1 OR
        json_extract(data,'$.area')=?1 OR json_extract(data,'$.merged_into')=?1) OR EXISTS(SELECT 1 FROM order_lines WHERE category=?1)")
        .bind(record).fetch_one(&mut *c).await?;
    check(!in_use, "in_use")?;
    sqlx::query("DELETE FROM records WHERE id=? AND kind=?")
        .bind(record)
        .bind(kind)
        .execute(&mut *c)
        .await?;
    audit(
        c,
        Some(me.id),
        "record_delete",
        &format!("{kind}/{record}"),
        old,
        (),
    )
    .await?;
    Ok(Value::Null)
}

async fn settings(c: &mut SqliteConnection, me: &Actor, dir: &Path, data: Value) -> Result<Value> {
    require(me, "settings")?;
    let key = data["key"].as_str().ok_or(Error::Code("invalid"))?;
    let mut new = data["value"].clone();
    let old: Value = get_setting(c, key).await?;
    match key {
        "business_mode" => {
            check(me.role.owner, "denied")?;
            if new != old {
                let pending: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM orders WHERE status IN ('open','held'))",
                )
                .fetch_one(&mut *c)
                .await?;
                check(!pending, "finish_orders")?;
                prepare_mode(c, me.id, new.as_str().ok_or(Error::Code("invalid"))?).await?;
            }
        }
        "profile" => {
            let profile: Profile = serde_json::from_value(new.clone())?;
            validate::label(&profile.name, true, 140)?;
            for pair in [
                &profile.address,
                &profile.contact,
                &profile.tax_number,
                &profile.header,
                &profile.footer,
            ] {
                validate::label(pair, false, 500)?;
            }
            if !profile.logo.is_empty() {
                photos::verify(dir, &profile.logo)?;
            }
            set_setting(
                c,
                "business",
                if profile.name.en.is_empty() {
                    &profile.name.ar
                } else {
                    &profile.name.en
                },
            )
            .await?;
        }
        "appearance" => {
            let a: Appearance = serde_json::from_value(new.clone())?;
            check(
                matches!(a.theme.as_str(), "system" | "light" | "dark")
                    && matches!(a.digits.as_str(), "system" | "indic" | "western")
                    && matches!(a.accent.as_str(), "violet" | "teal" | "blue" | "rose")
                    && matches!(a.date_format.as_str(), "local" | "ymd" | "dmy" | "mdy")
                    && a.columns <= 6,
                "invalid",
            )?;
        }
        "policy" => {
            if retail_mode(c).await? && new.is_object() {
                new["kitchen"] = json!(old["kitchen"] == true);
            }
            let p: Policy = serde_json::from_value(new.clone())?;
            check(
                (1..=1440).contains(&p.idle_minutes)
                    && p.backup_hours <= 720
                    && matches!(p.receipt_width, 58 | 80)
                    && matches!(p.receipt_language.as_str(), "user" | "ar" | "en" | "both")
                    && matches!(p.printer.as_str(), "dialog" | "network" | "usb")
                    && (1..=1440).contains(&p.day_minutes)
                    && (0..=100_000).contains(&p.overtime_bps)
                    && valid_text(&p.destination, 128),
                "invalid",
            )?;
            if p.printer == "network" {
                let ip: std::net::Ipv4Addr = p
                    .destination
                    .parse()
                    .map_err(|_| Error::Code("printer_address"))?;
                check(ip.is_private() || ip.is_link_local(), "printer_address")?;
            }
            if p.printer == "usb" {
                required(&p.destination, 128)?;
            }
            set_setting(c, "idle_minutes", p.idle_minutes).await?;
        }
        "base" => {
            validate::rebase(c, me, new.as_i64().ok_or(Error::Code("invalid"))?).await?;
        }
        "language" => {
            let lang = new.as_str().ok_or(Error::Code("invalid"))?;
            let langs: Value = get_setting(c, "languages").await?;
            check(
                matches!(lang, "ar" | "en") || langs.get(lang).is_some(),
                "invalid",
            )?;
        }
        "extra" => {
            check(
                new.as_object().is_some_and(|map| {
                    map.len() <= 100
                        && map.iter().all(|(k, v)| {
                            !k.is_empty()
                                && valid_text(k, 60)
                                && v.as_str().is_some_and(|s| valid_text(s, 500))
                        })
                }),
                "invalid",
            )?;
        }
        _ => return Err(Error::Code("invalid")),
    }
    set_setting(c, key, &new).await?;
    audit(c, Some(me.id), "settings_save", key, old, new).await?;
    config(c, me).await
}

impl Register {
    pub(crate) async fn catalog(
        &self,
        c: &mut SqliteConnection,
        me: &Actor,
        action: &str,
        mut data: Value,
    ) -> Result<Value> {
        let dir = self.data_path().join("images");
        if matches!(data["kind"].as_str(), Some("area" | "table" | "order_type")) {
            check(!retail_mode(c).await?, "denied")?;
            if data["kind"] == "order_type" && data["id"].as_i64().is_some_and(|id| id > 0) {
                check(
                    data["id"] != get_setting::<i64>(c, "retail_type").await?,
                    "denied",
                )?;
            }
        }
        match action {
            "config" => config(c, me).await,
            "settings_save" => {
                let policy = data["key"] == "policy";
                let saved = settings(c, me, &dir, data).await?;
                if policy && let Some(apply) = self.startup_setting {
                    apply(saved["policy"]["autostart"] == true)?;
                }
                Ok(saved)
            }
            "upload" => {
                let kind = data["kind"].as_str().unwrap_or_default();
                let permission = match kind {
                    "employee" => "employees",
                    "user" => "users",
                    "item" => "items",
                    "profile" => "settings",
                    _ => return Err(Error::Code("invalid")),
                };
                require(me, permission)?;
                let content = serde_json::from_value(data["content"].take())?;
                let key = photos::upload(&dir, content).await?;
                audit(c, Some(me.id), "upload", permission, (), &key).await?;
                Ok(json!(key))
            }
            "images" => photos::load(&dir, &data),
            "record_save" => save(c, me, serde_json::from_value(data)?, &dir).await,
            "record_delete" => {
                let kind = data["kind"].as_str().unwrap_or_default();
                remove(c, me, kind, &data).await
            }
            "record" | "records" => {
                let kind = data["kind"].as_str().unwrap_or_default();
                let can_read = me.can(permission(kind)?)
                    || (kind == "item" && (me.can("sell") || me.can("reports")))
                    || (kind == "employee" && me.can("payroll"));
                check(can_read, "denied")?;
                if action == "records" {
                    return list(c, me, kind, &data).await;
                }
                let mut record = fetch(c, kind, id(&data, "id")?).await?;
                if kind == "item" && !me.can("items") {
                    record["data"]["cost"] = Value::Null;
                }
                Ok(record)
            }
            "rates" => {
                require(me, "settings")?;
                let (limit, offset) = page(&data);
                let rows=sqlx::query("SELECT rates.*,users.display_name FROM rates JOIN users ON actor=users.id WHERE currency=? ORDER BY rates.id DESC LIMIT ? OFFSET ?")
                    .bind(id(&data,"id")?).bind(limit).bind(offset).fetch_all(c).await?;
                Ok(Value::Array(
                    rows.iter()
                        .map(|r| {
                            json!({"occurred":r.get::<i64,_>("occurred"),
                    "actor":r.get::<String,_>("display_name"),"rate":r.get::<i64,_>("rate")})
                        })
                        .collect(),
                ))
            }
            _ => Err(Error::Code("invalid")),
        }
    }
}
