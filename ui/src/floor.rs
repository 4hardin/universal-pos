use crate::{UiResult, bridge::invoke, catalog, controls::*, model::*};
use leptos::prelude::*;
use maud::{Markup, html};
use serde_json::{Value, json};

pub fn selected_area(m: &Model) -> i64 {
    m.filter["area"].as_i64().unwrap_or_else(|| {
        m.records("area")
            .find(|r| r["data"]["active"] == true)
            .map(|r| number(&r["id"]))
            .unwrap_or_default()
    })
}

pub fn position(m: &Model) -> (i64, i64) {
    let area = selected_area(m);
    let tables: Vec<_> = m
        .records("table")
        .filter(|r| r["data"]["area"] == area)
        .collect();
    for y in [45, 310, 580, 855] {
        for x in [35, 265, 495, 725, 955] {
            if !tables.iter().any(|r| {
                (number(&r["data"]["x"]) - x).abs() < 160
                    && (number(&r["data"]["y"]) - y).abs() < 170
            }) {
                return (x, y);
            }
        }
    }
    (500, 500)
}

pub fn floor(m: &Model) -> Markup {
    let editing = m.filter["editing"] == true && m.can("tables");
    let area = selected_area(m);
    let group = m.tab("floor");
    html! {div class="page-stack"{
        @if m.can("tables"){
            div class="toolbar"{
                (tabs(m,&[("floor","floor"),("table","tables_list"),("area","areas")],group))
                div class="tools"{
                    @if group=="floor"{
                        (action("edit_floor","",&m.t(if editing{"done"}else{"edit_floor"}),if editing{"check"}else{"move"},"soft"))
                    }
                    (action("new_record",if group=="area"{"area"}else{"table"},&m.t(if group=="area"{"add"}else{"add_table"}),"plus","primary"))
                }
            }
        }
        @if group=="floor"{
            div class="toolbar"{
                div class="tools"{
                    @for zone in m.records("area").filter(|r|r["data"]["active"]==true||editing){
                        (action("area",number(&zone["id"]),&m.name(&zone["data"]["name"]),"",if zone["id"]==area{"chosen chip"}else{"chip"}))
                    }
                }
                @if editing{small{(m.t("floor_tip"))}}
                @else{div class="tools"{span class="badge good"{(m.t("free"))}span class="badge accent"{(m.t("busy"))}}}
            }
            div class="floor-scroll"{section class="floor-plan"{
                @let displayed=m.records("table").filter(|r|r["data"]["area"]==area && (editing || (r["data"]["active"]==true && r["data"]["merged_into"].is_null() && m.find(area)["data"]["active"]==true))).collect::<Vec<_>>();
                @if displayed.is_empty(){
                    (empty(&m.t("no_tables"),"","layout-grid",html!{}))
                }
                @for r in displayed{
                    @let d=&r["data"];
                    @let id=number(&r["id"]);
                    @let active=&m.config["occupied"][id.to_string()];
                    @let occupied=!active.is_null();
                    @let members=m.records("table").filter(|v|v["data"]["merged_into"]==id).collect::<Vec<_>>();
                    @let seats=number(&d["seats"])+members.iter().map(|v|number(&v["data"]["seats"])).sum::<i64>();
                    @let x=number(&d["x"]) as f64/10.0;
                    @let y=number(&d["y"]) as f64/10.0;
                    button type="button" class=(format!("dining-table {} {}",if editing{"movable"}else{""},if occupied{"occupied"}else{""}))
                        style=(format!("--x:{x}%;--y:{y}%;--dx:{}%;",if m.locale.rtl {x}else{-x}))
                        data-act=(if editing{"edit_record"}else if occupied{"resume"}else{"table_sale"})
                        data-key=(if occupied&&!editing{number(&active["id"])}else{id}) disabled[!editing&&!m.can("sell")]{
                        @if editing{(icon("grip-horizontal"))}
                        bdi{(m.name(&d["name"]))@if !members.is_empty(){" + "(m.locale.digits(members.len()))}}
                        @if occupied{small{(m.locale.money(number(&active["total"]),&active["currency"]))}}
                        @else if d["active"]==false{small{(m.t("disabled"))}}
                        @else if !d["merged_into"].is_null(){small{(m.t("merged"))" · "(m.label(&d["merged_into"]))}}
                        @else{small{(m.locale.digits(seats))" "(m.t("seats"))}}
                    }
                }
            }}
        }@else{(catalog::record_list(m,group,false))}
    }}
}

pub fn fields(m: &Model, r: &Value) -> Markup {
    let d = &r["data"];
    let (x, y) = position(m);
    let mut targets = m.options("table", true);
    targets.retain(|(v, _)| v != &scalar(&r["id"]) || v.is_empty());
    html! {
        @if r["kind"]=="table"{
            div class="grid"{
                (select("area",&m.t("area"),&d["area"].as_i64().unwrap_or_else(||selected_area(m)).to_string(),&m.options("area",false),true))
                (field(m,"seats","seats","number",&json!(d["seats"].as_i64().unwrap_or(4)),true))
                (field(m,"x","x","number",&json!(d["x"].as_i64().unwrap_or(x)),true))
                (field(m,"y","y","number",&json!(d["y"].as_i64().unwrap_or(y)),true))
            }
            (select("merged_into",&m.t("merged_into"),&scalar(&d["merged_into"]),&targets,false))
            small{(m.t("group_tip"))}
        }@else if r["kind"]=="order_type"{
            @if array(&m.config["builtin_types"]).contains(&r["id"]){
                input type="hidden" name="service" value=(text(&d["service"]));
                small{(m.t(text(&d["service"])))}
            }@else{(choices(m,"service","service",&d["service"],&["takeaway","dine_in"]))}
        }
    }
}

pub async fn process(ui: Ui, action: &str, key: &str) -> UiResult {
    match action {
        "edit_floor" => ui
            .model
            .update(|m| m.filter["editing"] = json!(m.filter["editing"] != true)),
        "area" => ui
            .model
            .update(|m| m.filter["area"] = json!(key.parse::<i64>().unwrap_or_default())),
        "position" => {
            let coords = key
                .split(',')
                .filter_map(|v| v.parse::<i64>().ok())
                .collect::<Vec<_>>();
            let [id, x, y] = coords.as_slice() else {
                return Err("invalid".into());
            };
            let mut record = ui.model.with_untracked(|m| m.find(*id).clone());
            record["data"]["x"] = json!(x);
            record["data"]["y"] = json!(y);
            let result = invoke("record_save", record).await;
            crate::refresh(ui).await?;
            result?;
        }
        _ => return Err("invalid".into()),
    }
    Ok(())
}
