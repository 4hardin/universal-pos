use crate::{Error, Result, auth::require, catalog::typed, common::*};
use chrono::{Local, NaiveDateTime, TimeZone, Utc};
use pos_shared::{Actor, Employee, Policy, Reward, Salary, Workday};
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};
use std::collections::BTreeMap;

fn text<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data[key].as_str().ok_or(Error::Code("invalid"))
}
fn time(value: &str) -> Result<i64> {
    let date = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M")
        .map_err(|_| Error::Code("date_invalid"))?;
    Local
        .from_local_datetime(&date)
        .single()
        .map(|v| v.timestamp())
        .ok_or(Error::Code("date_invalid"))
}
fn local_date(timestamp: i64) -> Result<String> {
    Ok(Local
        .timestamp_opt(timestamp, 0)
        .single()
        .ok_or(Error::Code("date_invalid"))?
        .format("%Y-%m-%d")
        .to_string())
}

pub async fn request(
    c: &mut SqliteConnection,
    me: &Actor,
    action: &str,
    data: Value,
) -> Result<Value> {
    match action {
        "salary" | "reward" | "payroll" | "employee_history" => require(me, "payroll")?,
        "staff" => check(me.can("employees") || me.can("payroll"), "denied")?,
        _ => require(me, "employees")?,
    }
    match action {
        "payroll" | "attendance" => report(c, action, &data).await,
        "staff" => staff(c, &data).await,
        _ => {
            let employee = id(&data, "employee")?;
            let person: Employee = typed(c, "employee", employee).await?;
            match action {
                "clock" => clock(c, me, employee, &person).await,
                "shift" => shift(c, me, employee, &data).await,
                "correction" => correction(c, me, employee, &data).await,
                "employee_history" => history(c, employee).await,
                "salary" => salary(c, me, employee, &data).await,
                "reward" => reward(c, me, employee, &data).await,
                _ => Err(Error::Code("invalid")),
            }
        }
    }
}

async fn staff(c: &mut SqliteConnection, data: &Value) -> Result<Value> {
    let (limit, offset) = page(data);
    let rows=sqlx::query("SELECT r.id,json_extract(r.data,'$.name') AS name,json_extract(r.data,'$.active') AS active,
        a.clock_in FROM records r LEFT JOIN attendance a ON a.employee=r.id AND a.clock_out IS NULL
        WHERE kind='employee' ORDER BY r.id LIMIT ? OFFSET ?").bind(limit).bind(offset).fetch_all(c).await?;
    let staff=rows.into_iter().map(|row|{
        let name:Value=serde_json::from_str(row.get("name"))?;
        Ok(json!({"id":row.get::<i64,_>("id"),"name":name,"active":row.get::<bool,_>("active"),"clock_in":row.get::<Option<i64>,_>("clock_in")}))
    }).collect::<Result<Vec<_>>>()?;
    Ok(json!(staff))
}

async fn clock(
    c: &mut SqliteConnection,
    me: &Actor,
    employee: i64,
    person: &Employee,
) -> Result<Value> {
    let now = Utc::now().timestamp();
    let existing: Option<(i64, i64)> =
        sqlx::query_as("SELECT id,clock_in FROM attendance WHERE employee=? AND clock_out IS NULL")
            .bind(employee)
            .fetch_optional(&mut *c)
            .await?;
    let (id, action, before, after) = if let Some((id, start)) = existing {
        check(now > start, "clock_invalid")?;
        sqlx::query("UPDATE attendance SET clock_out=? WHERE id=?")
            .bind(now)
            .bind(id)
            .execute(&mut *c)
            .await?;
        (
            id,
            "clock_out",
            json!({"employee":employee,"clock_in":start}),
            json!({"employee":employee,"clock_in":start,"clock_out":now}),
        )
    } else {
        let date = local_date(now)?;
        check(
            person.active
                && person.hire_date <= date
                && (person.end_date.is_empty() || date <= person.end_date),
            "employee_inactive",
        )?;
        let row = sqlx::query("INSERT INTO attendance(employee,clock_in) VALUES (?,?)")
            .bind(employee)
            .bind(now)
            .execute(&mut *c)
            .await?;
        (
            row.last_insert_rowid(),
            "clock_in",
            Value::Null,
            json!({"employee":employee,"clock_in":now}),
        )
    };
    audit(
        c,
        Some(me.id),
        action,
        &format!("attendance/{id}"),
        before,
        &after,
    )
    .await?;
    Ok(after)
}

async fn shift(c: &mut SqliteConnection, me: &Actor, employee: i64, data: &Value) -> Result<Value> {
    let day = text(data, "day")?;
    let date = pos_core::date(day).map_err(Error::Code)?;
    let start = time(&format!("{day}T{}", text(data, "start")?))?;
    let mut finish = time(&format!("{day}T{}", text(data, "finish")?))?;
    if finish < start {
        finish = time(&format!(
            "{}T{}",
            date.succ_opt().ok_or(Error::Code("date_invalid"))?,
            text(data, "finish")?
        ))?;
    }
    check(finish > start && finish - start <= 90000, "clock_invalid")?;
    let conflict: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM shifts WHERE employee=? AND day<>? AND start<? AND finish>?)",
    )
    .bind(employee)
    .bind(day)
    .bind(finish)
    .bind(start)
    .fetch_one(&mut *c)
    .await?;
    check(!conflict, "overlap")?;
    let prior: Option<(i64, i64)> =
        sqlx::query_as("SELECT start,finish FROM shifts WHERE employee=? AND day=?")
            .bind(employee)
            .bind(day)
            .fetch_optional(&mut *c)
            .await?;
    let id:i64=sqlx::query_scalar("INSERT INTO shifts(employee,day,start,finish) VALUES(?,?,?,?)
        ON CONFLICT(employee,day) DO UPDATE SET start=excluded.start,finish=excluded.finish RETURNING id")
        .bind(employee).bind(day).bind(start).bind(finish).fetch_one(&mut *c).await?;
    audit(c, Some(me.id), "shift", &format!("shift/{id}"), prior, data).await?;
    Ok(json!(id))
}

async fn correction(
    c: &mut SqliteConnection,
    me: &Actor,
    employee: i64,
    data: &Value,
) -> Result<Value> {
    let reason = text(data, "reason")?.trim();
    required(reason, 500)?;
    let start = time(text(data, "clock_in")?)?;
    let finish = time(text(data, "clock_out")?)?;
    check(
        finish > start && finish - start <= 90000 && finish <= Utc::now().timestamp(),
        "clock_invalid",
    )?;
    let id = data["id"].as_i64().unwrap_or_default();
    let conflict:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM attendance WHERE employee=? AND id<>? AND clock_in<? AND (clock_out IS NULL OR clock_out>?))")
        .bind(employee).bind(id).bind(finish).bind(start).fetch_one(&mut *c).await?;
    check(!conflict, "overlap")?;
    let prior: Option<(i64, Option<i64>, String)> = sqlx::query_as(
        "SELECT clock_in,clock_out,reason FROM attendance WHERE employee=? AND id=?",
    )
    .bind(employee)
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let id = if id > 0 {
        check(prior.is_some(), "missing")?;
        sqlx::query("UPDATE attendance SET clock_in=?,clock_out=?,reason=? WHERE id=?")
            .bind(start)
            .bind(finish)
            .bind(reason)
            .bind(id)
            .execute(&mut *c)
            .await?;
        id
    } else {
        sqlx::query("INSERT INTO attendance(employee,clock_in,clock_out,reason) VALUES (?,?,?,?)")
            .bind(employee)
            .bind(start)
            .bind(finish)
            .bind(reason)
            .execute(&mut *c)
            .await?
            .last_insert_rowid()
    };
    audit(
        c,
        Some(me.id),
        "correction",
        &format!("attendance/{id}"),
        prior,
        data,
    )
    .await?;
    Ok(json!(id))
}

async fn salary(
    c: &mut SqliteConnection,
    me: &Actor,
    employee: i64,
    data: &Value,
) -> Result<Value> {
    let s: Salary = serde_json::from_value(data.clone())?;
    pos_core::date(&s.effective).map_err(Error::Code)?;
    check(
        (0..=9_000_000_000_000).contains(&s.amount)
            && matches!(s.frequency.as_str(), "hourly" | "daily" | "monthly"),
        "invalid",
    )?;
    let prior: Option<(i64, String)> =
        sqlx::query_as("SELECT amount,frequency FROM salaries WHERE employee=? AND effective=?")
            .bind(employee)
            .bind(&s.effective)
            .fetch_optional(&mut *c)
            .await?;
    let id:i64=sqlx::query_scalar("INSERT INTO salaries(employee,effective,amount,frequency) VALUES(?,?,?,?)
        ON CONFLICT(employee,effective) DO UPDATE SET amount=excluded.amount,frequency=excluded.frequency RETURNING id")
        .bind(employee).bind(&s.effective).bind(s.amount).bind(&s.frequency).fetch_one(&mut *c).await?;
    audit(
        c,
        Some(me.id),
        "salary",
        &format!("salary/{id}"),
        prior,
        data,
    )
    .await?;
    Ok(json!(id))
}

async fn reward(
    c: &mut SqliteConnection,
    me: &Actor,
    employee: i64,
    data: &Value,
) -> Result<Value> {
    let r: Reward = serde_json::from_value(data.clone())?;
    pos_core::date(&r.day).map_err(Error::Code)?;
    required(&r.reason, 500)?;
    check(
        (r.kind == "note" && r.amount == 0)
            || ((1..=9_000_000_000_000).contains(&r.amount)
                && matches!(r.kind.as_str(), "bonus" | "commission" | "deduction")),
        "invalid",
    )?;
    let id = sqlx::query("INSERT INTO rewards(employee,day,kind,amount,reason) VALUES(?,?,?,?,?)")
        .bind(employee)
        .bind(&r.day)
        .bind(&r.kind)
        .bind(r.amount)
        .bind(&r.reason)
        .execute(&mut *c)
        .await?
        .last_insert_rowid();
    audit(c, Some(me.id), "reward", &format!("reward/{id}"), (), data).await?;
    Ok(json!(id))
}

async fn salaries(c: &mut SqliteConnection, employee: i64, to: &str) -> Result<Vec<Salary>> {
    Ok(sqlx::query("SELECT effective,amount,frequency FROM salaries WHERE employee=? AND effective<=? ORDER BY effective DESC")
        .bind(employee).bind(to).fetch_all(c).await?.iter().map(|r|Salary{
            effective:r.get("effective"),amount:r.get("amount"),frequency:r.get("frequency")
        }).collect())
}
async fn rewards(
    c: &mut SqliteConnection,
    employee: i64,
    from: &str,
    to: &str,
) -> Result<Vec<Reward>> {
    Ok(sqlx::query("SELECT day,kind,amount,reason FROM rewards WHERE employee=? AND day BETWEEN ? AND ? ORDER BY day DESC,id DESC")
        .bind(employee).bind(from).bind(to).fetch_all(c).await?.iter().map(|r|Reward{
            day:r.get("day"),kind:r.get("kind"),amount:r.get("amount"),reason:r.get("reason")
        }).collect())
}
async fn history(c: &mut SqliteConnection, employee: i64) -> Result<Value> {
    let salaries = salaries(c, employee, "2200-12-31").await?;
    let rewards = rewards(c, employee, "1900-01-01", "2200-12-31").await?;
    Ok(json!({"salaries":salaries,"rewards":rewards}))
}

#[derive(Default)]
struct Day {
    shift: Option<(i64, i64)>,
    clocks: Vec<Value>,
    worked: i64,
}

async fn days(
    c: &mut SqliteConnection,
    employee: i64,
    from: &str,
    to: &str,
) -> Result<BTreeMap<String, Day>> {
    let mut map = BTreeMap::<String, Day>::new();
    for row in
        sqlx::query("SELECT day,start,finish FROM shifts WHERE employee=? AND day BETWEEN ? AND ?")
            .bind(employee)
            .bind(from)
            .bind(to)
            .fetch_all(&mut *c)
            .await?
    {
        map.entry(row.get("day")).or_default().shift = Some((row.get("start"), row.get("finish")));
    }
    let first = time(&format!("{from}T00:00"))?;
    let last = time(&format!(
        "{}T00:00",
        pos_core::date(to)
            .map_err(Error::Code)?
            .succ_opt()
            .ok_or(Error::Code("date_invalid"))?
    ))?;
    for r in sqlx::query("SELECT id,clock_in,clock_out,reason FROM attendance WHERE employee=? AND clock_in>=? AND clock_in<? ORDER BY clock_in")
        .bind(employee).bind(first).bind(last).fetch_all(c).await?{
        let start:i64=r.get("clock_in");
        let finish:Option<i64>=r.get("clock_out");
        let entry=map.entry(local_date(start)?).or_default();
        if let Some(finish)=finish{entry.worked+=finish-start;}
        entry.clocks.push(json!({"id":r.get::<i64,_>("id"),"clock_in":start,"clock_out":finish,"reason":r.get::<String,_>("reason")}));
    }
    Ok(map)
}

pub async fn report(c: &mut SqliteConnection, action: &str, data: &Value) -> Result<Value> {
    let (from, to) = (text(data, "from")?, text(data, "to")?);
    let (a, b) = pos_core::period(from, to).map_err(Error::Code)?;
    let employee = data["employee"].as_i64().filter(|id| *id > 0);
    let prefs: Policy = get_setting(c, "policy").await?;
    let (limit, offset) = page(data);
    let people=sqlx::query("SELECT id,data FROM records WHERE kind='employee' AND (?1 IS NULL OR id=?1)
        AND json_extract(data,'$.hire_date')<=?2 AND (coalesce(json_extract(data,'$.end_date'),'')='' OR json_extract(data,'$.end_date')>=?3)
        ORDER BY id LIMIT ?4 OFFSET ?5")
        .bind(employee).bind(to).bind(from).bind(limit+1).bind(offset).fetch_all(&mut *c).await?;
    let mut rows = Vec::new();
    let mut sums = Vec::new();
    let now = Utc::now().timestamp();
    for row in people.iter().take(limit as usize) {
        let id: i64 = row.get("id");
        let person: Employee = serde_json::from_str(row.get("data"))?;
        let events = days(c, id, from, to).await?;
        let mut work = Vec::new();
        for day in a.iter_days().take_while(|d| *d <= b) {
            let date = day.to_string();
            if date < person.hire_date || (!person.end_date.is_empty() && date > person.end_date) {
                continue;
            }
            let mut workday = Workday {
                date: date.clone(),
                ..Default::default()
            };
            if let Some(event) = events.get(&date) {
                workday.minutes = event.worked / 60;
                if let Some((start, end)) = event.shift {
                    let first = event.clocks.first().and_then(|v| v["clock_in"].as_i64());
                    workday.scheduled = (end - start) / 60;
                    workday.late = first
                        .map(|time| (time - start).max(0) / 60)
                        .unwrap_or_default();
                    workday.absent = now > end && first.is_none();
                }
                if action == "attendance" {
                    rows.push(json!({"employee":id,"name":person.name,"day":workday,"shift":event.shift,
                        "clocks":event.clocks,"overtime":pos_core::overtime(&workday,prefs.day_minutes)}));
                }
            }
            work.push(workday);
        }
        if action == "payroll" {
            let salary = salaries(c, id, to).await?;
            let rewards = rewards(c, id, from, to).await?;
            let pay = pos_core::payroll(
                &work,
                &salary,
                &rewards,
                prefs.day_minutes,
                prefs.overtime_bps,
            )
            .map_err(Error::Code)?;
            rows.push(json!({"employee":id,"name":person.name,"pay":pay,"salary":salary.first(),"rewards":rewards}));
            sums.push(pay);
        }
    }
    if action == "attendance" {
        rows.sort_by(|a, b| b["day"]["date"].as_str().cmp(&a["day"]["date"].as_str()));
    }
    let totals = pos_core::total_pay(sums).map_err(Error::Code)?;
    Ok(json!({"rows":rows,"totals":totals,"more":people.len()>limit as usize,"from":from,"to":to}))
}
