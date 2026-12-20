use crate::{UiResult, bridge, controls::*, model::*};
use leptos::prelude::*;
use maud::{Markup, html};
use pos_i18n::Locale;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch,js_name=sendOutput)]
    async fn output(
        action: &str,
        kind: &str,
        policy: &str,
        filter: &str,
        extra: &str,
    ) -> Result<JsValue, JsValue>;
}

fn row(label: &str, value: &str) -> Markup {
    html! {div class="receipt-row" data-print-row{span{(label)}bdi{(value)}}}
}

fn slip(m: &Model, sale: &Value, lang: &str, kitchen: bool) -> Markup {
    let locale = Locale::new(lang, &m.boot["languages"], &m.boot["appearance"]);
    let profile = &m.config["profile"];
    let cart = &sale["cart"];
    let totals = &sale["bill"]["totals"];
    let money = |v: &Value| locale.money(number(v), &sale["currency"]);
    let instant = if sale["paid_at"].is_null() {
        &sale["created_at"]
    } else {
        &sale["paid_at"]
    };
    let time = bridge::local_time(number(instant) as f64);
    html! {section class="slip" dir=(if locale.rtl{"rtl"}else{"ltr"}) lang=(lang){
        @if !text(&profile["logo"]).is_empty(){img class="receipt-logo" data-photo=(text(&profile["logo"])) alt="";}
        h2 data-print-row{(locale.name(&profile["name"]))}
        @if !kitchen{
            @for k in ["address","contact","tax_number","header"]{
                @if !locale.name(&profile[k]).is_empty(){
                    p data-print-row dir="auto"{@if k=="tax_number"{(locale.t(k))" "}(locale.name(&profile[k]))}
                }
            }
        }
        h3 data-print-row{(locale.t(if kitchen{"kitchen_ticket"}else{"sales_receipt"}))" #"(locale.digits(number(&cart["id"])))}
        (row(&locale.t("date"),&format!("{} {}",locale.date(&time[..10]),locale.digits(&time[11..]))))
        @if !m.retail(){
            (row(&locale.t("order_type"),&locale.name(&sale["type_name"])))
            @if !cart["table_id"].is_null(){(row(&locale.t("table"),&locale.name(&sale["table_name"])))}
            @if !cart["number"].is_null(){(row(&locale.t("order_number"),&locale.digits(number(&cart["number"]))))}
        }
        @if !text(&cart["customer"]).is_empty(){(row(&locale.t("customer"),text(&cart["customer"])))}
        (row(&locale.t("cashier_name"),text(&sale["operator"])))
        (row(&locale.t("status"),&locale.t(if sale["status"]=="void"{"voided"}else{text(&sale["status"])})))
        hr;
        @for (i,line) in array(&cart["lines"]).iter().enumerate(){
            @let name=locale.name(&line["name"]);
            @let quantity=locale.digits(number(&line["quantity"]));
            @if kitchen{
                (row(&name,&format!("× {quantity}")))
            }@else{
                (row(&format!("{quantity} × {name}"),&money(&sale["bill"]["lines"][i]["total"])))
                small data-print-row{(money(&line["price"]))}
            }
            @if !text(&line["note"]).is_empty(){small data-print-row dir="auto"{(text(&line["note"]))}}
        }
        @if !kitchen{
            hr;
            @for key in ["subtotal","discounts","tax","total"]{
                (row(&locale.t(key),&money(&totals[key])))
            }
            @if number(&sale["refunded"])>0{
                (row(&locale.t("refunded"),&money(&sale["refunded"])))
                (row(&locale.t("balance"),&money(&json!(number(&totals["total"])-number(&sale["refunded"])))))
            }
            hr;
            @for p in array(&sale["payments"]){
                @let method=&m.find(number(&p["method"]))["data"];
                (row(&locale.name(&method["name"]),&money(&p["amount"])))
                @if number(&p["tendered"])>number(&p["amount"]){
                    (row(&locale.t("tendered"),&money(&p["tendered"])))
                    (row(&locale.t("change"),&money(&json!(number(&p["tendered"])-number(&p["amount"])))))
                }
            }
            @if !locale.name(&profile["footer"]).is_empty(){p class="slip-footer" data-print-row dir="auto"{(locale.name(&profile["footer"]))}}
        }
    }}
}

pub fn dialog(m: &Model, d: &Value) -> Markup {
    let policy = &m.config["policy"];
    let selected = d["language"]
        .as_str()
        .unwrap_or_else(|| text(&policy["receipt_language"]));
    let dining = !m.retail() && d["sale"]["cart"]["order_type"] != m.config["retail_type"];
    let kitchen = dining && d["kitchen"] == true;
    let language = if matches!(selected, "user" | "") {
        m.locale.code.as_str()
    } else {
        selected
    };
    html! {div class="stack"{
        (heading(m,&m.t(if kitchen{"kitchen_ticket"}else if d["paid_now"]==true{"order_paid"}else{"receipt_preview"})))
        div class="toolbar"{
            (select("print_language",&m.t("receipt_language"),selected,&[("user".into(),m.t("user_language")),("en".into(),m.t("english")),("ar".into(),m.t("arabic")),("both".into(),m.t("both"))],true))
            @if dining{(action("kitchen_toggle","",&m.t(if kitchen{"receipt"}else{"kitchen_ticket"}),"receipt-text","ghost"))}
        }
        div class="paper-preview"{
            div class="printable receipt-paper" style=(format!("--paper-width:{}mm",number(&policy["receipt_width"]))){
                @if language=="both"{
                    (slip(m,&d["sale"],"en",kitchen))(slip(m,&d["sale"],"ar",kitchen))
                }@else{
                    (slip(m,&d["sale"],language,kitchen))
                }
            }
        }
        @if let Some(file)=d["file"].as_str(){
            div class="export-path"{small dir="ltr"{(file)}(action("show_exports","receipt",&m.t("open_folder"),"folder-open","ghost"))}
        }
        div class="form-actions"{
            (action("close","",&m.t("done"),"check","ghost"))
            (action("pdf","receipt",&m.t("receipt_pdf"),"file-down","soft"))
            (action("print","receipt",&m.t("print"),"printer","primary"))
        }
    }}
}

pub async fn process(ui: Ui, action: &str, key: &str) -> UiResult {
    if action == "print_language" {
        ui.modal.update(|d| d["language"] = json!(key));
        return Ok(());
    }
    if action == "kitchen_toggle" {
        ui.modal
            .update(|d| d["kitchen"] = json!(d["kitchen"] != true));
        return Ok(());
    }
    let policy = ui.model.with_untracked(|m| m.config["policy"].to_string());
    let args = ui.model.with_untracked(|m| {
        if key == "report" {
            return crate::reports::report_args(&m.filter).to_string();
        }
        let mut filter = m.filter.clone();
        filter["from"] = m.data["from"].clone();
        filter["to"] = m.data["to"].clone();
        filter["employee"] = optional_id(&filter["employee"]);
        filter.to_string()
    });
    let mut extra = String::new();
    if matches!(action, "print" | "pdf") {
        if key == "payroll"
            && ui
                .model
                .with_untracked(|m| m.data["more"] == true || number(&m.filter["offset"]) > 0)
        {
            extra = crate::hr::print_rows(ui, serde_json::from_str(&args).map_err(|_| "invalid")?)
                .await?;
        } else if key == "report" {
            extra = ui
                .model
                .with_untracked(|m| crate::reports::breakdowns(m, usize::MAX).into_string());
        }
    }
    let result = output(action, key, &policy, &args, &extra)
        .await
        .map_err(|err| err.as_string().unwrap_or_else(|| "print_failed".into()))?;
    if let Some(path) = result.as_string().filter(|s| !s.is_empty()) {
        if key == "receipt" {
            ui.modal.update(|d| d["file"] = json!(path));
        } else {
            ui.model.update(|m| m.filter["file"] = json!(path));
        }
        ui.notify("saved");
    }
    Ok(())
}

pub fn print_after_render(ui: Ui) {
    set_timeout(
        move || {
            if ui
                .modal
                .with_untracked(|d| d["type"] == "receipt" && d["kitchen"] == true)
            {
                crate::dispatch(ui, "print".into(), "receipt".into(), Value::Null);
            }
        },
        std::time::Duration::from_millis(250),
    );
}
