use crate::{Error, Result};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use sqlx::SqliteConnection;

pub(crate) fn check(condition: bool, code: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::Code(code))
    }
}

pub(crate) fn valid_text(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
}

pub(crate) fn required(value: &str, max: usize) -> Result<()> {
    check(
        !value.trim().is_empty() && valid_text(value, max),
        "invalid",
    )
}

pub(crate) fn id(value: &Value, name: &str) -> Result<i64> {
    value[name]
        .as_i64()
        .filter(|v| *v > 0)
        .ok_or(Error::Code("invalid"))
}

pub(crate) async fn get_setting<T: DeserializeOwned + Default>(
    c: &mut SqliteConnection,
    key: &str,
) -> Result<T> {
    let row: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key=?")
        .bind(key)
        .fetch_optional(c)
        .await?;
    row.map(|v| serde_json::from_str(&v))
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(Into::into)
}

pub(crate) async fn retail_mode(c: &mut SqliteConnection) -> Result<bool> {
    Ok(get_setting::<String>(c, "business_mode").await? == "retail")
}

pub(crate) async fn set_setting(
    c: &mut SqliteConnection,
    key: &str,
    value: impl Serialize,
) -> Result<()> {
    sqlx::query("INSERT INTO settings(key,value) VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value")
        .bind(key).bind(serde_json::to_string(&value)?).execute(c).await?;
    Ok(())
}

pub(crate) async fn audit(
    c: &mut SqliteConnection,
    actor: Option<i64>,
    action: &str,
    subject: &str,
    old: impl Serialize,
    new: impl Serialize,
) -> Result<()> {
    sqlx::query("INSERT INTO audit(actor,action,subject,old_value,new_value) VALUES (?,?,?,?,?)")
        .bind(actor)
        .bind(action)
        .bind(subject)
        .bind(serde_json::to_string(&old)?)
        .bind(serde_json::to_string(&new)?)
        .execute(c)
        .await?;
    Ok(())
}

pub(crate) fn page(value: &Value) -> (i64, i64) {
    let limit = value["limit"].as_i64().unwrap_or(50).clamp(1, 200);
    let offset = value["offset"].as_i64().unwrap_or(0).clamp(0, 100_000_000);
    (limit, offset)
}
