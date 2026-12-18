use super::*;
use pos_shared::Tender;

fn groups(m: &Model, d: &Value, bill: &Bill) -> Vec<(String, i64)> {
    match text(&d["split"]) {
        "equal" => pos_core::equal_shares(bill.totals.total, number(&d["count"]).clamp(2, 100))
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(i, n)| (format!("{} {}", m.t("share"), m.locale.digits(i + 1)), n))
            .collect(),
        "items" => bill
            .lines
            .iter()
            .zip(&m.cart.lines)
            .map(|(t, line)| (line_name(m, line), t.total))
            .collect(),
        _ => vec![(m.t("total"), bill.totals.total)],
    }
}

fn current(m: &Model, d: &Value, bill: &Bill) -> (String, i64) {
    let paid: i64 = array(&d["payments"])
        .iter()
        .map(|p| number(&p["amount"]))
        .sum();
    let mut cumulative = 0;
    for (label, value) in groups(m, d, bill) {
        cumulative += value;
        if cumulative > paid {
            return (label, cumulative - paid);
        }
    }
    (m.t("total"), 0)
}

pub(super) fn view(m: &Model, d: &Value) -> Markup {
    let bill = calculate(&m.cart).unwrap_or_default();
    let all = groups(m, d, &bill);
    let (label, due) = current(m, d, &bill);
    let paid = array(&d["payments"]);
    let remaining = bill.totals.total - paid.iter().map(|p| number(&p["amount"])).sum::<i64>();
    let methods = enabled_options(m, "method");
    html! {div class="stack"{
        (heading(m,&m.t("payment")))
        div class="payment-total"{span{(m.t("amount_due"))}strong{(money(m,remaining))}}
        @if paid.is_empty(){
            div class="tabs"{
                @for (name,label) in [("all","single_bill"),("equal","equal"),("items","by_item")]{
                    (action("split_bill",name,&m.t(label),"",if d["split"]==name{"active"}else{""}))
                }
            }
            @if d["split"]=="equal"{
                (select("share_count",&m.t("shares"),&scalar(&d["count"]),&(2..=100).map(|n|(n.to_string(),m.locale.digits(n))).collect::<Vec<_>>(),true))
            }
        }
        @if all.len()>1{
            div class="payment-shares"{
                @for (name,value) in &all{span class="badge"{(name)" · "(money(m,*value))}}
            }
        }
        @if !paid.is_empty(){
            div{
                @for p in paid{
                    div class="list-row"{span{(m.label(&p["method"]))" · "(text(&p["share"]))}bdi{(money(m,number(&p["amount"])))}}
                }
                (action("undo_payment","",&m.t("undo"),"rotate-ccw","ghost"))
            }
        }
        @if methods.is_empty(){p class="error"{(m.t("no_method"))}}
        @else{
            form data-form="record_payment" class="stack"{
                div class="list-row"{strong{(label)}strong{(money(m,due))}}
                div class="grid"{
                    (select("method",&m.t("method"),text(&d["method"]),&methods,true))
                    (amount_field("tendered",&m.t("tendered"),&json!(due),decimals(m),true))
                }
                div class="change-preview"{span{(m.t("change"))}strong{(money(m,0))}}
                div class="form-actions"{
                    (action("close","",&m.t("cancel"),"","ghost"))
                    (crate::controls::submit(&m.t(if remaining>due{"next_share"}else{"complete_payment"}),"check"))
                }
                small{(m.t("partial_tip"))}
            }
        }
    }}
}

pub fn preview(ui: Ui, raw: &str) {
    ui.model.with_untracked(|m| {
        ui.modal.with_untracked(|d| {
            let bill = calculate(&m.cart).unwrap_or_default();
            let (_, due) = current(m, d, &bill);
            let amount = pos_core::parse_amount(raw, decimals(m))
                .filter(|v| (0..=9_000_000_000_000_000).contains(v))
                .unwrap_or_default();
            bridge::preview(
                &m.t(if amount < due { "remaining" } else { "change" }),
                &money(m, (amount - due).abs()),
            );
        })
    });
}

pub(super) async fn process(ui: Ui, action: &str, key: &str, fields: Value) -> UiResult {
    match action {
        "pay" => {
            ui.model.with_untracked(|m| -> UiResult {
                if m.cart.lines.is_empty() {
                    return Err("empty_order".into());
                }
                if m.find(m.cart.order_type)["data"]["service"] == "dine_in"
                    && m.cart.table_id.is_none()
                {
                    return Err("table_required".into());
                }
                Ok(())
            })?;
            ui.show(json!({"type":"payment","split":"all","count":2,"payments":[]}));
        }
        "split_bill" => ui.modal.update(|d| d["split"] = json!(key)),
        "share_count" => ui
            .modal
            .update(|d| d["count"] = json!(key.parse::<i64>().unwrap_or(2))),
        "undo_payment" => ui.modal.update(|d| {
            if let Some(list) = d["payments"].as_array_mut() {
                list.pop();
            }
        }),
        "record_payment" => {
            let mut modal = ui.modal.get_untracked();
            let (tender, done) =
                ui.model
                    .with_untracked(|m| -> Result<(Tender, bool), String> {
                        let bill = calculate(&m.cart)?;
                        let (label, due) = current(m, &modal, &bill);
                        let method = number(&fields["method"]);
                        let received = parse(&fields["tendered"], decimals(m))?;
                        if received < 0
                            || (received == 0 && due > 0)
                            || (received > due && m.find(method)["data"]["cash"] != true)
                        {
                            return Err("payment_invalid".into());
                        }
                        let amount = due.min(received);
                        let paid = amount
                            + array(&modal["payments"])
                                .iter()
                                .map(|p| number(&p["amount"]))
                                .sum::<i64>();
                        Ok((
                            Tender {
                                amount,
                                tendered: received,
                                method,
                                share: label,
                            },
                            paid == bill.totals.total,
                        ))
                    })?;
            let list = modal["payments"].as_array_mut().ok_or("invalid")?;
            if list.len() >= 100 {
                return Err("payment_invalid".into());
            }
            list.push(json!(tender));
            if done {
                submit(ui, "paid", modal["payments"].take()).await?;
            } else {
                modal["method"] = fields["method"].clone();
                ui.modal.set(modal);
            }
        }
        _ => return Err("invalid".into()),
    }
    Ok(())
}
