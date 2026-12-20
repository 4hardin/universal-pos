use crate::controls::*;
use crate::model::*;
use leptos::prelude::*;
use maud::{Markup, html};
use serde_json::{Value, json};

pub const PRESETS: [(&str, &str, u8); 7] = [
    ("IQD", "د.ع", 0),
    ("USD", "$", 2),
    ("EUR", "€", 2),
    ("GBP", "£", 2),
    ("AED", "د.إ", 2),
    ("SAR", "ر.س", 2),
    ("TRY", "₺", 2),
];

pub fn entry(m: &Model) -> Markup {
    let setup = m.boot["configured"] != true;
    let theme = if crate::bridge::dark_theme() {
        "light"
    } else {
        "dark"
    };
    let titles = ["your_business", "owner_account", "first_sale"];
    html! {
        section class="onboarding"{
            div class="welcome-box"{
                aside class="art-panel"{
                    (brand(m))
                    div class="stage-art"{div class="orbit"{} img src="register.png" alt="";}
                    div class="privacy"{(icon("shield-check")) div{strong{(m.t("offline"))} p{(m.t("private"))}}}
                }
                section class="entry-pane"{
                    div class="entry-tools"{
                        div class="language-picker"{
                            (icon("globe"))
                            (select("locale",&m.t("language"),&m.locale.code,&languages(m),true))
                        }
                        (action("theme",theme,&m.t(theme),if theme=="light"{"sun"}else{"moon"},"icon-only soft"))
                    }
                    @if setup {
                        form class="stack setup-form" data-form="wizard"{
                            ol class="steps"{
                                @for (index,title) in titles.iter().enumerate(){
                                    li class=(if index<m.step{"done"}else if index==m.step{"current"}else{""}){
                                        b{@if index<m.step{(icon("check"))}@else{(m.locale.digits(index+1))}}
                                        span{(m.t(title))}
                                    }
                                }
                            }
                            (setup_step(m))
                            div class="form-actions"{
                                @if m.step>0 {(action("back","",&m.t("back"),"arrow-left","ghost"))}
                                (submit(&m.t(if m.step<2{"continue"}else{"finish"}),"arrow-right"))
                            }
                        }
                    } @else {
                        (sign_in(m))
                    }
                }
            }
        }
    }
}

fn sign_in(m: &Model) -> Markup {
    let locked = m.boot["locked"] == true;
    let accounts = array(&m.boot["accounts"]);
    let selected = if accounts.len() == 1 {
        accounts.first()
    } else {
        accounts
            .iter()
            .find(|user| user["id"] == m.boot["selected_user"])
    };
    html! {
        @if let Some(user) = selected {
            @let legacy = user["has_password"] == true;
            form class="stack signin-form" data-form=(if locked{"unlock"}else{"login"}) {
                input type="hidden" name="user_id" value=(number(&user["id"]));
                h1 class="operator-name" {
                    (thumb(&user["photo"],"user-round"))
                    bdi{(text(&user["display_name"]))}
                    @if locked{(icon("lock"))}
                }
                @if legacy {
                    (password(m,"secret",if user["has_pin"]==true{"password_or_pin"}else{"password"},"","current-password",true))
                } @else {
                    (pin_field(m,"secret","pin",true))
                }
                @if user["has_pin"] == true {
                    div class="pin-pad" dir="ltr" {
                        @for n in [1,2,3,4,5,6,7,8,9] {
                            button type="button" class="soft" data-digit=(n){(m.locale.digits(n))}
                        }
                        button type="button" class="ghost" data-digit="clear" aria-label=(m.t("clear")){(icon("x"))}
                        button type="button" class="soft" data-digit="0"{(m.locale.digits(0))}
                        button type="button" class="ghost" data-digit="erase" aria-label=(m.t("erase_digit")){"⌫"}
                    }
                }
                (submit(&m.t(if locked{"unlock"}else{"sign_in"}),if locked{"unlock"}else{"arrow-right"}))
                @if locked || accounts.len()>1 {
                    (action(if locked{"logout"}else{"choose_account"},"",&m.t("switch_user"),"user-round","ghost"))
                }
            }
        } @else {
            div class="stack signin-form" {
                div class="intro"{h1{(m.t("welcome"))}p{(m.t("choose_account"))}}
                div class="account-list"{
                    @for user in accounts {
                        button class="soft" type="button" data-act="choose_account" data-key=(number(&user["id"])) {
                            (thumb(&user["photo"],"user-round"))
                            bdi{(text(&user["display_name"]))}
                            @if accounts.iter().any(|other| other["id"] != user["id"] && other["display_name"] == user["display_name"]) {
                                small{"#"(m.locale.digits(number(&user["id"])))}
                            }
                        }
                    }
                }
                @if locked{(action("logout","",&m.t("switch_user"),"user-round","ghost"))}
            }
        }
    }
}

pub fn pin_field(m: &Model, name: &str, label: &str, required: bool) -> Markup {
    html! {
        label class="field" {
            span{(m.t(label))}
            input name=(name) type="password" inputmode="numeric" dir="ltr" autocomplete="off"
                required[required] minlength="4" maxlength="4" placeholder=(m.t(if required{"pin_hint"}else{"keep_blank"}));
        }
    }
}

pub fn confirmed_pin(form: &Value, required: bool) -> Result<Option<String>, String> {
    let pin = pos_shared::pin_digits(text(&form["pin"]));
    if pin != pos_shared::pin_digits(text(&form["confirm"])) {
        return Err("pin_mismatch".into());
    }
    if !required && pin.is_empty() {
        return Ok(None);
    }
    if !pos_shared::valid_pin(&pin) {
        return Err("pin_length".into());
    }
    Ok(Some(pin))
}

pub fn business_mode(m: &Model, value: &Value) -> Markup {
    choices(
        m,
        "business_mode",
        "business_mode",
        value,
        &["retail", "restaurant"],
    )
}

fn setup_step(m: &Model) -> Markup {
    let w = &m.wizard;
    match m.step {
        0 => {
            let mut currencies = PRESETS
                .iter()
                .map(|(code, _, _)| (code.to_string(), format!("{code}  ·  {}", m.t(code))))
                .collect::<Vec<_>>();
            currencies.push(("other".into(), m.t("other")));
            let other = w["preset"] == "other";
            html! {
                div class="intro"{h1{(m.t("setup_title"))}p{(m.t("setup_intro"))}}
                label class="field"{span{(m.t("business_name"))}
                    div class="input-wrap leading"{
                        (icon("store"))
                        input name="business" dir="auto" value=(text(&w["business"])) placeholder=(m.t("business_hint")) required maxlength="140";
                    }
                }
                (business_mode(m,&w["business_mode"]))
                (select("preset",&m.t("base_currency"),if other{"other"}else{text(&w["code"])},&currencies,true))
                @if other{
                    div class="grid three"{
                        (field(m,"code","currency_code","text",&w["code"],true))
                        (field(m,"symbol","symbol","text",&w["symbol"],true))
                        (field(m,"decimals","decimals","number",&w["decimals"],true))
                    }
                }
                (select("language",&m.t("default_language"),text(&w["language"]),&languages(m),true))
            }
        }
        1 => html! {
            div class="intro"{h1{(m.t("create_owner"))}p{(m.t("create_intro"))}}
            (field(m,"display_name","display_name","text",&w["display_name"],true))
            (pin_field(m,"pin","pin",true))
            (pin_field(m,"confirm","confirm_pin",true))
        },
        _ => html! {
            div class="intro"{h1{(m.t("first_item"))}p{(m.t(if w["business_mode"]=="retail"{"first_retail_intro"}else{"first_intro"}))}}
            (field(m,"item","item_name","text",&w["item"],false))
            (field(m,"price","price","text",&w["price"],false))
            @if w["business_mode"]=="restaurant"{(field(m,"table","table_name","text",&w["table"],false))}
        },
    }
}

pub fn merge_fields(dest: &mut Value, src: &Value) {
    if let Some(entries) = src.as_object() {
        for (key, value) in entries {
            dest[key] = value.clone();
        }
    }
}

pub fn step(ui: Ui, mut form: Value) -> Result<Option<Value>, String> {
    let step = ui.model.with_untracked(|m| m.step);
    if step == 1 {
        form["pin"] = json!(confirmed_pin(&form, true)?);
        if let Some(fields) = form.as_object_mut() {
            fields.remove("confirm");
        }
    }
    if step == 2 {
        let mut setup = ui.model.with_untracked(|m| m.wizard.clone());
        merge_fields(&mut setup, &form);
        setup["price"] = json!(parse(&form["price"], number(&setup["decimals"]) as u8)?);
        return Ok(Some(setup));
    }
    ui.model.update(|m| {
        merge_fields(&mut m.wizard, &form);
        if step == 0 {
            if let Some((code, symbol, decimals)) = PRESETS
                .iter()
                .find(|(code, _, _)| *code == text(&form["preset"]))
            {
                m.wizard["code"] = json!(code);
                m.wizard["symbol"] = json!(symbol);
                m.wizard["decimals"] = json!(decimals);
            } else {
                m.wizard["decimals"] = json!(number(&form["decimals"]));
            }
            m.boot["language"] = form["language"].clone();
            m.apply_locale();
        }
        m.step += 1;
    });
    Ok(None)
}
