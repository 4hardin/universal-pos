use crate::{UiResult, bridge::invoke, controls::*, model::*};
use leptos::prelude::*;
use maud::{Markup, html};
use serde_json::{Value, json};

pub fn catalog(m: &Model) -> Markup {
    let kind = m.tab("item");
    html! {
        div class="page-stack"{
            div class="toolbar"{
                (tabs(m,&[("item","items"),("category","categories")],kind))
                (action("new_record",kind,&m.t(if kind=="item"{"new_item"}else{"new_category"}),"plus","primary"))
            }
            @if kind=="item"{
                div class="card list-card"{
                    div class="toolbar"{
                        form data-form="search" class="search-row"{
                            div class="input-wrap leading search-box"{
                                (icon("search"))input type="search" name="query" autocomplete="off" value=(text(&m.filter["query"])) placeholder=(m.t("item_search"));
                            }
                            (select("category",&m.t("category"),&scalar(&m.filter["category"]),&m.options("category",true),false))
                            (submit(&m.t("search"),""))
                        }
                        @if !text(&m.filter["query"]).is_empty() || number(&m.filter["category"])>0{
                            (action("tab","item",&m.t("reset"),"rotate-ccw","ghost"))
                        }
                    }
                    @if m.items().is_empty() {
                        @if text(&m.filter["query"]).is_empty() && number(&m.filter["category"])==0{
                            (empty(&m.t("no_items"),&m.t("start_items"),"package-open",html!{}))
                        } @else {(empty(&m.t("no_results"),"","search",html!{}))}
                    }@else{
                        div class="scroll-table"{table{
                            thead{tr{@for key in ["item","category","price","stock","status","actions"]{th{(m.t(key))}}}}
                            tbody{@for r in m.items(){
                                @let d=&r["data"];
                                @let id=number(&r["id"]);
                                tr{
                                    td{div class="inline"{(thumb(&d["photos"][0],"package"))div{strong dir="auto"{(m.name(&d["name"]))}small dir="auto"{(text(&d["sku"]))}}}}
                                    td{(m.label(&d["category"]))}
                                    td class="num"{(m.money(number(&d["prices"][text(&m.base()["code"])])))}
                                    td{@if d["track"]==true{span class=(if number(&d["stock"])<=number(&d["low"]){"error"}else{""}){(m.locale.digits(number(&d["stock"])))}}@else{(m.t("untracked"))}}
                                    td{(badge(m,d["active"]==true))}
                                    td{div class="tools"{
                                        (action("edit_record",id,&m.t("edit"),"pencil","ghost icon-only"))
                                        @if d["active"]==true{(action("archive",id,&m.t("archive"),"archive","ghost icon-only"))}
                                        (action("delete_record",id,&m.t("delete"),"trash-2","ghost icon-only danger"))
                                    }}
                                }
                            }}
                        }}
                        (pager(m,m.data["more"]==true))
                    }
                }
            }@else{(record_list(m,kind,false))}
        }
    }
}

pub fn record_list(m: &Model, kind: &str, create: bool) -> Markup {
    html! {section class="card list-card"{
        @if create{div class="toolbar"{h2{(m.t(kind))}(action("new_record",kind,&m.t("add"),"plus","primary"))}}
        @if m.records(kind).next().is_none(){(empty(&m.t("no_records"),"","layers",html!{}))}
        @for r in m.records(kind){
            @let d=&r["data"];
            @let key=number(&r["id"]);
            div class="list-row"{
                div class="inline"{
                    @if kind=="category"{
                        span class="category-icon" style=(format!("--category:{}",text(&d["color"]))){(text(&d["icon"]))}
                    }
                    div{strong dir="auto"{(m.name(&d["name"]))}
                        small{
                            @match kind {
                                "currency"=>{(text(&d["code"]))" · "(text(&d["symbol"]))" · "(m.locale.amount(number(&d["rate"]),6))}
                                "tax"=>{(m.locale.amount(number(&d["bps"]),2))"%"}
                                "discount"=>{(m.t(text(&d["mode"])))" · "@if d["mode"]=="percent"{(m.locale.amount(number(&d["amount"]),2))"%"}@else{(m.money(number(&d["amount"])))}}
                                "category"=>{(m.label(&d["parent"]))}
                                "table"=>{(m.label(&d["area"]))" · "(m.locale.digits(number(&d["seats"])))}
                                _=>{(text(&d["name"]["ar"]))}
                            }
                        }
                    }
                }
                div class="tools"{
                    @if key==number(&m.config["base"]){span class="badge accent"{(m.t("base_currency"))}}
                    @if d["active"]==false{(badge(m,false))}
                    @if kind=="currency"{(action("rates",key,&m.t("rate_history"),"history","ghost icon-only"))}
                    (action("edit_record",key,&m.t("edit"),"pencil","ghost icon-only"))
                    @if key!=number(&m.config["base"]) && !array(&m.config["builtin_types"]).contains(&r["id"]){(action("delete_record",key,&m.t("delete"),"trash-2","ghost icon-only danger"))}
                }
            }
        }
    }}
}

pub fn editor(m: &Model, r: &Value) -> Markup {
    let kind = text(&r["kind"]);
    let d = &r["data"];
    let title = if kind == "item" {
        m.t(if r["id"].is_number() {
            "edit_item"
        } else {
            "new_item"
        })
    } else {
        format!(
            "{} · {}",
            m.t(if r["id"].is_number() { "edit" } else { "add" }),
            m.t(kind)
        )
    };
    html! {form data-form="record_save" class="stack"{
        (heading(m,&title))
        (pair(m,"name","name",&d["name"],false))
        @match kind{
            "item"=>{
                div class="grid"{
                    (field(m,"sku","sku","text",&d["sku"],false))
                    (field(m,"barcode","barcode","text",&d["barcode"],false))
                    (select("category",&m.t("category"),&scalar(&d["category"]),&m.options("category",true),false))
                    (select("tax",&m.t("tax"),&scalar(&d["tax"]),&m.options("tax",true),false))
                }
                div class="grid"{
                    (amount_field("cost",&m.t("cost"),&d["cost"],m.decimals(),false))
                    @for currency in m.records("currency"){
                        @let code=text(&currency["data"]["code"]);
                        (amount_field(&format!("price_{code}"),&format!("{} · {code}",m.t("price")),&d["prices"][code],number(&currency["data"]["decimals"]) as u8,currency["id"]==m.config["base"]))
                    }
                }
                (check(m,"track","track",d["track"]==true))
                div class="grid"{
                    (field(m,"stock","stock","number",&d["stock"],false))
                    (field(m,"low","low","number",&d["low"],false))
                }
                (pair(m,"description","description",&d["description"],false))
                (uploader(m,"item","photos",&d["photos"]))
            }
            "category"=>{
                (select("parent",&m.t("parent"),&scalar(&d["parent"]),&m.options("category",true),false))
                div class="grid"{
                    (field(m,"color","color","color",&json!(d["color"].as_str().unwrap_or("#6754df")),true))
                    (field(m,"icon","icon","text",&d["icon"],false))
                }
            }
            "currency"=>{
                div class="grid"{
                    (field(m,"code","currency_code","text",&d["code"],true))
                    (field(m,"symbol","symbol","text",&d["symbol"],true))
                    (field(m,"decimals","decimals","number",&d["decimals"],true))
                    (select("position",&m.t("position"),text(&d["position"]),&[("before".into(),m.t("symbol_before")),("after".into(),m.t("symbol_after"))],true))
                }
                (amount_field("rate",&m.t("rate"),&d["rate"],6,false))
                small{(m.t("rate_hint"))}
            }
            "tax"=>{
                (amount_field("bps",&m.t("bps"),&d["bps"],2,true))
                (check(m,"inclusive","inclusive",d["inclusive"]==true))
            }
            "method"=>{(check(m,"cash","cash_method",d["cash"]==true))}
            "discount"=>{
                (choices(m,"mode","mode",&d["mode"],&["percent","fixed","unit"]))
                (amount_field("amount",&m.t("amount"),&d["amount"],if d["mode"]=="percent" || d["mode"].is_null(){2}else{m.decimals()},true))
            }
            "area"|"table"|"order_type"=>{(crate::floor::fields(m,r))}
            "employee"=>{(crate::hr::fields(m,r))}
            _=>{}
        }
        (check(m,"active","active",d["active"]!=false))
        (footer(m))
    }}
}

pub fn label(fields: &Value, name: &str) -> Value {
    json!({"en":text(&fields[format!("{name}_en")]).trim(),"ar":text(&fields[format!("{name}_ar")]).trim()})
}
pub fn photos(fields: &Value) -> Value {
    serde_json::from_str(text(&fields["photos"])).unwrap_or(json!([]))
}

fn record_data(m: &Model, r: &Value, f: &Value) -> Result<Value, String> {
    let kind = text(&r["kind"]);
    let mut saved = json!({"name":label(f,"name"),"active":f["active"]==true});
    let values = match kind {
        "item" => {
            let mut prices = json!({});
            for currency in m.records("currency") {
                let code = text(&currency["data"]["code"]);
                let raw = &f[format!("price_{code}")];
                if !text(raw).is_empty() {
                    prices[code] = json!(parse(raw, number(&currency["data"]["decimals"]) as u8)?);
                }
            }
            json!({"sku":f["sku"],"barcode":f["barcode"],"category":optional_id(&f["category"]),"tax":optional_id(&f["tax"]),
                "cost":parse(&f["cost"],m.decimals())?,"prices":prices,"description":label(f,"description"),
                "stock":parse(&f["stock"],0)?,"low":parse(&f["low"],0)?,"track":f["track"]==true,"photos":photos(f)})
        }
        "currency" => {
            json!({"code":f["code"],"symbol":f["symbol"],"position":f["position"],"rate":parse(&f["rate"],6)?,"decimals":number(&f["decimals"])})
        }
        "category" => {
            json!({"parent":optional_id(&f["parent"]),"color":f["color"],"icon":f["icon"]})
        }
        "tax" => json!({"bps":parse(&f["bps"],2)?,"inclusive":f["inclusive"]==true}),
        "method" => json!({"cash":f["cash"]==true}),
        "area" => json!({}),
        "employee" => crate::hr::employee(f),
        "order_type" => json!({"service":f["service"]}),
        "table" => {
            json!({"area":number(&f["area"]),"seats":number(&f["seats"]),"x":number(&f["x"]),"y":number(&f["y"]),"merged_into":optional_id(&f["merged_into"])})
        }
        "discount" => {
            json!({"mode":f["mode"],"amount":parse(&f["amount"],if f["mode"]=="percent"{2}else{m.decimals()})?})
        }
        _ => return Err("invalid".into()),
    };
    crate::entry::merge_fields(&mut saved, &values);
    Ok(saved)
}

pub async fn process(ui: Ui, action: &str, key: &str, data: Value) -> UiResult {
    let id = key.parse::<i64>().unwrap_or_default();
    match action {
        "new_record" => ui.show(json!({"type":"entry","record":{"kind":key,"data":{}}})),
        "edit_record" | "delete_record" | "archive" => {
            let record = ui.model.with_untracked(|m| {
                m.items()
                    .iter()
                    .find(|v| v["id"] == id && v["kind"].is_string())
                    .unwrap_or_else(|| m.find(id))
                    .clone()
            });
            if record.is_null() {
                return Err("missing".into());
            }
            if action == "archive" {
                let mut edit = record;
                edit["data"]["active"] = json!(false);
                invoke("record_save", edit).await?;
                crate::refresh(ui).await?;
            } else {
                ui.show(
                    json!({"type":if action=="edit_record"{"entry"}else{"delete"},"record":record}),
                );
            }
        }
        "record_save" | "confirm_delete" => {
            let mut record = ui.modal.with_untracked(|d| d["record"].clone());
            if action == "record_save" {
                record["data"] = ui
                    .model
                    .with_untracked(|m| record_data(m, &record, &data))?;
                invoke("record_save", record).await?;
            } else {
                invoke("record_delete", record).await?;
            }
            ui.close();
            crate::refresh(ui).await?;
            ui.notify("saved");
        }
        "rates" => {
            let rows = invoke("rates", json!({"id":id})).await?;
            ui.show(json!({"type":"rates","rows":rows}));
        }
        _ => return Err("invalid".into()),
    }
    Ok(())
}

pub fn dialog(m: &Model, d: &Value) -> Markup {
    match text(&d["type"]) {
        "entry" => editor(m, &d["record"]),
        "delete" => html! {div class="stack"{
            (heading(m,&m.t("delete_confirm")))strong{(m.name(&d["record"]["data"]["name"]))}
            p{(m.t("delete_note"))}div class="form-actions"{
                (action("close","",&m.t("cancel"),"","ghost"))
                (action("confirm_delete","",&m.t("delete"),"trash-2","primary destructive"))
            }
        }},
        "rates" => html! {(heading(m,&m.t("rate_history")))
            @for r in array(&d["rows"]){div class="list-row"{span{(m.timestamp(&r["occurred"]))}bdi{(text(&r["actor"]))}strong{(m.locale.amount(number(&r["rate"]),6))}}}
        },
        _ => html! {},
    }
}
