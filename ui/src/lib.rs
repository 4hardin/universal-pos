//! Leptos owns the application state and reactive regions. Maud generates
//! escaped markup inside regions with many dynamic, admin-defined fields.
mod access;
mod bridge;
mod catalog;
mod controls;
mod entry;
mod floor;
mod hr;
mod model;
mod orders;
mod pos;
mod receipts;
mod reports;
mod settings;
use bridge::invoke;
use controls::*;
use leptos::{prelude::*, task::spawn_local};
use maud::{Markup, html};
use model::*;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use web_sys::Element;

type UiResult = Result<(), String>;

#[wasm_bindgen(start)]
pub fn main() {
    leptos::mount::mount_to_body(|| view! {<RegisterApp/>});
}

#[component]
fn RegisterApp() -> impl IntoView {
    let ui = Ui::new();
    let click = move |event: web_sys::MouseEvent| {
        let Some(el) = target(&event).and_then(|t| t.closest("[data-act]").ok().flatten()) else {
            return;
        };
        let action = el.get_attribute("data-act").unwrap_or_default();
        let key = el.get_attribute("data-key").unwrap_or_default();
        if action == "reveal" {
            bridge::reveal(&el);
            return;
        }
        let fields = bridge::form(&el);
        dispatch(ui, action, key, fields);
    };
    let submit = move |event: web_sys::SubmitEvent| {
        event.prevent_default();
        if let Some(el) = target(&event) {
            let action = el.get_attribute("data-form").unwrap_or_default();
            dispatch(ui, action, String::new(), bridge::form(&el));
        }
    };
    let change = move |event: web_sys::Event| {
        if let Some(el) = target(&event) {
            let name = el.get_attribute("name").unwrap_or_default();
            let value = js_sys::Reflect::get(&el, &"value".into())
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_default();
            if matches!(
                name.as_str(),
                "locale"
                    | "preset"
                    | "order_kind"
                    | "sale_table"
                    | "sale_currency"
                    | "share_count"
                    | "target_kind"
                    | "print_language"
                    | "dashboard_currency"
                    | "report_month"
            ) {
                dispatch(ui, name, value, bridge::form(&el));
            }
        }
    };
    let input = move |event: web_sys::Event| {
        if let Some(el) = target(&event)
            && el.get_attribute("name").as_deref() == Some("tendered")
        {
            let value = js_sys::Reflect::get(&el, &"value".into())
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_default();
            pos::preview(ui, &value);
        }
    };
    let callback = Closure::<dyn Fn(String, String)>::new(move |action: String, key: String| {
        if matches!(action.as_str(), "heartbeat" | "touch") {
            if ui.model.with_untracked(Model::signed_in) {
                spawn_local(async move {
                    if let Err(err) = invoke(&action, Value::Null).await {
                        handle_error(ui, err).await;
                    }
                });
            }
        } else if action == "system_theme" {
            bridge::keep_form_state();
            ui.model.update(|_| {});
        } else if action == "refresh" {
            if ui
                .model
                .with_untracked(|m| m.signed_in() && m.page == "dashboard")
                && ui.modal.with_untracked(Value::is_null)
            {
                dispatch(ui, action, key, Value::Null);
            }
        } else if action == "live_search"
            && ui
                .model
                .with_untracked(|m| m.page == "pos" && m.signed_in())
        {
            spawn_local(async move {
                if let Err(err) = pos::process(ui, "live_search", &key, Value::Null).await {
                    handle_error(ui, err).await;
                }
            });
        } else {
            dispatch(ui, action, key, Value::Null);
        }
    });
    Effect::new(move |last: Option<()>| {
        if last.is_none() {
            bridge::listen(callback.as_ref().clone());
            dispatch(ui, "bootstrap".into(), String::new(), Value::Null);
        }
    });
    view! {
        <main id="root" on:click=click on:submit=submit on:change=change on:input=input
            class:busy=move||ui.busy.get()>
            <Show when=move||ui.model.with(Model::signed_in)
                fallback=move||view!{
                    <div id="entry" inner_html=move||ui.model.with(|m|{
                        if m.boot.is_null(){html!{div class="loading"{(m.t("loading"))}}.into_string()}
                        else{entry::entry(m).into_string()}
                    })></div>
                }>
                <Workspace ui=ui/>
            </Show>
            <dialog id="form-dialog">
                <div inner_html=move||ui.modal.with(|d|ui.model.with_untracked(|m|modal_content(m,d).into_string()))></div>
                <div class="dialog-error" role="alert">{move||ui.message.get()}</div>
            </dialog>
            <div class="notice error" role="alert">
                {move||if ui.modal.with(Value::is_null){ui.message.get()}else{String::new()}}
            </div>
            <div class="notice success" role="status">{move||ui.success.get()}</div>
        </main>
    }
}

fn target(event: &web_sys::Event) -> Option<Element> {
    event.target()?.dyn_into().ok()
}

#[component]
fn Workspace(ui: Ui) -> impl IntoView {
    let navigation = Memo::new(move |_| ui.model.with(|m| navigation(m).into_string()));
    let header = Memo::new(move |_| ui.model.with(|m| header(m).into_string()));
    view! {
        <div class="workspace">
            <aside class="sidebar" inner_html=move||navigation.get()></aside>
            <div class="surface">
                <header class="topbar" inner_html=move||header.get()></header>
                <section class="content">
                    <Show when=move||ui.model.with(|m|m.page=="pos")
                        fallback=move||view!{<div class="page-body" inner_html=move||ui.model.with(|m|content(m).into_string())></div>}>
                        <SellingScreen ui=ui/>
                    </Show>
                </section>
            </div>
        </div>
    }
}

#[component]
fn SellingScreen(ui: Ui) -> impl IntoView {
    let browse = Memo::new(move |_| ui.model.with(|m| pos::browse(m).into_string()));
    let cart = Memo::new(move |_| ui.model.with(|m| pos::ticket(m).into_string()));
    view! {
        <div class="register-grid">
            <div class="region" inner_html=move||browse.get()></div>
            <div class="region" inner_html=move||cart.get()></div>
        </div>
    }
}

fn navigation(m: &Model) -> Markup {
    html! {
        (brand(m))
        nav{
            @for (key,glyph,permission) in [
                ("dashboard","layout-dashboard",""),("pos","shopping-cart","sell"),("orders","receipt-text","sell"),
                ("tables","layout-grid","sell"),("catalog","package","items"),("employees","users-round","employees"),
                ("attendance","clock","employees"),("payroll","wallet","payroll"),("reports","chart-column","reports"),
                ("users","shield","users"),("audit","history","audit"),("settings","settings","settings")
            ]{
                @if (key!="tables" || !m.retail()) && (permission.is_empty() || m.can(permission) || (key=="tables" && m.can("tables")) || (key=="settings" && m.can("backup"))){
                    (action("navigate",key,&m.t(key),glyph,if key==m.page{"nav selected"}else{"nav"}))
                }
            }
        }
        div class="sidebar-bottom"{
            (action("logout","",&m.t("logout"),"log-out","nav"))
        }
    }
}

fn header(m: &Model) -> Markup {
    let user = &m.boot["user"];
    let theme = if bridge::dark_theme() {
        "light"
    } else {
        "dark"
    };
    html! {
        div class="page-title"{h1{(m.t(&m.page))}small dir="auto"{(text(&m.boot["business"]))}}
        div class="bar-actions"{
            div class="language-picker"{(icon("globe"))(select("locale",&m.t("language"),&m.locale.code,&languages(m),true))}
            (action("theme",theme,&m.t(theme),if theme=="light"{"sun"}else{"moon"},"icon-only soft"))
            (action("lock","",&m.t("lock"),"lock-keyhole","icon-only soft"))
            button type="button" class="user-box" data-act="preferences" title=(m.t("preferences")){b{(text(&user["display_name"]).chars().next().unwrap_or(' '))}
                div{strong dir="auto"{(text(&user["display_name"]))}small{(m.t(text(&user["role"]["name"])))}}}
        }
    }
}
fn content(m: &Model) -> Markup {
    match m.page.as_str() {
        "catalog" => catalog::catalog(m),
        "tables" if !m.retail() => floor::floor(m),
        "orders" => orders::orders(m),
        "employees" | "attendance" | "payroll" => hr::view(m),
        "dashboard" => reports::dashboard(m),
        "reports" => reports::report(m),
        "settings" => settings::settings(m),
        "users" => access::access(m),
        "audit" => access::audit(m),
        _ => html! {div class="card"{(m.t(&m.page))}},
    }
}
fn modal_content(m: &Model, d: &Value) -> Markup {
    match text(&d["type"]) {
        "profile" | "translations" | "restore" => settings::dialog(m, d),
        "user_edit" | "role_edit" | "audit_detail" => access::dialog(m, d),
        "payment" | "line_edit" | "customer" | "order_discount" | "clear_cart" | "shortcuts" => {
            pos::dialog(m, d)
        }
        "transfer" | "history" | "void_order" | "refund_order" => orders::dialog(m, d),
        "receipt" => receipts::dialog(m, d),
        "preferences" => html! {form data-form="save_preferences" class="stack"{
            (heading(m,&m.t("preferences")))
            (select("language",&m.t("language"),&m.locale.code,&languages(m),true))
            (choices(m,"theme","theme",&m.boot["theme"],&["system","light","dark"]))
            (footer(m))
        }},
        "new_shift" | "correct" | "compensation" | "pay_details" => hr::dialog(m, d),
        _ => catalog::dialog(m, d),
    }
}

fn dispatch(ui: Ui, action: String, key: String, data: Value) {
    if ui.busy.get_untracked() {
        return;
    }
    ui.busy.set(true);
    ui.message.set(String::new());
    spawn_local(async move {
        if let Err(err) = process(ui, &action, &key, data).await {
            handle_error(ui, err).await;
        }
        ui.busy.set(false);
    });
}

async fn handle_error(ui: Ui, error: String) {
    if matches!(error.as_str(), "locked" | "login_required") {
        if let Ok(boot) = invoke("bootstrap", Value::Null).await {
            ui.load(boot);
        }
    } else {
        ui.message.set(ui.model.with_untracked(|m| m.error(&error)));
    }
}

async fn process(ui: Ui, action: &str, key: &str, data: Value) -> UiResult {
    match action {
        "choose_account" => {
            ui.model
                .update(|m| m.boot["selected_user"] = json!(key.parse::<i64>().ok()));
            bridge::focus(".signin-form [name=secret]");
        }
        "bootstrap" | "logout" | "unlock" | "login" | "lock" => {
            let mut data = data;
            if action == "login" {
                data["user_id"] = json!(number(&data["user_id"]));
            }
            let result = invoke(action, data).await?;
            ui.load(result);
            if ui.model.with_untracked(Model::signed_in) {
                refresh(ui).await?;
            }
        }
        "wizard" => {
            if let Some(setup) = entry::step(ui, data)? {
                ui.load(invoke("setup", setup).await?);
                refresh(ui).await?;
            }
        }
        "back" => ui.model.update(|m| m.step = m.step.saturating_sub(1)),
        "preset" => ui.model.update(|m| {
            entry::merge_fields(&mut m.wizard, &data);
            if let Some((code, symbol, decimals)) =
                entry::PRESETS.iter().find(|(code, _, _)| *code == key)
            {
                m.wizard["code"] = json!(code);
                m.wizard["symbol"] = json!(symbol);
                m.wizard["decimals"] = json!(decimals);
            } else {
                m.wizard["code"] = json!("");
                m.wizard["symbol"] = json!("");
                m.wizard["decimals"] = json!(2);
            }
        }),
        "preferences" => ui.show(json!({"type":"preferences"})),
        "save_preferences" => {
            invoke("preferences", data).await?;
            ui.load(invoke("bootstrap", Value::Null).await?);
            ui.notify("saved");
        }
        "theme" | "locale" => {
            let field = if action == "theme" {
                "theme"
            } else {
                "language"
            };
            if ui.model.with_untracked(Model::signed_in) {
                let user = invoke("preferences", json!({(field):key})).await?;
                ui.model.update_untracked(|m| m.boot["user"] = user);
            }
            bridge::keep_form_state();
            ui.model.update(|m| {
                m.boot[field] = json!(key);
                if !m.wizard.is_null() {
                    m.wizard[field] = json!(key);
                }
                m.apply_locale();
            });
        }
        "navigate" => {
            ui.model.update(|m| {
                m.page = key.to_owned();
                m.filter = match key {
                    "pos" => json!({"limit":36}),
                    "settings" if !m.can("settings") => json!({"tab":"backup"}),
                    _ => json!({}),
                };
                m.data = Value::Null;
            });
            refresh(ui).await?;
        }
        "tab" | "paginate" | "search" => {
            ui.model.update(|m| match action {
                "tab" => m.filter = json!({"tab":key}),
                "paginate" => {
                    let step = m.filter["limit"].as_i64().unwrap_or(50);
                    let offset =
                        number(&m.filter["offset"]) + key.parse::<i64>().unwrap_or(0) * step;
                    m.filter["offset"] = json!(offset.max(0));
                }
                _ => {
                    crate::entry::merge_fields(&mut m.filter, &data);
                    m.filter["offset"] = json!(0);
                    m.filter["category"] = optional_id(&data["category"]);
                }
            });
            refresh(ui).await?;
        }
        "new_record" | "edit_record" | "archive" | "delete_record" | "confirm_delete"
        | "record_save" | "rates" => catalog::process(ui, action, key, data).await?,
        "backup_create" | "restore" | "restore_confirm" | "profile_edit" | "profile" | "base"
        | "business_mode" | "language" | "policy" | "appearance" | "extra" | "language_edit"
        | "language_save" => settings::save(ui, action, key, data).await?,
        "role_edit" | "user_edit" | "role_save" | "user_save" | "audit_detail" => {
            access::process(ui, action, key, data).await?
        }
        "area" | "edit_floor" | "position" => floor::process(ui, action, key).await?,
        "dashboard_currency" | "refresh" | "run_report" | "report_month" => {
            reports::process(ui, action, key, data).await?
        }
        "add_item" | "scan" | "category" | "order_kind" | "sale_table" | "sale_currency"
        | "plus" | "minus" | "line_edit" | "customer" | "order_discount" | "clear_cart"
        | "shortcuts" | "clear_confirm" | "line_save" | "customer_save" | "discount_save"
        | "table_sale" | "resume" | "hold" | "send_order" | "pay" | "split_bill"
        | "share_count" | "undo_payment" | "record_payment" => {
            pos::process(ui, action, key, data).await?
        }
        "transfer" | "transfer_mode" | "target_kind" | "transfer_save" | "adjust"
        | "void_order" | "refund_order" | "receipt" | "history" => {
            orders::process(ui, action, key, data).await?
        }
        "print_language" | "print" | "pdf" | "csv" | "kitchen_toggle" | "show_exports" => {
            receipts::process(ui, action, key).await?
        }
        "new_shift" | "correct" | "clock" | "shift" | "correction" | "pay_tab" | "compensation"
        | "salary" | "reward" | "pay_details" => hr::process(ui, action, key, data).await?,
        "close" => {
            let paid = ui
                .modal
                .with_untracked(|d| d["type"] == "receipt" && d["paid_now"] == true);
            ui.close();
            if paid {
                refresh(ui).await?;
            }
        }
        _ => return Err("invalid".into()),
    }
    Ok(())
}
async fn refresh(ui: Ui) -> UiResult {
    let (page, mut filter) = ui
        .model
        .with_untracked(|m| (m.page.clone(), m.filter.clone()));
    let config = invoke("config", Value::Null).await?;
    let data = match page.as_str() {
        "pos" => {
            filter["kind"] = json!("item");
            filter["active"] = json!(true);
            filter["limit"] = json!(36);
            invoke("records", filter).await?
        }
        "orders" => {
            filter["status"] = filter["tab"].clone();
            invoke("orders", filter).await?
        }
        "catalog" => {
            filter["kind"] = json!("item");
            invoke("records", filter).await?
        }
        "users" => invoke("access", filter).await?,
        "settings" if filter["tab"] == "backup" => invoke("backups", filter).await?,
        "audit" => invoke("audit", filter).await?,
        "employees" | "attendance" | "payroll" => hr::load(&page, &filter).await?,
        "dashboard" | "reports" => reports::load(&page, &filter).await?,
        _ => Value::Null,
    };
    ui.model.update(|m| {
        m.config = config;
        m.data = data;
        pos::prepare(m);
    });
    if page == "pos" {
        bridge::focus("#scan");
    }
    Ok(())
}
