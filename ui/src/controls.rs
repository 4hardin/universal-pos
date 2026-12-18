use crate::model::{Model, scalar, text};
use maud::{Markup, html};
use serde_json::Value;

pub fn icon(name: &str) -> Markup {
    html! {i class="icon" aria-hidden="true" style=(format!("--icon:url('icons/{name}.svg')")) {}}
}

pub fn action(act: &str, key: impl ToString, label: &str, icon_name: &str, class: &str) -> Markup {
    html! {button type="button" data-act=(act) data-key=(key.to_string()) class=(class) title=(label) aria-label=(label) {
        @if !icon_name.is_empty(){(icon(icon_name))}
        @if !class.contains("icon-only"){span{(label)}}
    }}
}

pub fn submit(label: &str, icon_name: &str) -> Markup {
    html! {button class="primary" type="submit" { (label) @if !icon_name.is_empty(){(icon(icon_name))} }}
}

pub fn field(
    m: &Model,
    key: &str,
    label: &str,
    kind: &str,
    value: &Value,
    required: bool,
) -> Markup {
    html! {label class="field"{span{(m.t(label))} input type=(kind) name=(key) value=(scalar(value)) required[required] dir="auto" autocomplete="off";}}
}

pub fn password(
    m: &Model,
    key: &str,
    label: &str,
    hint: &str,
    autocomplete: &str,
    required: bool,
) -> Markup {
    html! {label class="field"{span{(m.t(label))}
        div class="input-wrap"{
            input type="password" name=(key) placeholder=(if hint.is_empty(){String::new()}else{m.t(hint)})
                required[required] autocomplete=(autocomplete) maxlength="128";
            (action("reveal","",&m.t("show_password"),"eye","ghost icon-only"))
        }
    }}
}

pub fn select(
    key: &str,
    label: &str,
    current: &str,
    options: &[(String, String)],
    required: bool,
) -> Markup {
    let compact = matches!(
        key,
        "locale" | "order_kind" | "sale_table" | "sale_currency" | "print_language"
    );
    html! {label class="field"{span class=(if compact{"visually-hidden"}else{""}){(label)}
        div class="select-wrap"{
            select name=(key) required[required] {
                @for (id,name) in options { option value=(id) selected[id==current]{(name)} }
            }
            (icon("chevron-down"))
        }
    }}
}

pub fn languages(m: &Model) -> Vec<(String, String)> {
    let mut options = vec![("en".into(), m.t("English")), ("ar".into(), m.t("Arabic"))];
    if let Some(langs) = m.boot["languages"].as_object() {
        for (code, lang) in langs {
            if !matches!(code.as_str(), "en" | "ar") {
                options.push((code.clone(), text(&lang["name"]).to_string()));
            }
        }
    }
    options
}

pub fn check(m: &Model, key: &str, label: &str, on: bool) -> Markup {
    html! {label class="check"{input type="checkbox" name=(key) checked[on];span{(m.t(label))}}}
}

pub fn brand(m: &Model) -> Markup {
    let logo = text(&m.config["profile"]["logo"]);
    html! {div class="brand"{
        @if m.signed_in() && !logo.is_empty(){img class="brand-logo" data-photo=(logo) alt="";}
        @else{img src="mark.png" alt="";}
        span{(m.t("app"))}
    }}
}

pub fn tabs(m: &Model, options: &[(&str, &str)], current: &str) -> Markup {
    html! {div class="tabs"{
        @for (key,label) in options{
            (action("tab",key,&m.t(label),"",if *key==current{"active"}else{""}))
        }
    }}
}
pub fn choices(m: &Model, key: &str, label: &str, value: &Value, options: &[&str]) -> Markup {
    let entries = options
        .iter()
        .map(|name| (name.to_string(), m.t(name)))
        .collect::<Vec<_>>();
    select(key, &m.t(label), &scalar(value), &entries, true)
}
pub fn pair(m: &Model, key: &str, label: &str, value: &Value, required: bool) -> Markup {
    html! {div class="grid"{
        @for (code,language) in [("en","english"),("ar","arabic")]{
            label class="field"{
                span{(m.t(label))" · "(m.t(language))}
                @if matches!(key,"description"|"header"|"footer"|"address") {
                    textarea dir=(if code=="ar"{"rtl"}else{"ltr"}) name=(format!("{key}_{code}")){(text(&value[code]))}
                }@else{
                    input dir=(if code=="ar"{"rtl"}else{"ltr"}) type="text" name=(format!("{key}_{code}")) value=(text(&value[code])) required[required && code==m.locale.code] autocomplete="off";
                }
            }
        }
    }}
}
pub fn amount_field(
    key: &str,
    label: &str,
    amount: &Value,
    decimals: u8,
    required: bool,
) -> Markup {
    let value = if amount.is_number() {
        pos_core::amount_input(crate::model::number(amount), decimals)
    } else {
        String::new()
    };
    html! {label class="field"{span{(label)}input type="text" inputmode="decimal" name=(key) value=(value) required[required] dir="ltr" autocomplete="off";}}
}
pub fn badge(m: &Model, active: bool) -> Markup {
    html! {span class=(if active{"badge good"}else{"badge"}){(m.t(if active{"active"}else{"inactive"}))}}
}
pub fn heading(m: &Model, title: &str) -> Markup {
    html! {div class="modal-head"{h2{(title)}(action("close","",&m.t("close"),"x","ghost icon-only"))}}
}
pub fn footer(m: &Model) -> Markup {
    html! {div class="form-actions"{(action("close","",&m.t("cancel"),"","ghost"))(submit(&m.t("save"),"check"))}}
}
pub fn empty(title: &str, description: &str, glyph: &str, extra: Markup) -> Markup {
    html! {div class="empty"{
        div class="empty-icon"{(icon(glyph))}h2{(title)}
        @if !description.is_empty(){p{(description)}}
        (extra)
    }}
}
pub fn pager(m: &Model, more: bool) -> Markup {
    let offset = crate::model::number(&m.filter["offset"]);
    html! {@if more || offset>0{div class="pager"{
        button data-act="paginate" data-key="-1" disabled[offset==0]{(icon("chevron-left"))(m.t("previous"))}
        button data-act="paginate" data-key="1" disabled[!more]{(m.t("next"))(icon("chevron-right"))}
    }}}
}

pub fn thumb(key: &Value, glyph: &str) -> Markup {
    html! {div class="thumb"{
        @if text(key).is_empty(){(icon(glyph))}@else{img data-photo=(text(key)) alt="";}
    }}
}
pub fn uploader(m: &Model, kind: &str, label: &str, photos: &Value) -> Markup {
    let keys: Vec<&str> = if photos.is_array() {
        crate::model::array(photos).iter().map(text).collect()
    } else if !text(photos).is_empty() {
        vec![text(photos)]
    } else {
        Vec::new()
    };
    html! {section class="uploader" data-upload=(kind) data-full=(m.t("photo_limit")) data-invalid=(m.t("photo_invalid")) data-camera-error=(m.t("camera_error")) data-large=(m.t("photo_large")) data-remove=(m.t("remove")){
        strong{(m.t(label))}
        input type="hidden" name="photos" value=(serde_json::to_string(&keys).unwrap_or_default());
        div class="previews"{
            @for key in &keys{
                div class="photo-preview"{img data-photo=(key) alt="";button type="button" data-remove-photo=(key) title=(m.t("remove")){"×"}}
            }
        }
        div class="tools"{
            label class="file-button"{(icon("upload"))(m.t("upload"))
                input type="file" accept="image/jpeg,image/webp,image/png" multiple[kind=="item"] hidden;
            }
            button type="button" data-camera{(icon("camera"))(m.t("camera"))}
        }
        div class="camera-box" hidden{
            video autoplay playsinline muted{}
            button type="button" data-capture{(icon("camera"))(m.t("capture"))}
        }
        small{(m.t("photo_tip"))}
        p class="error" role="alert"{}
    }}
}
