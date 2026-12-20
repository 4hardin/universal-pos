use crate::{UiResult, bridge::invoke, controls::*, model::*, pos};
use leptos::prelude::*;
use maud::{Markup, html};
use serde_json::{Value, json};

pub fn orders(m: &Model) -> Markup {
    let mut statuses = vec![
        ("all", "all"),
        ("open", "open"),
        ("held", "held"),
        ("paid", "paid"),
        ("refunded", "refunded"),
        ("void", "voided"),
    ];
    if m.retail() {
        statuses.retain(|(key, _)| *key != "open");
    }
    html! {div class="page-stack"{
        div class="toolbar"{
            (tabs(m,&statuses,m.tab("all")))
            (action("navigate","pos",&m.t("new_order"),"plus","primary"))
        }
        div class="card list-card"{
            form data-form="search" class="toolbar"{
                div class="input-wrap leading search-box"{
                    (icon("search")) input type="search" name="query" value=(text(&m.filter["query"])) placeholder=(m.t("order_search"));
                }
                (submit(&m.t("search"),""))
            }
            @if m.items().is_empty(){(empty(&m.t("no_orders"),"","receipt-text",html!{}))}
            @else{div class="scroll-table"{table{
                thead{tr{@for key in ["order","when","order_type","user","total","status","actions"]{@if key!="order_type" || !m.retail(){th{(m.t(key))}}}}}
                tbody{
                    @for row in m.items(){
                        @let id=number(&row["id"]);
                        @let active=matches!(text(&row["status"]),"open"|"held");
                        tr{
                            td{strong{"#"(m.locale.digits(id))}small dir="auto"{(text(&row["customer"]))}}
                            td{(m.timestamp(&row["created_at"]))}
                            @if !m.retail(){
                                td{(m.label(&row["order_type"]))small{
                                    @if let Some(n)=row["number"].as_i64(){"#"(m.locale.digits(n))}
                                    @else{(m.label(&row["table_id"]))}
                                }}
                            }
                            td dir="auto"{(text(&row["operator"]))}
                            td class="num"{(m.locale.money(number(&row["total"])-number(&row["refunded"]),&row["currency"]))}
                            td{span class=(if active{"badge accent"}else if row["status"]=="paid"{"badge good"}else{"badge"}){
                                (m.t(if row["status"]=="void"{"voided"}else{text(&row["status"])}))
                            }}
                            td{div class="tools"{
                                @if active{
                                    (action("resume",id,&m.t("resume"),"shopping-cart","ghost icon-only"))
                                    @if !m.retail() && (m.can("transfers")||m.can("moves")){(action("transfer",id,&m.t("transfer"),"arrow-left-right","ghost icon-only"))}
                                    @if m.can("voids"){(action("void_order",id,&m.t("void"),"circle-x","ghost icon-only danger"))}
                                }@else if row["status"]=="paid" && m.can("refunds"){
                                    (action("refund_order",id,&m.t("refund_sale"),"rotate-ccw","ghost icon-only"))
                                }
                                (action("receipt",id,&m.t("receipt"),"receipt-text","ghost icon-only"))
                                (action("history",id,&m.t("history"),"history","ghost icon-only"))
                            }}
                        }
                    }
                }
            }}}
            (pager(m,m.data["more"]==true))
        }
    }}
}

fn transfer(m: &Model, d: &Value) -> Markup {
    let cart = &d["sale"]["cart"];
    let table = cart["table_id"].as_i64();
    let mode = text(&d["mode"]);
    let types = pos::enabled_options(m, "order_type");
    let dine = m.find(number(&d["order_type"]))["data"]["service"] == "dine_in";
    let options = pos::table_options(m, None);
    let mut targets = vec![(String::new(), m.t("select_table"))];
    if mode == "merge" {
        for table in m.records("table") {
            let order = &m.config["occupied"][scalar(&table["id"])];
            if !order.is_null() && order["id"] != cart["id"] {
                let label = format!(
                    "{} · #{}",
                    m.name(&table["data"]["name"]),
                    m.locale.digits(number(&order["id"]))
                );
                targets.push((scalar(&order["id"]), label));
            }
        }
    }
    html! {div class="stack"{
        (heading(m,&format!("{} · #{}",m.t("transfer"),m.locale.digits(number(&cart["id"])))))
        div class="inline"{span class="badge accent"{(m.label(&cart["order_type"]))}strong{(m.label(&cart["table_id"]))}
            bdi{(m.locale.money(number(&d["sale"]["bill"]["totals"]["total"]),&d["sale"]["currency"]))}}
        @if table.is_some() && m.can("moves") && m.can("transfers"){
            div class="tabs"{
                @for (kind,glyph) in [("move","arrow-left-right"),("split","split"),("merge","merge")]{
                    (action("transfer_mode",kind,&m.t(kind),glyph,if mode==kind{"active"}else{""}))
                }
            }
        }
        form class="stack" data-form="transfer_save"{
            @match mode{
                "split"=>{
                    (select("target_table",&m.t("target_table"),"",&options,true))
                    small{(m.t("split_help"))}
                    @for (i,line) in array(&cart["lines"]).iter().enumerate(){
                        div class="list-row"{
                            strong dir="auto"{(m.name(&line["name"]))" × "(m.locale.digits(number(&line["quantity"])))}
                            input type="number" name=(format!("qty_{i}")) value="0" min="0" max=(number(&line["quantity"])) required;
                        }
                    }
                }
                "merge"=>{
                    (select("target",&m.t("target_table"),"",&targets,true))
                }
                _=>{
                    @if m.can("transfers"){
                        (select("target_kind",&m.t("order_type"),&scalar(&d["order_type"]),&types,true))
                    }
                    @if dine{(select("target_table",&m.t("target_table"),"",&options,true))}
                }
            }
            div class="form-actions"{(action("close","",&m.t("cancel"),"","ghost"))(submit(&m.t("confirm"),"arrow-right"))}
        }
    }}
}

pub fn dialog(m: &Model, d: &Value) -> Markup {
    let sale = &d["sale"];
    let refund = d["type"] == "refund_order";
    let currency = &sale["currency"];
    html! {
        @match text(&d["type"]){
            "transfer"=>{(transfer(m,d))}
            "history"=>{
                (heading(m,&m.t("history")))
                @let transfers = if m.retail(){&[][..]}else{array(&d["log"]["transfers"])};
                @if transfers.is_empty() && array(&d["log"]["adjustments"]).is_empty(){(empty(&m.t("no_records"),"","history",html!{}))}
                @for row in transfers{
                    div class="list-row"{
                        div{strong{(m.t(text(&row["action"])))}small{(m.timestamp(&row["occurred"]))" · "(text(&row["actor"]))}}
                        div class="inline"{
                            bdi{(m.label(&row["from_type"]))" "(m.label(&row["from_table"]))}
                            (icon("arrow-right"))
                            bdi{(m.label(&row["to_type"]))" "(m.label(&row["to_table"]))}
                        }
                    }
                }
                @for row in array(&d["log"]["adjustments"]){
                    div class="list-row"{
                        div{strong{(m.t(if row["action"]=="refund"{"refund_sale"}else{"void"}))}small{(m.timestamp(&row["occurred"]))" · "(text(&row["actor"]))}}
                        bdi{(text(&row["reason"]))}strong{(m.locale.money(number(&row["amount"]),currency))}
                    }
                }
            }
            _=>{
                @let balance=number(&sale["bill"]["totals"]["total"])-number(&sale["refunded"]);
                form class="stack" data-form="adjust"{
                    (heading(m,&m.t(if refund{"refund_sale"}else{"void"})))
                    div class="list-row"{b{(m.t("order"))" #"(m.locale.digits(number(&sale["cart"]["id"])))}strong{(m.locale.money(balance,currency))}}
                    @if refund{
                        div class="grid"{
                            (amount_field("amount",&m.t("refund_amount"),&json!(balance),number(&currency["decimals"]) as u8,true))
                            (select("method",&m.t("method"),"",&pos::enabled_options(m,"method"),true))
                        }
                        (check(m,"restock","restock",true))
                    }
                    (field(m,"reason","reason","text",&Value::Null,true))
                    div class="form-actions"{(action("close","",&m.t("cancel"),"","ghost"))(submit(&m.t("confirm"),"check"))}
                }
            }
        }
    }
}

pub async fn process(ui: Ui, action: &str, key: &str, data: Value) -> UiResult {
    let id = key.parse::<i64>().unwrap_or_default();
    match action {
        "transfer" | "receipt" | "void_order" | "refund_order" | "history" => {
            let sale = invoke("sale", json!({"id":id})).await?;
            let mut state = json!({"type":action,"sale":sale,"mode":"move","order_type":sale["cart"]["order_type"]});
            if action == "history" {
                state["log"] = invoke("history", json!({"id":id})).await?;
            }
            ui.show(state);
        }
        "target_kind" => ui.modal.update(|d| d["order_type"] = json!(id)),
        "transfer_mode" => ui.modal.update(|d| d["mode"] = json!(key)),
        "transfer_save" | "adjust" => {
            let modal = ui.modal.get_untracked();
            let sale = &modal["sale"];
            let cart = &sale["cart"];
            let mut input = json!({"id":cart["id"],"revision":cart["revision"]});
            if action == "adjust" {
                input["reason"] = data["reason"].clone();
                input["method"] = json!(number(&data["method"]));
                input["amount"] = json!(parse(
                    &data["amount"],
                    number(&sale["currency"]["decimals"]) as u8
                )?);
                input["restock"] = data["restock"].clone();
                invoke(
                    if modal["type"] == "refund_order" {
                        "refund"
                    } else {
                        "void"
                    },
                    input,
                )
                .await?;
            } else {
                input["mode"] = modal["mode"].clone();
                input["order_type"] = modal["order_type"].clone();
                input["table_id"] = optional_id(&data["target_table"]);
                if input["mode"] == "merge" {
                    let target = number(&data["target"]);
                    let destination = invoke("sale", json!({"id":target})).await?;
                    input["target"] = json!(target);
                    input["target_revision"] = destination["cart"]["revision"].clone();
                }
                if input["mode"] == "split" {
                    input["quantities"] = json!(
                        (0..array(&cart["lines"]).len())
                            .map(|index| number(&data[format!("qty_{index}")]))
                            .collect::<Vec<_>>()
                    );
                }
                invoke("transfer", input).await?;
            }
            ui.close();
            ui.model.update(|m| {
                if m.cart.id == number(&cart["id"]) {
                    pos::new_cart(m)
                }
            });
            crate::refresh(ui).await?;
            ui.notify(if action == "adjust" {
                "saved"
            } else {
                "order_transferred"
            });
        }
        _ => return Err("invalid".into()),
    }
    Ok(())
}
