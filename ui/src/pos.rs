use crate::{
    UiResult,
    bridge::{self, invoke},
    controls::*,
    model::*,
};
use leptos::prelude::*;
use maud::{Markup, html};
use pos_core::{calculate, line_from_item, selling_price};
use pos_shared::{Bill, Cart, Currency, Item, Line, Reduction, Sale, Tax};
use serde_json::{Value, json};

mod payment;
pub use payment::preview;

pub fn new_cart(m: &mut Model) {
    let currency = number(&m.config["base"]);
    let order_type = m
        .records("order_type")
        .find(|r| r["data"]["active"] == true)
        .map(|r| number(&r["id"]))
        .unwrap_or_default();
    m.cart = Cart {
        token: bridge::token(),
        currency,
        order_type,
        ..Default::default()
    };
    m.cart_currency = m.base().clone();
    m.saved_status.clear();
}

pub fn prepare(m: &mut Model) {
    if m.cart.token.is_empty()
        || (m.cart.lines.is_empty()
            && (m.find(m.cart.order_type)["data"]["active"] != true
                || m.find(m.cart.currency)["data"]["active"] != true))
    {
        new_cart(m);
    }
    if m.cart.id == 0 {
        m.cart_currency = m.find(m.cart.currency)["data"].clone();
    }
}

pub fn table_options(m: &Model, current: Option<i64>) -> Vec<(String, String)> {
    let mut tables = vec![("".into(), m.t("select_table"))];
    for r in m.records("table") {
        let d = &r["data"];
        let id = number(&r["id"]);
        if d["active"] == true
            && d["merged_into"].is_null()
            && m.find(number(&d["area"]))["data"]["active"] == true
            && (current == Some(id) || m.config["occupied"][id.to_string()].is_null())
        {
            tables.push((
                id.to_string(),
                format!("{} · {}", m.label(&d["area"]), m.name(&d["name"])),
            ));
        }
    }
    tables
}

pub fn enabled_options(m: &Model, kind: &str) -> Vec<(String, String)> {
    m.records(kind)
        .filter(|r| r["data"]["active"] == true)
        .map(|r| (scalar(&r["id"]), m.name(&r["data"]["name"])))
        .collect()
}

fn to_line(m: &Model, record: &Value) -> Result<Line, String> {
    let mut d = record["data"].clone();
    if d["cost"].is_null() {
        d["cost"] = json!(0);
    }
    let item: Item = serde_json::from_value(d).map_err(|_| "invalid")?;
    let currency: Currency =
        serde_json::from_value(m.cart_currency.clone()).map_err(|_| "currency_invalid")?;
    let base: Currency =
        serde_json::from_value(m.base().clone()).map_err(|_| "currency_invalid")?;
    let tax: Tax = if let Some(id) = item.tax {
        serde_json::from_value(m.find(id)["data"].clone()).map_err(|_| "invalid")?
    } else {
        Tax::default()
    };
    let price = selling_price(&item, &base, &currency)?;
    Ok(line_from_item(number(&record["id"]), &item, price, tax))
}

fn line_name(m: &Model, line: &Line) -> String {
    if (m.locale.code == "ar" && !line.name.ar.is_empty()) || line.name.en.is_empty() {
        line.name.ar.clone()
    } else {
        line.name.en.clone()
    }
}

fn money(m: &Model, amount: i64) -> String {
    m.locale.money(amount, &m.cart_currency)
}
fn decimals(m: &Model) -> u8 {
    number(&m.cart_currency["decimals"]) as u8
}

pub fn browse(m: &Model) -> Markup {
    let category = number(&m.filter["category"]);
    let columns = number(&m.config["appearance"]["columns"]);
    html! {
        section class="browse"{
            form class="toolbar" data-form="scan"{
                div class="input-wrap leading search-box"{
                    (icon("scan-barcode"))
                    input type="search" id="scan" name="query" aria-label=(m.t("item_search")) placeholder=(format!("{}   ·   F2",m.t("item_search"))) autocomplete="off" value=(text(&m.filter["query"]));
                }
                button class="soft icon-only" type="submit" title=(m.t("search")){(icon("search"))}
                (action("shortcuts","",&m.t("shortcuts"),"keyboard","soft icon-only"))
            }
            div class="categories"{
                (action("category","0",&m.t("all"),"layout-grid",if category==0{"primary"}else{"chip"}))
                @for c in m.records("category").filter(|r|r["data"]["active"]==true){
                    @let d=&c["data"];
                    button type="button" data-act="category" data-key=(number(&c["id"])) class=(if c["id"]==category{"primary"}else{"chip"}){
                        @if text(&d["icon"]).is_empty(){i class="dot" style=(format!("background:{}",text(&d["color"]))){}}
                        @else{span{(text(&d["icon"]))}}
                        (m.name(&d["name"]))
                    }
                }
            }
            div class="products-scroll"{
                @if m.items().is_empty(){
                    @if category==0 && text(&m.filter["query"]).is_empty(){
                        (empty(&m.t("no_items"),&m.t("start_items"),"package-open",if m.can("items"){action("new_record","item",&m.t("new_item"),"plus","primary")}else{html!{}}))
                    }@else{(empty(&m.t("no_results"),"","search",action("category","0",&m.t("reset"),"rotate-ccw","soft")))}
                }
                div class="products" style=(if columns>0{format!("--layout:repeat({columns},minmax(0,1fr))")}else{String::new()}){
                    @for r in m.items(){
                        @let d=&r["data"];
                        @let category=&m.find(number(&d["category"]))["data"];
                        @let price=to_line(m,r).map(|line|money(m,line.price)).unwrap_or_else(|_|m.t("exchange_required"));
                        @let sold_out=d["track"]==true && number(&d["stock"])<=0;
                        button type="button" class="product" data-act="add_item" data-key=(number(&r["id"])) disabled[sold_out]{
                            div class="product-art" style=(format!("--art:{}",category["color"].as_str().unwrap_or("var(--primary)"))){
                                @if let Some(key)=d["photos"][0].as_str(){img data-photo=(key) alt="";}
                                @else if !text(&category["icon"]).is_empty(){span class="category-mark"{(text(&category["icon"]))}}
                                @else{(icon("package"))}
                                @if d["track"]==true{span class=(if sold_out{"stock-label error"}else{"stock-label"}){(if sold_out{m.t("out_of_stock")}else{m.locale.digits(number(&d["stock"]))})}}
                            }
                            strong dir="auto"{(m.name(&d["name"]))}
                            div class="price-row"{bdi{(price)}span{(icon("plus"))}}
                        }
                    }
                }
                (pager(m,m.data["more"]==true))
            }
        }
    }
}

pub fn ticket(m: &Model) -> Markup {
    let bill = calculate(&m.cart).unwrap_or_default();
    let cart = &m.cart;
    let has_items = !cart.lines.is_empty();
    let dine = !m.retail() && m.find(cart.order_type)["data"]["service"] == "dine_in";
    let currencies = m
        .records("currency")
        .filter(|r| r["data"]["active"] == true)
        .map(|r| (scalar(&r["id"]), scalar(&r["data"]["code"])))
        .collect::<Vec<_>>();
    html! {aside class="cart card"{
        div class="toolbar"{
            h2{(m.t("cart"))@if cart.id>0{" #"(m.locale.digits(cart.id))}}
            div class="tools"{
                (action("customer","",&m.t("customer"),"user-round",if cart.customer.is_empty(){"ghost icon-only"}else{"icon-only chosen"}))
                @if has_items{(action("clear_cart","",&m.t("clear"),"trash-2","ghost icon-only danger"))}
            }
        }
        @if !cart.customer.is_empty(){small dir="auto"{(&cart.customer)}}
        @if cart.id==0 && (!m.retail() || currencies.len()>1){
            div class="order-kind"{
                @if !m.retail(){(select("order_kind",&m.t("order_type"),&cart.order_type.to_string(),&enabled_options(m,"order_type"),true))}
                @if currencies.len()>1{(select("sale_currency",&m.t("currency"),&cart.currency.to_string(),&currencies,true))}
            }
            @if dine{(select("sale_table",&m.t("table"),&cart.table_id.unwrap_or_default().to_string(),&table_options(m,cart.table_id),true))}
        }@else if !m.retail(){
            div class="inline"{
                span class="badge accent"{(m.label(&json!(cart.order_type)))}
                @if let Some(table)=cart.table_id{strong{(m.label(&json!(table)))}}
                @if let Some(n)=cart.number{strong{"#"(m.locale.digits(n))}}
            }
        }
        div class="cart-lines"{
            @if !has_items{(empty(&m.t("cart_empty"),&m.t("cart_tip"),"shopping-basket",html!{}))}
            @for (idx,line) in cart.lines.iter().enumerate(){
                div class="cart-line"{
                    button type="button" class="line-info" data-act="line_edit" data-key=(idx){
                        bdi{(line_name(m,line))}strong class="num"{(money(m,bill.lines.get(idx).map(|v|v.total).unwrap_or_default()))}
                    }
                    @if !line.note.is_empty(){small dir="auto"{(&line.note)}}
                    div class="line-controls"{
                        div class="stepper"{
                            (action("minus",idx,&m.t("decrease"),if line.quantity==1{"trash-2"}else{"minus"},"icon-only ghost"))
                            strong{(m.locale.digits(line.quantity))}
                            (action("plus",idx,&m.t("increase"),"plus","icon-only ghost"))
                        }
                        small class="num"{(money(m,line.price))}
                        (action("line_edit",idx,&m.t("edit"),"pencil","icon-only ghost"))
                    }
                }
            }
        }
        div class="summary"{
            div{span{(m.t("subtotal"))}bdi{(money(m,bill.totals.subtotal))}}
            div{
                @if m.can("discounts"){
                    button type="button" data-act="order_discount" class="link-btn"{(icon("tag"))(m.t("discount"))}
                }@else{span{(m.t("discount"))}}
                bdi{(money(m,-bill.totals.discounts))}
            }
            div{span{(m.t("tax"))}bdi{(money(m,bill.totals.tax))}}
            div class="amount-due"{strong{(m.t("total"))}strong{(money(m,bill.totals.total))}}
        }
        div class="cart-buttons"{
            @if m.saved_status!="open"{
                button disabled[!has_items] type="button" data-act="hold" class="soft"{(icon("pause"))(m.t("hold"))}
            }
            @if !m.retail() && (dine || cart.id>0){
                button disabled[!has_items] type="button" data-act="send_order" class="soft"{(icon("send"))(m.t("send"))}
            }
            button disabled[!has_items] type="button" data-act="pay" class="primary"{(icon("credit-card"))(m.t("pay"))}
        }
    }}
}

fn discount_fields(m: &Model, rule: &Reduction) -> Markup {
    let mut choices = vec![("custom".into(), m.t("custom"))];
    choices.extend(enabled_options(m, "discount"));
    html! {
        @if choices.len()>1{(select("rule",&m.t("discount_rule"),"custom",&choices,true))}
        div class="grid"{
            (crate::controls::choices(m,"mode","mode",&json!(rule.mode),&["percent","fixed","unit"]))
            (amount_field("amount",&m.t("amount"),&json!(rule.amount),if matches!(rule.mode.as_str(),""|"percent"){2}else{decimals(m)},false))
        }
    }
}

fn discount(m: &Model, f: &Value) -> Result<Reduction, String> {
    let chosen = number(&f["rule"]);
    if chosen > 0 {
        let rule = &m.find(chosen)["data"];
        let mut amount = number(&rule["amount"]);
        if rule["mode"] != "percent" && m.cart.currency != number(&m.config["base"]) {
            let from: Currency =
                serde_json::from_value(m.base().clone()).map_err(|_| "currency_invalid")?;
            let to: Currency =
                serde_json::from_value(m.cart_currency.clone()).map_err(|_| "currency_invalid")?;
            amount = pos_core::convert(amount, &from, &to).ok_or("exchange_required")?;
        }
        return Ok(Reduction {
            amount,
            mode: text(&rule["mode"]).into(),
        });
    }
    let amount = parse(
        &f["amount"],
        if f["mode"] == "percent" {
            2
        } else {
            decimals(m)
        },
    )?;
    Ok(if amount == 0 {
        Reduction::default()
    } else {
        Reduction {
            amount,
            mode: text(&f["mode"]).into(),
        }
    })
}

pub fn dialog(m: &Model, d: &Value) -> Markup {
    match text(&d["type"]) {
        "line_edit" => {
            let Some(line) = m.cart.lines.get(number(&d["index"]) as usize) else {
                return html! {};
            };
            html! {form class="stack" data-form="line_save"{
                (heading(m,&line_name(m,line)))
                @if line.carried.is_none(){
                    div class="grid"{
                        (field(m,"quantity","quantity","number",&json!(line.quantity),true))
                        @if m.can("prices"){(amount_field("price",&m.t("price"),&json!(line.price),decimals(m),true))}
                    }
                    @if m.can("discounts"){h3{(m.t("line_discount"))}(discount_fields(m,&line.discount))}
                }
                (field(m,"note","item_note","text",&json!(line.note),false))
                (footer(m))
            }}
        }
        "order_discount" => html! {form class="stack" data-form="discount_save"{
            (heading(m,&m.t("order_discount")))(discount_fields(m,&m.cart.discount))(footer(m))
        }},
        "customer" => html! {form class="stack" data-form="customer_save"{
            (heading(m,&m.t("customer")))(field(m,"customer","customer","text",&json!(m.cart.customer),false))(footer(m))
        }},
        "clear_cart" => html! {div class="stack"{
            (heading(m,&m.t("clear_cart")))p{(m.t("clear_cart_hint"))}
            div class="form-actions"{(action("close","",&m.t("cancel"),"","ghost"))(action("clear_confirm","",&m.t("clear"),"trash-2","primary destructive"))}
        }},
        "shortcuts" => html! {
            (heading(m,&m.t("shortcuts")))
            @for (key,label) in [("F2","search"),("F4","hold"),("F6","send_order"),("F8","pay"),("Ctrl + L","lock"),("Esc","close")]{
                @if key!="F6" || !m.retail(){div class="list-row"{span{(m.t(label))}kbd dir="ltr"{(key)}}}
            }
        },
        _ => payment::view(m, d),
    }
}

fn change_cart(ui: Ui, change: impl FnOnce(&Model, &mut Cart) -> UiResult) -> UiResult {
    let cart = ui.model.with_untracked(|m| -> Result<Cart, String> {
        let mut next = m.cart.clone();
        change(m, &mut next)?;
        if next.lines.is_empty() {
            next.discount = Default::default();
        }
        calculate(&next)?;
        Ok(next)
    })?;
    ui.model.update(|m| m.cart = cart);
    Ok(())
}

fn add(ui: Ui, record: &Value) -> UiResult {
    change_cart(ui, |m, cart| {
        let line = to_line(m, record)?;
        let reserved: i64 = cart
            .lines
            .iter()
            .filter(|l| l.item == line.item && l.source.is_none())
            .map(|l| l.quantity)
            .sum();
        if line.track && reserved >= number(&record["data"]["stock"]) {
            return Err("not_enough_stock".into());
        }
        if let Some(index) = cart.lines.iter().position(|l| {
            l.item == line.item
                && l.note.is_empty()
                && l.source.is_none()
                && l.price == line.price
                && l.discount.amount == 0
                && l.carried.is_none()
        }) {
            cart.lines[index].quantity += 1;
        } else {
            cart.lines.push(line);
        }
        Ok(())
    })
}

async fn scan(ui: Ui, key: &str, data: Value) -> UiResult {
    let mut filter = ui.model.with_untracked(|m| m.filter.clone());
    filter["offset"] = json!(0);
    let query = text(&data["query"]).trim();
    filter["query"] = json!(query);
    filter["kind"] = json!("item");
    filter["active"] = json!(true);
    filter["category"] = Value::Null;
    filter["limit"] = json!(36);
    let mut search = filter.clone();
    search["scan"] = json!(key != "live");
    let result = invoke("records", search).await?;
    if key == "live" && !bridge::current_search(query) {
        return Ok(());
    }
    let first = &result["rows"][0];
    if !query.is_empty()
        && key != "live"
        && (["barcode", "sku"]
            .iter()
            .any(|name| text(&first["data"][name]).eq_ignore_ascii_case(query))
            || array(&result["rows"]).len() == 1)
    {
        add(ui, first)?;
        if let Some(field) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("scan"))
        {
            let _ = js_sys::Reflect::set(&field, &"value".into(), &"".into());
        }
        if ui
            .model
            .with_untracked(|m| !text(&m.filter["query"]).is_empty())
        {
            ui.model.update(|m| m.filter["query"] = json!(""));
            crate::refresh(ui).await?;
        }
    } else {
        ui.model.update(|m| {
            m.filter = filter;
            m.data = result;
        });
    }
    if key == "live" {
        bridge::focus("#scan");
    } else {
        bridge::select_search();
    }
    Ok(())
}

pub async fn submit(ui: Ui, mode: &str, payments: Value) -> UiResult {
    let (cart, kitchen) = ui
        .model
        .with_untracked(|m| (m.cart.clone(), m.config["policy"]["kitchen"] == true));
    let bill = calculate(&cart)?;
    if cart.lines.is_empty() {
        return Err("empty_order".into());
    }
    let sale = invoke(
        "checkout",
        json!({"mode":mode,"expected_total":bill.totals.total,"cart":cart,"payments":payments}),
    )
    .await?;
    ui.model.update(|m| {
        new_cart(m);
        m.filter = json!({"limit":36});
    });
    if mode == "paid" {
        // Checkout has committed. Show its receipt immediately, then reload
        // inventory and availability when the cashier dismisses the receipt.
        ui.show(json!({"type":"receipt","sale":sale,"paid_now":true}));
        return Ok(());
    }
    ui.close();
    crate::refresh(ui).await?;
    if mode == "open" && kitchen {
        ui.show(json!({"type":"receipt","sale":sale,"kitchen":true}));
        crate::receipts::print_after_render(ui);
    } else {
        ui.notify(if mode == "held" {
            "order_held"
        } else {
            "order_sent"
        });
    }
    Ok(())
}

pub async fn process(ui: Ui, action: &str, key: &str, data: Value) -> UiResult {
    let index = key.parse::<usize>().unwrap_or(0);
    match action {
        "add_item" => {
            let record = ui
                .model
                .with_untracked(|m| m.items().iter().find(|r| r["id"] == index).cloned())
                .ok_or("missing")?;
            add(ui, &record)?;
            bridge::select_search();
        }
        "scan" => scan(ui, key, data).await?,
        "live_search" => scan(ui, "live", json!({"query":key})).await?,
        "category" => {
            ui.model
                .update(|m| m.filter = json!({"category":index,"limit":36}));
            crate::refresh(ui).await?;
        }
        "order_kind" | "sale_table" | "sale_currency" => {
            if action == "sale_currency" {
                if ui.model.with_untracked(|m| !m.cart.lines.is_empty()) {
                    ui.model.update(|_| {});
                    return Err("save_cart_first".into());
                }
                ui.model.update(|m| {
                    m.cart.currency = index as i64;
                    m.cart_currency = m.find(index as i64)["data"].clone();
                });
            } else {
                ui.model.update(|m| {
                    if action == "order_kind" {
                        m.cart.order_type = index as i64;
                        m.cart.table_id = None;
                    } else {
                        m.cart.table_id = (index > 0).then_some(index as i64);
                    }
                });
            }
        }
        "plus" | "minus" => change_cart(ui, |m, cart| {
            let line = cart.lines.get_mut(index).ok_or("invalid")?;
            if line.carried.is_some() {
                return Err("carried_line".into());
            }
            if action == "plus" {
                line.quantity += 1;
            } else if line.source.is_some() && m.saved_status == "open" {
                return Err("sent_line".into());
            } else if line.quantity == 1 {
                cart.lines.remove(index);
            } else {
                line.quantity -= 1;
            }
            Ok(())
        })?,
        "line_edit" | "customer" | "order_discount" | "clear_cart" | "shortcuts" => {
            ui.show(json!({"type":action,"index":index}))
        }
        "clear_confirm" => {
            ui.model.update(new_cart);
            ui.close();
        }
        "line_save" | "customer_save" | "discount_save" => {
            let index = ui.modal.with_untracked(|d| number(&d["index"]) as usize);
            change_cart(ui, |m, cart| {
                match action {
                    "line_save" => {
                        let line = cart.lines.get_mut(index).ok_or("invalid")?;
                        if line.carried.is_none() {
                            line.quantity = number(&data["quantity"]);
                            if m.can("prices") {
                                line.price = parse(&data["price"], decimals(m))?;
                            }
                            if m.can("discounts") {
                                line.discount = discount(m, &data)?;
                            }
                        }
                        line.note = text(&data["note"]).to_owned();
                    }
                    "customer_save" => cart.customer = text(&data["customer"]).to_owned(),
                    _ => cart.discount = discount(m, &data)?,
                }
                Ok(())
            })?;
            ui.close();
        }
        "table_sale" | "resume" => {
            if ui.model.with_untracked(|m| !m.cart.lines.is_empty()) {
                return Err("save_cart_first".into());
            }
            let prior: Option<Sale> = if action == "resume" {
                Some(
                    serde_json::from_value(invoke("sale", json!({"id":index})).await?)
                        .map_err(|_| "invalid")?,
                )
            } else {
                None
            };
            let dine = ui.model.with_untracked(|m| {
                m.records("order_type")
                    .find(|r| r["data"]["service"] == "dine_in" && r["data"]["active"] == true)
                    .map(|r| number(&r["id"]))
            });
            if prior.is_none() && dine.is_none() {
                return Err("order_type_invalid".into());
            }
            ui.close();
            ui.model.update(|m| {
                m.page = "pos".into();
                m.filter = json!({"limit":36});
                if let Some(prior) = prior {
                    m.cart = prior.cart;
                    m.cart_currency = json!(prior.currency);
                    m.saved_status = prior.status;
                } else {
                    new_cart(m);
                    m.cart.order_type = dine.unwrap_or_default();
                    m.cart.table_id = Some(index as i64);
                }
            });
            crate::refresh(ui).await?;
        }
        "send_order" if ui.model.with_untracked(Model::retail) => return Ok(()),
        "hold" | "send_order" => {
            submit(
                ui,
                if action == "hold" { "held" } else { "open" },
                json!([]),
            )
            .await?
        }
        _ => payment::process(ui, action, key, data).await?,
    }
    Ok(())
}
