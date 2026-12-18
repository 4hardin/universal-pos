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
    let locked = m.boot["locked"] == true;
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
                        form class="stack signin-form" data-form=(if locked{"unlock"}else{"login"}){
                            div class="intro"{
                                h1{(m.t(if locked{"locked_title"}else{"welcome"}))}
                                p{(m.t(if locked{"unlock_intro"}else{"sign_in_intro"}))}
                            }
                            @if locked {
                                div class="operator-name"{(icon("user-round")) bdi{(text(&m.boot["screen_name"]))}}
                            } @else {
                                label class="field"{span{(m.t("username"))}input name="username" required autocomplete="username" dir="auto";}
                            }
                            (password(m,"secret",if locked{"password_or_pin"}else{"password"},"","current-password",true))
                            (submit(&m.t(if locked{"unlock"}else{"sign_in"}),if locked{"unlock"}else{"arrow-right"}))
                            @if locked{(action("logout","",&m.t("switch_user"),"user","ghost"))}
                        }
                    }
                }
            }
        }
    }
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
            div class="grid"{
                (field(m,"display_name","display_name","text",&w["display_name"],true))
                (field(m,"username","username","text",&w["username"],true))
            }
            (password(m,"password","password","password_hint","new-password",true))
            (password(m,"confirm","confirm_password","","new-password",true))
            label class="field"{span{(m.t("pin"))" · "(m.t("optional"))}
                input name="pin" type="password" inputmode="numeric" autocomplete="off" placeholder=(m.t("pin_hint")) maxlength="10";
            }
        },
        _ => html! {
            div class="intro"{h1{(m.t("first_item"))}p{(m.t("first_intro"))}}
            (field(m,"item","item_name","text",&w["item"],false))
            (field(m,"price","price","text",&w["price"],false))
            (field(m,"table","table_name","text",&w["table"],false))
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

pub fn step(ui: Ui, form: Value) -> Result<Option<Value>, String> {
    let step = ui.model.with_untracked(|m| m.step);
    if step == 1 {
        if form["password"] != form["confirm"] {
            return Err("password_mismatch".into());
        }
        if text(&form["password"]).chars().count() < 8 {
            return Err("password_length".into());
        }
        let pin = text(&form["pin"]);
        if !pin.is_empty()
            && (!(4..=10).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err("pin_length".into());
        }
        if text(&form["username"]).len() < 2 {
            return Err("username_rules".into());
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
