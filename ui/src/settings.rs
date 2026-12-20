use crate::{UiResult, bridge::invoke, catalog, controls::*, model::*};
use leptos::prelude::*;
use maud::{Markup, html};
use serde_json::{Value, json};

pub fn settings(m: &Model) -> Markup {
    let tab = m.tab("profile");
    let d = &m.config[tab];
    html! {
        div class="settings-grid"{
            nav class="settings-menu"{
                @for (key,label,glyph) in [
                    ("profile","profile","store"),("currency","currencies","coins"),("tax","taxes","percent"),
                    ("discount","discounts","tag"),("method","methods","wallet"),("order_type","order_types","utensils"),
                    ("policy","policy","sliders-horizontal"),("appearance","appearance","palette"),
                    ("translations","translations","languages"),("backup","backup","database-backup"),("extra","extra","settings-2")
                ]{
                    @if (key!="order_type" || !m.retail()) && m.can(if key=="backup"{"backup"}else{"settings"}){
                        (action("tab",key,&m.t(label),glyph,if key==tab{"chosen"}else{""}))
                    }
                }
            }
            div class="page-stack"{
                @match tab{
                    "currency"=>{
                        form data-form="base" class="card stack"{
                            div class="toolbar"{
                                (select("base",&m.t("base_currency"),&scalar(&m.config["base"]),&m.options("currency",false),true))
                                (submit(&m.t("change_base"),"arrow-left-right"))
                            }
                            small{(m.t("rebase_help"))}
                        }
                        (catalog::record_list(m,tab,true))
                    }
                    "tax"|"method"|"discount"|"order_type"=>{(catalog::record_list(m,tab,true))}
                    "translations"=>{(translations(m))}
                    "backup"=>{(backups(m))}
                    "profile"=>{
                        @if m.boot["user"]["role"]["owner"]==true {
                            form data-form="business_mode" class="card toolbar"{
                                (crate::entry::business_mode(m,&m.config["business_mode"]))
                                (submit(&m.t("save"),"check"))
                            }
                        }
                        div class="card stack"{
                            div class="toolbar"{h2{(m.t("profile"))}(action("profile_edit","",&m.t("edit"),"pencil","primary"))}
                            div class="inline"{(thumb(&d["logo"],"store"))h2{(m.name(&d["name"]))}}
                            @for key in ["address","contact","tax_number","header","footer"]{
                                div class="list-row"{small{(m.t(key))}bdi{(m.name(&d[key]))}}
                            }
                        }
                        form data-form="language" class="card toolbar"{
                            (select("language",&m.t("default_language"),text(&m.config["language"]),&languages(m),true))
                            (submit(&m.t("save"),"check"))
                        }
                    }
                    "appearance"=>{
                        form data-form="appearance" class="card stack"{
                            h2{(m.t("appearance"))}
                            div class="grid"{
                                (choices(m,"theme","theme",&d["theme"],&["system","light","dark"]))
                                (choices(m,"accent","accent",&d["accent"],&["violet","teal","blue","rose"]))
                                (choices(m,"digits","digits",&d["digits"],&["system","western","indic"]))
                                (select("date_format",&m.t("date_format"),text(&d["date_format"]),&[
                                    ("local".into(),m.t("local")),("ymd".into(),"YYYY-MM-DD".into()),("dmy".into(),"DD/MM/YYYY".into()),("mdy".into(),"MM/DD/YYYY".into())],true))
                                (select("columns",&m.t("columns"),&scalar(&d["columns"]),&(0..=6).map(|n|(n.to_string(),if n==0{m.t("auto")}else{m.locale.digits(n)})).collect::<Vec<_>>(),true))
                                (check(m,"reduce_motion","reduce_motion",d["reduce_motion"]==true))
                            }
                            div class="form-actions"{(submit(&m.t("save"),"check"))}
                        }
                    }
                    "policy"=>{
                        form data-form="policy" class="card stack"{
                            h2{(m.t("policy"))}
                            div class="grid"{
                                (field(m,"idle_minutes","idle_minutes","number",&d["idle_minutes"],true))
                                (field(m,"backup_hours","backup_hours","number",&d["backup_hours"],true))
                                (select("receipt_language",&m.t("receipt_language"),text(&d["receipt_language"]),&[
                                    ("user".into(),m.t("user_language")),("en".into(),m.t("english")),("ar".into(),m.t("arabic")),("both".into(),m.t("both"))],true))
                                (select("receipt_width",&m.t("receipt_width"),&scalar(&d["receipt_width"]),&[("58".into(),"58".into()),("80".into(),"80".into())],true))
                                (choices(m,"printer","printer",&d["printer"],&["dialog","network","usb"]))
                                (field(m,"destination","destination","text",&d["destination"],false))
                                (field(m,"day_minutes","day_minutes","number",&d["day_minutes"],true))
                                (amount_field("overtime_bps",&m.t("overtime_bps"),&d["overtime_bps"],2,true))
                                @if !m.retail(){(check(m,"kitchen","kitchen",d["kitchen"]==true))}
                                (check(m,"autostart","autostart",d["autostart"]==true))
                            }
                            div class="form-actions"{(submit(&m.t("save"),"check"))}
                        }
                    }
                    "extra"=>{
                        form class="card stack" data-form="extra"{
                            h2{(m.t("extra"))}
                            @if let Some(map)=d.as_object(){
                                @for (index,(k,v)) in map.iter().enumerate(){
                                    div class="grid"{
                                        (field(m,&format!("key_{index}"),"key","text",&json!(k),false))
                                        (field(m,&format!("value_{index}"),"value","text",v,false))
                                    }
                                }
                            }
                            div class="grid"{
                                (field(m,"key_new","key","text",&Value::Null,false))
                                (field(m,"value_new","value","text",&Value::Null,false))
                            }
                            div class="form-actions"{(submit(&m.t("save"),"check"))}
                        }
                    }
                    _=>{}
                }
            }
        }
    }
}

fn backups(m: &Model) -> Markup {
    let hours = number(&m.config["policy"]["backup_hours"]);
    html! {
        div class="card stack"{
            div class="toolbar"{
                h2{(m.t("backup"))}
                (action("backup_create","",&m.t("backup_create"),"database-backup","primary"))
            }
            @if m.data["failed"]==true{p class="error" role="alert"{(m.t("backup_failed"))}}
            @if hours==0{strong{(m.t("backup_off"))}}
            @else{div class="inline"{(icon("clock"))strong{(m.t("scheduled_interval"))" · "(m.locale.digits(hours))" "(m.t("hours"))}}}
            p{(m.t("backup_timing"))}
            div class="list-row export-path"{
                div{strong{(m.t("backup_location"))}small dir="ltr"{(text(&m.data["folder"]))}}
                (action("show_exports","backup",&m.t("open_folder"),"folder-open","ghost icon-only"))
            }
            small{(m.t("backup_help"))}
        }
        div class="card stack"{
            h3{(m.t("backup_history"))" · "(m.locale.digits(number(&m.data["count"])))}
            @if m.items().is_empty(){
                (empty(&m.t("backups_empty"),"","database",html!{}))
            }@else{
                div class="scroll-table"{table{
                    thead{tr{@for key in ["date","backup_type","backup_size","actions"]{th{(m.t(key))}}}}
                    tbody{@for row in m.items(){tr{
                        td dir="ltr"{(m.timestamp(&row["created"]))}
                        td{(m.t(text(&row["kind"])))}
                        td dir="ltr"{(m.locale.amount((number(&row["bytes"])+1023)/1024,0))" "(m.t("kib"))}
                        td{(action("restore",text(&row["id"]),&m.t("restore"),"rotate-ccw","ghost"))}
                    }}}
                }}
            }
            (pager(m,m.data["more"]==true))
        }
    }
}

fn translations(m: &Model) -> Markup {
    html! {div class="card stack"{
        div class="toolbar"{h2{(m.t("translations"))}(action("language_edit","",&m.t("add_language"),"plus","primary"))}
        @for (code,name) in languages(m){
            div class="list-row"{strong dir="auto"{(name)}div class="tools"{small{(code)}(action("language_edit",&code,&m.t("edit"),"pencil","ghost icon-only"))}}
        }
    }}
}

pub fn dialog(m: &Model, d: &Value) -> Markup {
    if d["type"] == "restore" {
        return html! {form class="stack" data-form="restore_confirm"{
            (heading(m,&m.t("restore_title")))
            strong dir="ltr"{(m.timestamp(&d["created"]))}
            small dir="ltr"{(text(&d["id"]))}
            p{(m.t("restore_help"))}
            @if m.boot["user"]["has_password"] == true {
                (password(m,"secret","current_password","","current-password",true))
            } @else {
                (crate::entry::pin_field(m,"secret","current_pin",true))
            }
            div class="form-actions"{
                (action("close","",&m.t("cancel"),"","ghost"))
                (submit(&m.t("restore_confirm"),"rotate-ccw"))
            }
        }};
    }
    if d["type"] == "profile" {
        let profile = &m.config["profile"];
        return html! {form class="stack" data-form="profile"{
            (heading(m,&m.t("profile")))
            (pair(m,"name","business_name",&profile["name"],false))
            (uploader(m,"profile","logo",&profile["logo"]))
            @for key in ["address","contact","tax_number","header","footer"]{
                (pair(m,key,key,&profile[key],false))
            }
            (footer(m))
        }};
    }
    let code = text(&d["code"]);
    let current = &m.boot["languages"][code];
    let name = languages(m)
        .into_iter()
        .find(|(key, _)| key == code)
        .map(|(_, label)| label)
        .unwrap_or_default();
    let defaults = pos_i18n::bundled(code);
    html! {form class="stack" data-form="language_save"{
        (heading(m,&m.t("translations")))
        div class="grid"{
            (field(m,"code","lang_code","text",&d["code"],true))
            (field(m,"name","language_name","text",&json!(name),true))
        }
        (check(m,"rtl","rtl",code=="ar"||current["rtl"]==true))
        small{(m.t("translations_help"))}
        input type="search" class="translation-filter" placeholder=(m.t("search"));
        div class="translation-list"{
            @for (key,default) in &defaults{
                label class="field" data-search=(format!("{} {} {}",key,default,m.t(key))){
                    span{(key)}
                    input name=(format!("tr_{key}")) value=(text(&current["strings"][key])) placeholder=(default) dir="auto";
                }
            }
        }
        (footer(m))
    }}
}

pub async fn save(ui: Ui, action: &str, key: &str, mut data: Value) -> UiResult {
    match action {
        "backup_create" => {
            invoke("backup_create", Value::Null).await?;
            ui.model.update(|m| m.filter["offset"] = json!(0));
            crate::refresh(ui).await?;
            ui.notify("backup_saved");
            return Ok(());
        }
        "restore" => {
            if ui.model.with_untracked(|m| !m.cart.lines.is_empty()) {
                return Err("restore_unsaved".into());
            }
            let created = ui
                .model
                .with_untracked(|m| {
                    m.items()
                        .iter()
                        .find(|entry| entry["id"] == key)
                        .map(|row| row["created"].clone())
                })
                .ok_or("invalid_backup")?;
            ui.show(json!({"type":"restore","id":key,"created":created}));
            return Ok(());
        }
        "restore_confirm" => {
            let id = ui.modal.with_untracked(|d| d["id"].clone());
            invoke("restore", json!({"id":id,"secret":data["secret"]})).await?;
            ui.close();
            ui.notify("restart_required");
            return Ok(());
        }
        "profile_edit" => {
            ui.show(json!({"type":"profile"}));
            return Ok(());
        }
        "language_edit" => {
            ui.show(json!({"type":"translations","code":key}));
            return Ok(());
        }
        "language_save" => {
            let mut strings = json!({});
            if let Some(fields) = data.as_object() {
                for (name, value) in fields {
                    if let Some(label) = name.strip_prefix("tr_")
                        && !text(value).is_empty()
                    {
                        strings[label] = value.clone();
                    }
                }
            }
            invoke("language_save",json!({"name":data["name"],"code":data["code"],"rtl":data["rtl"],"strings":strings})).await?;
            ui.close();
            let boot = invoke("bootstrap", Value::Null).await?;
            ui.load(boot);
            ui.notify("saved");
            return Ok(());
        }
        "profile" => {
            let mut profile = json!({"logo":text(&catalog::photos(&data)[0])});
            for field in [
                "name",
                "address",
                "contact",
                "tax_number",
                "header",
                "footer",
            ] {
                profile[field] = catalog::label(&data, field);
            }
            data = profile;
        }
        "business_mode" => {
            data = data["business_mode"].clone();
            if ui
                .model
                .with_untracked(|m| m.config["business_mode"] == data)
            {
                return Ok(());
            }
            if ui.model.with_untracked(|m| !m.cart.lines.is_empty()) {
                return Err("finish_orders".into());
            }
        }
        "base" => data = json!(number(&data["base"])),
        "language" => data = data["language"].clone(),
        "appearance" => data["columns"] = json!(number(&data["columns"])),
        "policy" => {
            for name in [
                "idle_minutes",
                "backup_hours",
                "receipt_width",
                "day_minutes",
            ] {
                data[name] = json!(number(&data[name]));
            }
            data["overtime_bps"] = json!(parse(&data["overtime_bps"], 2)?);
        }
        "extra" => {
            let mut entries = json!({});
            if let Some(fields) = data.as_object() {
                for (key, value) in fields {
                    if let Some(i) = key.strip_prefix("key_")
                        && !text(value).trim().is_empty()
                    {
                        entries[text(value).trim()] = data[format!("value_{i}")].clone();
                    }
                }
            }
            data = entries;
        }
        _ => return Err("invalid".into()),
    }
    let config = invoke("settings_save", json!({"key":action,"value":data})).await?;
    ui.load(invoke("bootstrap", Value::Null).await?);
    ui.model.update(|m| {
        m.config = config;
        if action == "business_mode" {
            crate::pos::new_cart(m);
        }
    });
    ui.notify("settings_saved");
    Ok(())
}
