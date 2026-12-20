use pos_db::Register;
use pos_i18n::Locale;
use serde_json::{Value, json};
use std::io::{BufWriter, Write};
use tauri::State;

fn cell(value: &str) -> String {
    let unsafe_formula =
        value.trim_start().starts_with(['=', '+', '-', '@']) && value.parse::<f64>().is_err();
    let quoted = value.replace('"', "\"\"");
    format!("\"{}{quoted}\"", if unsafe_formula { "'" } else { "" })
}

fn line(output: &mut impl Write, fields: impl IntoIterator<Item = String>) -> Result<(), String> {
    let fields = fields.into_iter().map(|v| cell(&v)).collect::<Vec<_>>();
    write!(output, "{}\r\n", fields.join(",")).map_err(|_| "storage".into())
}

async fn request(db: &Register, name: &str, args: Value) -> Result<Value, String> {
    db.request(name, args).await.map_err(|e| e.to_string())
}

async fn payroll(
    db: &Register,
    locale: &Locale,
    mut filter: Value,
    out: &mut impl Write,
) -> Result<(), String> {
    let config = request(db, "config", Value::Null).await?;
    let currency = config["records"]
        .as_array()
        .and_then(|items| items.iter().find(|r| r["id"] == config["base"]))
        .ok_or("missing")?;
    let decimals = currency["data"]["decimals"].as_u64().ok_or("invalid")? as u8;
    let code = currency["data"]["code"].as_str().unwrap_or_default();
    let counts = ["days", "minutes", "late", "absences", "overtime_minutes"];
    let amounts = [
        "regular",
        "overtime",
        "bonus",
        "commission",
        "deduction",
        "gross",
        "net",
    ];
    line(
        out,
        ["employee", "from", "to", "currency"]
            .iter()
            .chain(counts.iter())
            .chain(amounts.iter())
            .map(|k| locale.t(k)),
    )?;
    let mut offset = 0;
    loop {
        filter["offset"] = json!(offset);
        filter["limit"] = json!(100);
        let result = request(db, "payroll", filter.clone()).await?;
        for record in result["rows"].as_array().ok_or("invalid")? {
            let mut values = vec![
                locale.name(&record["name"]),
                result["from"].as_str().unwrap_or_default().into(),
                result["to"].as_str().unwrap_or_default().into(),
                code.into(),
            ];
            for key in counts {
                values.push(record["pay"][key].to_string());
            }
            for key in amounts {
                values.push(pos_core::amount_input(
                    record["pay"][key].as_i64().unwrap_or_default(),
                    decimals,
                ));
            }
            line(out, values)?;
        }
        if result["more"] != true {
            break;
        }
        offset += 100;
    }
    Ok(())
}

async fn report(
    db: &Register,
    locale: &Locale,
    filter: Value,
    out: &mut impl Write,
) -> Result<(), String> {
    let data = request(db, "report", filter).await?;
    let currency = &data["currency"];
    let decimals = currency["decimals"].as_u64().ok_or("invalid")? as u8;
    let money = |v: &Value| pos_core::amount_input(v.as_i64().unwrap_or_default(), decimals);
    let value = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    line(
        out,
        [
            locale.t("from"),
            value(&data["from"]),
            locale.t("to"),
            value(&data["to"]),
            locale.t("currency"),
            value(&currency["code"]),
        ],
    )?;
    line(
        out,
        [
            locale.t("sales_summary"),
            locale.t("current_period"),
            value(&data["compare_month"]),
        ],
    )?;
    for key in [
        "gross_sales",
        "refunds",
        "net_sales",
        "transactions",
        "average",
        "sold_units",
    ] {
        let metric = |group: &str| {
            let item = &data[group][key];
            if matches!(key, "transactions" | "sold_units") {
                item.to_string()
            } else {
                money(item)
            }
        };
        line(out, [locale.t(key), metric("result"), metric("comparison")])?;
    }
    for key in [
        "by_day",
        "top_items",
        "by_category",
        "by_user",
        "by_method",
        "by_type",
    ] {
        if key == "by_type" && data["result"][key].is_null() {
            continue;
        }
        line(
            out,
            [locale.t(key), locale.t("quantity"), locale.t("amount")],
        )?;
        for r in data["result"][key].as_array().ok_or("invalid")? {
            let label = if key == "by_day" {
                value(&r["day"])
            } else {
                locale.name(&r["name"])
            };
            let label = if label.is_empty() {
                locale.t("no_category")
            } else {
                label
            };
            line(
                out,
                [
                    label,
                    r["count"]
                        .as_i64()
                        .map(|n| n.to_string())
                        .unwrap_or_default(),
                    money(&r["amount"]),
                ],
            )?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn csv(
    register: State<'_, Register>,
    kind: String,
    filter: Value,
) -> Result<String, String> {
    request(&register, "export_check", json!({"kind":kind})).await?;
    let boot = request(&register, "bootstrap", Value::Null).await?;
    let locale = Locale::new(
        boot["language"].as_str().unwrap_or("en"),
        &boot["languages"],
        &boot["appearance"],
    );
    let path = crate::output::filename(&register, &kind, "csv")?;
    let mut file = tempfile::NamedTempFile::new_in(register.exports()).map_err(|_| "storage")?;
    {
        let mut out = BufWriter::new(&mut file);
        out.write_all(&[0xef, 0xbb, 0xbf]).map_err(|_| "storage")?;
        match kind.as_str() {
            "payroll" => payroll(&register, &locale, filter, &mut out).await?,
            "report" => report(&register, &locale, filter, &mut out).await?,
            _ => return Err("invalid".into()),
        }
        out.flush().map_err(|_| "storage")?;
    }
    file.persist_noclobber(&path).map_err(|_| "storage")?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_user_text_and_preserves_signed_values() {
        assert_eq!(cell("=A1"), "\"'=A1\"");
        assert_eq!(cell("-10.25"), "\"-10.25\"");
        assert_eq!(cell("a,\"b"), "\"a,\"\"b\"");
    }
}
