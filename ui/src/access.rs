use crate::{UiResult, bridge::invoke, controls::*, model::*};
use leptos::prelude::*;
use maud::{Markup, html};
use pos_shared::{PERMISSIONS, restaurant_permission};
use serde_json::{Value, json};

fn roles(m: &Model, selected: i64) -> impl Iterator<Item = &Value> {
    array(&m.data["roles"])
        .iter()
        .filter(move |role| !m.retail() || role["name"] != "waiter" || role["id"] == selected)
}

pub fn access(m: &Model) -> Markup {
    let current = m.tab("users_list");
    html! {div class="page-stack"{
        div class="toolbar"{
            (tabs(m,&[("users_list","users_list"),("roles","roles")],current))
            (action(if current=="roles"{"role_edit"}else{"user_edit"},"",&m.t("add"),"plus","primary"))
        }
        div class="card list-card"{
            @if current=="roles"{
                div class="scroll-table"{table{
                    thead{tr{th{(m.t("permissions"))}@for role in roles(m,0){
                        th{button class="ghost" data-act="role_edit" data-key=(number(&role["id"])) disabled[role["owner"]==true]{
                            (m.t(text(&role["name"]))) @if role["owner"]!=true{(icon("pencil"))}
                        }}
                    }}}
                    tbody{
                        @for &permission in PERMISSIONS.iter().filter(|p| !m.retail() || !restaurant_permission(p)){
                            tr{td{(m.t(permission))}
                                @for role in roles(m,0){
                                    td class="center"{@if role["owner"]==true||array(&role["permissions"]).iter().any(|v|v==permission){
                                        span class="success"{(icon("check"))}
                                    }@else{"–"}}
                                }
                            }
                        }
                    }
                }}
            }@else{
                @for user in array(&m.data["users"]){
                    div class="list-row"{
                        div class="inline"{(thumb(&user["photo"],"user-round"))strong dir="auto"{(text(&user["display_name"]))}}
                        div class="tools"{
                            span{(m.t(text(&user["role"]["name"])))} (badge(m,user["enabled"]==true))
                            (action("user_edit",number(&user["id"]),&m.t("edit"),"pencil","ghost icon-only"))
                        }
                    }
                }
                (pager(m,array(&m.data["users"]).len()==50))
            }
        }
    }}
}

pub fn audit(m: &Model) -> Markup {
    html! {div class="card list-card"{
        div class="scroll-table"{table{
            thead{tr{@for key in ["when","user","action","subject","details"]{th{(m.t(key))}}}}
            tbody{@for r in array(&m.data){
                tr{
                    td{(m.timestamp(&r["occurred"]))}
                    td dir="auto"{(text(&r["actor"]))}
                    td{(m.t(text(&r["action"])))}
                    td{(text(&r["subject"]))}
                    td{(action("audit_detail",number(&r["id"]),&m.t("details"),"eye","ghost icon-only"))}
                }
            }}
        }}
        (pager(m,array(&m.data).len()==50))
    }}
}

pub fn dialog(m: &Model, d: &Value) -> Markup {
    let r = &d["row"];
    match text(&d["type"]) {
        "audit_detail" => html! {
            (heading(m,&m.t("details")))
            @for (key,label) in [("old","before"),("new","after")]{
                @let value=serde_json::from_str::<Value>(text(&r[key])).unwrap_or_default();
                h3{(m.t(label))}pre dir="ltr"{(serde_json::to_string_pretty(&value).unwrap_or_default())}
            }
        },
        "role_edit" => html! {
            form class="stack" data-form="role_save"{
                (heading(m,&m.t("role")))
                (field(m,"name","name","text",&r["name"],true))
                h3{(m.t("permissions"))}
                div class="grid"{
                    @for &p in PERMISSIONS.iter().filter(|p| !m.retail() || !restaurant_permission(p)){
                        (check(m,p,p,array(&r["permissions"]).iter().any(|v|v==p)))
                    }
                }
                (footer(m))
            }
        },
        _ => html! {
            form class="stack" data-form="user_save"{
                (heading(m,&m.t("user")))
                div class="grid"{
                    (field(m,"display_name","display_name","text",&r["display_name"],true))
                    (select("role_id",&m.t("role"),&if r["id"].is_number(){scalar(&r["role"]["id"])}else{"3".into()},
                        &roles(m,number(&r["role"]["id"])).map(|v|(scalar(&v["id"]),m.t(text(&v["name"])))).collect::<Vec<_>>(),true))
                    (select("language",&m.t("language"),r["language"].as_str().unwrap_or(text(&m.config["language"])),&languages(m),true))
                    (choices(m,"theme","theme",&r["theme"],&["system","light","dark"]))
                    (check(m,"enabled","enabled",r["enabled"]!=false))
                }
                div class="grid"{
                    (crate::entry::pin_field(m,"pin","pin",r.is_null()))
                    (crate::entry::pin_field(m,"confirm","confirm_pin",r.is_null()))
                }
                @if r["has_password"]==true{small{(m.t("replace_password"))}}
                (uploader(m,"user","user_photo",&r["photo"]))
                h3{(m.t("limits"))" · "(text(&m.base()["code"]))}
                div class="grid"{
                    @for (name,scale) in [("discount_bps",2),("refund",m.decimals()),("daily_cash",m.decimals()),("daily_voids",0)]{
                        (amount_field(name,&m.t(name),&r["limits"][name],scale,false))
                    }
                }
                (footer(m))
            }
        },
    }
}

pub async fn process(ui: Ui, action: &str, key: &str, f: Value) -> UiResult {
    let id = key.parse::<i64>().unwrap_or_default();
    if matches!(action, "role_edit" | "user_edit" | "audit_detail") {
        let row = ui.model.with_untracked(|m| {
            let rows = match action {
                "role_edit" => &m.data["roles"],
                "user_edit" => &m.data["users"],
                _ => &m.data,
            };
            array(rows)
                .iter()
                .find(|v| v["id"] == id)
                .cloned()
                .unwrap_or_default()
        });
        ui.show(json!({"type":action,"row":row}));
    } else {
        let uid = ui.modal.with_untracked(|d| number(&d["row"]["id"]));
        let data = if action == "role_save" {
            let permissions: Vec<_> = PERMISSIONS.iter().filter(|p| f[**p] == true).collect();
            json!({"name":f["name"],"id":uid,"permissions":permissions})
        } else {
            let decimals = ui.model.with_untracked(Model::decimals);
            let mut limits = json!({});
            for (name, scale) in [
                ("discount_bps", 2),
                ("refund", decimals),
                ("daily_cash", decimals),
                ("daily_voids", 0),
            ] {
                if !text(&f[name]).is_empty() {
                    limits[name] = json!(parse(&f[name], scale)?);
                }
            }
            let pin = crate::entry::confirmed_pin(&f, uid == 0)?;
            json!({"id":uid,"display_name":f["display_name"],"photo":text(&crate::catalog::photos(&f)[0]),
                "pin":pin,"role_id":number(&f["role_id"]),"language":f["language"],"theme":f["theme"],
                "enabled":f["enabled"],"limits":limits})
        };
        invoke(action, data).await?;
        ui.close();
        ui.load(invoke("bootstrap", Value::Null).await?);
        crate::refresh(ui).await?;
        ui.notify("saved");
    }
    Ok(())
}
