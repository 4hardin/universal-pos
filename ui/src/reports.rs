use crate::{
    UiResult,
    bridge::{self, invoke},
    controls::*,
    model::*,
};
use chrono::{Datelike, NaiveDate};
use leptos::prelude::*;
use maud::{Markup, html};
use serde_json::{Value, json};

pub fn report_args(filter: &Value) -> Value {
    let (from, to) = crate::hr::dates(filter);
    json!({"from":from,"to":to,"currency":number(&filter["currency"]),
        "user":optional_id(&filter["user"]),"order_type":optional_id(&filter["order_type"]),
        "category":optional_id(&filter["category"]),"item_query":text(&filter["item_query"]),
        "compare_month":text(&filter["compare_month"])})
}

pub async fn load(page: &str, filter: &Value) -> Result<Value, String> {
    if page == "reports" {
        invoke("report", report_args(filter)).await
    } else {
        invoke("dashboard", json!({"currency":number(&filter["currency"])})).await
    }
}

fn total(m: &Model, amount: &Value) -> String {
    m.locale.money(number(amount), &m.data["currency"])
}

fn currencies(m: &Model, key: &str) -> Markup {
    let options = m
        .records("currency")
        .map(|c| (scalar(&c["id"]), text(&c["data"]["code"]).to_owned()))
        .collect::<Vec<_>>();
    select(
        key,
        &m.t("currency"),
        &scalar(&m.data["currency_id"]),
        &options,
        true,
    )
}

fn card(m: &Model, title: &str, value: &str, glyph: &str, tone: &str, tail: Markup) -> Markup {
    html! {section class=(format!("card stat {tone}")){
        div class="stat-label"{small{(m.t(title))}span class="stat-icon"{(icon(glyph))}}
        strong{(value)}
        (tail)
    }}
}

fn weekday(m: &Model, date: &str) -> String {
    let keys = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| m.t(keys[d.weekday().num_days_from_monday() as usize]))
        .unwrap_or_default()
}

fn chart(m: &Model, series: &Value, week: bool) -> Markup {
    let rows = array(series);
    let max = rows
        .iter()
        .map(|r| number(&r["amount"]))
        .max()
        .unwrap_or_default();
    let decimals = number(&m.data["currency"]["decimals"]).clamp(0, 4) as u8;
    let axis = (max.max(4 * 10_i64.pow(decimals as u32)) + 3) / 4 * 4;
    html! {div class="trend" aria-label=(m.t("chart")){
        div class="axis"{
            @for i in (0..=4).rev(){small{(m.locale.amount(axis*i/4,decimals))}}
        }
        div class="plot"{
            div class="gridlines"{@for _ in 0..5{i{}}}
            @for (index,row) in rows.iter().enumerate(){
                @let v=number(&row["amount"]);
                @let label=text(&row["day"]);
                @let pct=(v as f64 / axis as f64 * 100.0).clamp(0.,100.);
                div class="bar-column" title=(format!("{} · {}",m.locale.date(label),total(m,&row["amount"]))){
                    div class=(if label==bridge::today(){"bar now"}else{"bar"}) style=(format!("height:{pct}%;--delay:{}ms",index.min(25)*18)){}
                    @if week || index.is_multiple_of(rows.len().div_ceil(9).max(1)){
                        small{(if week{weekday(m,label)}else{m.locale.digits(label.get(5..).unwrap_or(label))})}
                    }
                }
            }
            @if max==0{span class="no-sales"{(m.t("no_sales"))}}
        }
    }}
}

pub fn dashboard(m: &Model) -> Markup {
    let d = &m.data;
    let current = &d["current"];
    let sales = m.can("reports") || m.can("sell");
    html! {div class="page-stack dashboard"{
        div class="toolbar dashboard-tools"{
            div class="inline date-label"{(icon("calendar"))(m.t("today"))" · "(m.locale.date(text(&d["from"])))}
            div class="tools"{
                @if m.records("currency").count()>1{(currencies(m,"dashboard_currency"))}
                (action("refresh","",&m.t("refresh"),"refresh-cw","icon-only soft"))
                @if m.can("sell"){(action("navigate","pos",&m.t("new_sale"),"plus","primary"))}
            }
        }
        div class="stat-grid"{
            @if sales{
                (card(m,if m.can("reports"){"sales_today"}else{"own_sales"},&total(m,&current["amount"]),"wallet","featured",
                    html!{small{(m.locale.digits(number(&current["count"])))" "(m.t("transactions"))}}))
            }
            @if !m.retail(){(card(m,"open_tables",&m.locale.digits(number(&d["open"])),"utensils","indigo",html!{}))}
            (card(m,"low_stock",&m.locale.digits(number(&d["low_count"])),"package","amber",html!{}))
            (card(m,"present",&m.locale.digits(number(&d["present"])),"users-round","green",html!{}))
        }
        div class="dashboard-columns"{
            @if sales{
                div class="card trend-card"{
                    div class="toolbar"{h2{(m.t("week_sales"))}
                        @if m.can("reports"){(action("navigate","reports",&m.t("reports"),"arrow-up-right","link-btn"))}
                    }
                    (chart(m,&d["sales"],true))
                }
            }
            div class="card low-list"{
                div class="toolbar"{h2{(m.t("low_stock"))}
                    @if m.can("items"){(action("navigate","catalog",&m.t("view_all"),"arrow-up-right","link-btn"))}
                }
                @if array(&d["low"]).is_empty(){(empty(&m.t("stock_healthy"),"","circle-check",html!{}))}
                @for r in array(&d["low"]){
                    div class="list-row"{
                        div class="inline"{
                            (thumb(&r["photo"],"package"))
                            div{strong dir="auto"{(m.name(&r["name"]))}
                                small{(m.t("threshold"))" · "(m.locale.digits(number(&r["low"])))}
                            }
                        }
                        span class="badge warn"{(m.locale.digits(number(&r["stock"])))}
                    }
                }
            }
        }
        @if sales{
            div class="card list-card"{
                div class="toolbar"{h2{(m.t("recent_sales"))}
                    @if m.can("sell"){(action("navigate","orders",&m.t("view_all"),"arrow-up-right","link-btn"))}
                }
                @if array(&d["recent"]).is_empty(){(empty(&m.t("no_sales"),"","receipt-text",html!{}))}
                @else{div class="scroll-table"{table{
                    thead{tr{@for key in ["order","when","order_type","customer","total","status","receipt"]{@if key!="order_type" || !m.retail(){th{(m.t(key))}}}}}
                    tbody{@for r in array(&d["recent"]){
                        tr{
                            td{strong{"#"(m.locale.digits(number(&r["id"])))}}
                            td{(m.timestamp(&r["paid_at"]))}
                            @if !m.retail(){td{(m.label(&r["order_type"]))}}
                            td dir="auto"{(if text(&r["customer"]).is_empty(){"–"}else{text(&r["customer"])})}
                            td class="num"{(total(m,&r["net"]))}
                            td{span class="badge good"{(m.t(text(&r["status"])))}}
                            td{(action("receipt",number(&r["id"]),&m.t("receipt"),"receipt-text","icon-only ghost"))}
                        }
                    }}
                }}}
            }
        }
    }}
}

fn filters(m: &Model) -> Markup {
    let (from, to) = crate::hr::dates(&m.filter);
    let mut users = vec![("".into(), m.t("all_users"))];
    users.extend(
        array(&m.data["users"])
            .iter()
            .map(|v| (scalar(&v["id"]), scalar(&v["name"]))),
    );
    let mut category = m.options("category", true);
    category[0].1 = m.t("all_categories");
    let mut types = m.options("order_type", true);
    types[0].1 = m.t("all_types");
    html! {form class="card report-form" data-form="run_report"{
        div class="report-fields"{
            (field(m,"from","from","date",&json!(from),true))
            (field(m,"to","to","date",&json!(to),true))
            (field(m,"compare_month","compare_month","month",&m.data["compare_month"],true))
            (currencies(m,"currency"))
            (select("user",&m.t("user"),&scalar(&m.filter["user"]),&users,false))
            (select("category",&m.t("category"),&scalar(&m.filter["category"]),&category,false))
            (field(m,"item_query","filter_item","text",&m.filter["item_query"],false))
            @if !m.retail(){(select("order_type",&m.t("order_type"),&scalar(&m.filter["order_type"]),&types,false))}
        }
        div class="toolbar"{
            (field(m,"report_month","month","month",&json!(&from[..7]),false))
            div class="tools"{
                (action("navigate","reports",&m.t("reset"),"rotate-ccw","ghost"))
                (submit(&m.t("filter"),"filter"))
            }
        }
    }}
}

fn groups(m: &Model, key: &str, limit: usize) -> Markup {
    let rows = array(&m.data["result"][key]);
    let high = rows
        .iter()
        .map(|r| number(&r["amount"]))
        .max()
        .unwrap_or(1)
        .max(1);
    html! {div class="card groups"{
        h2{(m.t(key))}
        @if rows.is_empty(){p{(m.t("no_data"))}}
        div class="group-list"{
            @for row in rows.iter().take(limit){
                @let pct=(number(&row["amount"]) as f64/high as f64*100.).clamp(0.,100.);
                @let name=m.name(&row["name"]);
                div class="group-row"{
                    div class="toolbar"{
                        span{bdi{(if name.is_empty(){m.t("no_category")}else{name})}" · "(m.locale.digits(number(&row["count"])))}
                        strong class="num"{(total(m,&row["amount"]))}
                    }
                    div class="track"{div style=(format!("width:{pct}%")){}}
                }
            }
        }
    }}
}

pub fn breakdowns(m: &Model, limit: usize) -> Markup {
    html! {
        @for key in ["top_items","by_category","by_method","by_user","by_type"]{@if key!="by_type" || !m.retail(){(groups(m,key,limit))}}
    }
}

pub fn report(m: &Model) -> Markup {
    let d = &m.data;
    html! {div class="page-stack"{
        (filters(m))
        div class="toolbar"{small{(m.t("report_note"))}(crate::hr::exports(m,"report"))}
        div class="printable page-stack"{
            div class="print-heading"{h2{(m.t("sales_report"))" · "(text(&m.boot["business"]))}
                p{(m.locale.date(text(&d["from"])))" – "(m.locale.date(text(&d["to"])))" · "(text(&d["currency"]["code"]))}}
            div class="stat-grid"{
                @for (key,glyph,tone) in [("net_sales","wallet","featured"),("transactions","receipt-text","indigo"),("average","coins","green"),("refunds","rotate-ccw","amber")]{
                    @let show=|v:&Value|if key=="transactions"{m.locale.digits(number(v))}else{total(m,v)};
                    (card(m,key,&show(&d["result"][key]),glyph,tone,html!{
                        small class="comparison"{(m.locale.digits(text(&d["compare_month"])))" · "(show(&d["comparison"][key]))}
                    }))
                }
            }
            div class="card trend-card"{
                div class="toolbar"{h2{(m.t("daily_trend"))}
                    small{(m.locale.date(text(&d["from"])))" – "(m.locale.date(text(&d["to"])))}
                }
                (chart(m,&d["result"]["by_day"],false))
            }
            div class="breakdowns"{
                (breakdowns(m,30))
            }
        }
    }}
}

pub async fn process(ui: Ui, action: &str, key: &str, data: Value) -> UiResult {
    let mut filter = ui.model.with_untracked(|m| m.filter.clone());
    match action {
        "run_report" => filter = data,
        "report_month" => {
            let first = pos_core::date(&format!("{key}-01"))?;
            let last = (first + chrono::Days::new(32))
                .with_day(1)
                .and_then(|d| d.pred_opt())
                .ok_or("date_invalid")?;
            filter = data;
            filter["from"] = json!(first.to_string());
            filter["to"] = json!(last.to_string());
            filter["compare_month"] = json!(
                first
                    .pred_opt()
                    .ok_or("date_invalid")?
                    .format("%Y-%m")
                    .to_string()
            );
        }
        "dashboard_currency" => filter["currency"] = json!(key.parse::<i64>().unwrap_or_default()),
        _ => {}
    }
    let page = ui.model.with_untracked(|m| m.page.clone());
    if !matches!(page.as_str(), "dashboard" | "reports") {
        return Ok(());
    }
    let result = load(&page, &filter).await?;
    ui.model.update(|m| {
        m.filter = filter;
        m.data = result;
    });
    Ok(())
}
