use crate::{
    UiResult,
    bridge::{self, invoke},
    controls::*,
    model::*,
};
use leptos::prelude::*;
use maud::{Markup, html};
use serde_json::{Value, json};

pub fn dates(filter: &Value) -> (String, String) {
    let today = bridge::today();
    let start = format!("{}-01", &today[..7]);
    (
        filter["from"].as_str().unwrap_or(&start).into(),
        filter["to"].as_str().unwrap_or(&today).into(),
    )
}

pub async fn load(page: &str, filter: &Value) -> Result<Value, String> {
    let (from, to) = dates(filter);
    let mut args = filter.clone();
    args["from"] = json!(from);
    args["to"] = json!(to);
    args["employee"] = optional_id(&filter["employee"]);
    let mut result = if page == "payroll" {
        // Keep the requested page on screen, but aggregate all matching employees.
        let mut visible = invoke("payroll", args.clone()).await?;
        if visible["more"] == true || number(&args["offset"]) > 0 {
            let current = number(&args["offset"]);
            let step = args["limit"].as_i64().unwrap_or(50);
            let mut offset = 0;
            let mut total = pos_shared::Pay::default();
            loop {
                let other;
                let part = if offset == current {
                    &visible
                } else {
                    args["offset"] = json!(offset);
                    other = invoke("payroll", args.clone()).await?;
                    &other
                };
                let subtotal =
                    serde_json::from_value(part["totals"].clone()).map_err(|_| "invalid")?;
                total = pos_core::total_pay([total, subtotal])?;
                if part["more"] != true {
                    break;
                }
                offset += step;
            }
            visible["totals"] = json!(total);
        }
        visible
    } else if page == "employees" {
        args["kind"] = json!("employee");
        invoke("records", args).await?
    } else {
        invoke(page, args).await?
    };
    let mut staff = Vec::new();
    loop {
        let mut batch = invoke("staff", json!({"limit":200,"offset":staff.len()})).await?;
        let entries = batch.as_array_mut().ok_or("invalid")?;
        let more = entries.len() == 200;
        staff.append(entries);
        if !more {
            break;
        }
    }
    result["staff"] = Value::Array(staff);
    Ok(result)
}

pub fn fields(m: &Model, r: &Value) -> Markup {
    let d = &r["data"];
    html! {
        div class="grid"{
            (field(m,"role","job_title","text",&d["role"],true))
            (field(m,"contact","contact","text",&d["contact"],false))
            (field(m,"hire_date","hire_date","date",&json!(d["hire_date"].as_str().unwrap_or(&bridge::today())),true))
            (field(m,"end_date","end_date","date",&d["end_date"],false))
        }
        (uploader(m,"employee","photo",&d["photo"]))
        h3{(m.t("custom_fields"))}
        @if let Some(values)=d["custom"].as_object(){
            @for (i,(name,value)) in values.iter().enumerate(){
                div class="grid"{
                    (field(m,&format!("key_{i}"),"key","text",&json!(name),false))
                    (field(m,&format!("value_{i}"),"value","text",value,false))
                }
            }
        }
        div class="grid"{
            (field(m,"key_new","key","text",&Value::Null,false))
            (field(m,"value_new","value","text",&Value::Null,false))
        }
    }
}

pub fn employee(f: &Value) -> Value {
    let mut custom = json!({});
    if let Some(map) = f.as_object() {
        for (name, key) in map {
            if let Some(index) = name.strip_prefix("key_")
                && !text(key).trim().is_empty()
            {
                custom[text(key).trim()] = f[format!("value_{index}")].clone();
            }
        }
    }
    json!({"role":f["role"],"contact":f["contact"],"hire_date":f["hire_date"],"end_date":f["end_date"],
        "photo":text(&crate::catalog::photos(f)[0]),"custom":custom})
}

fn staff_options(m: &Model, blank: bool) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    if blank {
        entries.push(("".into(), m.t("staff_filter")));
    }
    entries.extend(
        array(&m.data["staff"])
            .iter()
            .map(|r| (scalar(&r["id"]), m.name(&r["name"]))),
    );
    entries
}

fn person(m: &Model, id: i64) -> &Value {
    array(&m.data["staff"])
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or(&Value::Null)
}

fn employees(m: &Model) -> Markup {
    html! {div class="page-stack"{
        div class="toolbar"{
            form data-form="search" class="search-row"{
                div class="input-wrap leading"{(icon("search"))input type="search" name="query" placeholder=(m.t("search")) value=(text(&m.filter["query"]));}
                (submit(&m.t("search"),""))
            }
            (action("new_record","employee",&m.t("add_employee"),"user-plus","primary"))
        }
        div class="card list-card"{
            @if m.items().is_empty(){(empty(&m.t("no_staff"),"","users-round",html!{}))}
            @for r in m.items(){
                @let id=number(&r["id"]);
                @let d=&r["data"];
                @let clocked=!person(m,id)["clock_in"].is_null();
                div class="list-row employee-row"{
                    div class="inline"{
                        (thumb(&d["photo"],"user-round"))
                        div{strong dir="auto"{(m.name(&d["name"]))}small dir="auto"{(text(&d["role"]))" · "(text(&d["contact"]))}}
                    }
                    div class="tools"{
                        @if d["active"]==true{
                            (action("clock",id,&m.t(if clocked{"clock_out"}else{"clock_in"}),"clock",if clocked{"chip chosen"}else{"ghost"}))
                            (action("new_shift",id,&m.t("new_shift"),"calendar-days","ghost icon-only"))
                        }@else{(badge(m,false))}
                        @if m.can("payroll"){(action("compensation",id,&m.t("compensation"),"wallet","ghost icon-only"))}
                        (action("edit_record",id,&m.t("edit"),"pencil","ghost icon-only"))
                    }
                }
            }
            (pager(m,m.data["more"]==true))
        }
    }}
}

pub fn hours(m: &Model, minutes: &Value) -> String {
    let value = number(minutes);
    m.locale.digits(format!("{}:{:02}", value / 60, value % 60))
}

fn attendance(m: &Model) -> Markup {
    html! {div class="card list-card"{
        div class="toolbar"{
            h2{(m.t("shifts"))}
            div class="tools"{
                (action("correct","",&m.t("correction"),"pencil","ghost"))
                (action("new_shift","",&m.t("new_shift"),"calendar","primary"))
            }
        }
        @if m.items().is_empty(){(empty(&m.t("no_records"),"","calendar-days",html!{}))}
        @else{
            div class="scroll-table"{table{
                thead{tr{@for key in ["employee","date","scheduled","actual","worked","late","overtime_minutes"]{th{(m.t(key))}}}}
                tbody{
                    @for r in m.items(){
                        @let day=&r["day"];
                        tr{
                            td dir="auto"{(m.name(&r["name"]))}
                            td{(m.locale.date(text(&day["date"])))}
                            td{@if !r["shift"].is_null(){bdi dir="ltr"{(clock_time(m,&r["shift"][0]))" – "(clock_time(m,&r["shift"][1]))}}@else{"–"}}
                            td{
                                @if day["absent"]==true{span class="badge warn"{(m.t("absent"))}}
                                @for interval in array(&r["clocks"]){
                                    button type="button" class="link-btn" data-act="correct" data-key=(number(&interval["id"])){
                                        bdi dir="ltr"{(clock_time(m,&interval["clock_in"]))" – "(clock_time(m,&interval["clock_out"]))}
                                        (icon("pencil"))
                                    }br;
                                }
                            }
                            td{(hours(m,&day["minutes"]))}
                            td{(m.locale.digits(number(&day["late"])))}
                            td{(m.locale.digits(number(&r["overtime"])))}
                        }
                    }
                }
            }}
        }
        (pager(m,m.data["more"]==true))
    }}
}

fn clock_time(m: &Model, time: &Value) -> String {
    if time.is_null() {
        return m.t("clocked_in");
    }
    m.locale
        .digits(&bridge::local_time(number(time) as f64)[11..])
}

fn payroll_rows(m: &Model, rows: &[Value], print: bool) -> Markup {
    html! {
                            @for r in rows{
                                @let pay=&r["pay"];
                                tr{
                                    td{strong dir="auto"{(m.name(&r["name"]))}small{(m.t(r["salary"]["frequency"].as_str().unwrap_or("no_salary")))}}
                                    td{(hours(m,&pay["minutes"]))}
                                    @for key in ["regular","overtime","bonus","commission","deduction","gross","net"]{
                                        td class="num"{(m.money(number(&pay[key])))}
                                    }
                                    @if !print{td class="no-print"{div class="tools"{
                                        (action("pay_details",number(&r["employee"]),&m.t("pay_details"),"eye","ghost icon-only"))
                                        (action("compensation",number(&r["employee"]),&m.t("compensation"),"wallet","ghost icon-only"))
                                    }}}
                                }
                            }
    }
}

/// Request each page under the current session and retain only escaped table rows.
pub async fn print_rows(ui: Ui, mut args: Value) -> Result<String, String> {
    let mut output = String::new();
    args["limit"] = json!(100);
    let mut offset = 0;
    loop {
        args["offset"] = json!(offset);
        let part = invoke("payroll", args.clone()).await?;
        ui.model.with_untracked(|m| {
            output.push_str(&payroll_rows(m, array(&part["rows"]), true).into_string())
        });
        if part["more"] != true {
            break;
        }
        offset += 100;
    }
    Ok(output)
}

fn payroll(m: &Model) -> Markup {
    let totals = &m.data["totals"];
    html! {div class="page-stack"{
        div class="toolbar"{
            small{(m.t("payroll_hint"))}
            (exports(m,"payroll"))
        }
        div class="printable page-stack"{
            div class="print-heading"{h2{(m.t("payroll"))" · "(text(&m.boot["business"]))}
                p{(m.locale.date(text(&m.data["from"])))" – "(m.locale.date(text(&m.data["to"])))}}
            div class="stat-grid"{
                @for (name,glyph) in [("regular","wallet"),("overtime","clock"),("gross","coins"),("net","banknote")]{
                    div class="card stat"{
                        div class="inline"{(icon(glyph))small{(m.t(name))}}
                        strong{(m.money(number(&totals[name])))}
                    }
                }
            }
            div class="card list-card"{
                @if m.items().is_empty(){(empty(&m.t("no_records"),"","wallet",html!{}))}
                @else{
                    div class="scroll-table"{table{
                        thead{tr{
                            @for key in ["employee","worked","regular","overtime","bonus","commission","deduction","gross","net"]{th{(m.t(key))}}
                            th class="no-print"{(m.t("actions"))}
                        }}
                        tbody{
                            (payroll_rows(m,m.items(),false))
                        }
                    }}
                }
                (pager(m,m.data["more"]==true))
            }
        }
    }}
}

pub fn exports(m: &Model, kind: &str) -> Markup {
    html! {div class="tools"{
        @if m.filter["file"].is_string(){(action("show_exports",kind,&m.t("open_folder"),"folder-open","ghost"))}
        (action("csv",kind,&m.t("csv"),"download","soft"))
        (action("pdf",kind,&m.t("pdf"),"file-down","soft"))
        (action("print",kind,&m.t("print"),"printer","soft icon-only"))
    }}
}

pub fn view(m: &Model) -> Markup {
    if m.page == "employees" {
        return employees(m);
    }
    let (from, to) = dates(&m.filter);
    html! {div class="page-stack"{
        form class="toolbar filter-row" data-form="search"{
            (field(m,"from","from","date",&json!(from),true))
            (field(m,"to","to","date",&json!(to),true))
            (select("employee",&m.t("employee"),&scalar(&m.filter["employee"]),&staff_options(m,true),false))
            (submit(&m.t("filter"),"filter"))
        }
        @if m.page=="payroll"{(payroll(m))}@else{(attendance(m))}
    }}
}
fn datetime(value: &Value) -> Value {
    if value.is_null() {
        Value::Null
    } else {
        json!(bridge::local_time(number(value) as f64).replace(' ', "T"))
    }
}

pub fn dialog(m: &Model, d: &Value) -> Markup {
    let mode = text(&d["type"]);
    let emp = number(&d["employee"]);
    let staff = person(m, emp);
    let today = json!(bridge::today());
    let select_employee = || {
        select(
            "employee",
            &m.t("employee"),
            &emp.to_string(),
            &staff_options(m, false),
            true,
        )
    };
    html! {
        @match mode{
            "new_shift"=>{form class="stack" data-form="shift"{
                (heading(m,&m.t("new_shift")))(select_employee())
                (field(m,"day","date","date",&today,true))
                div class="grid"{
                    (field(m,"start","start","time",&Value::Null,true))
                    (field(m,"finish","finish_time","time",&Value::Null,true))
                }
                (footer(m))
            }}
            "correct"=>{form class="stack" data-form="correction"{
                (heading(m,&m.t("correction")))
                @if emp>0{strong{(m.name(&staff["name"]))}input type="hidden" name="employee" value=(emp);}
                @else{(select_employee())}
                div class="grid"{
                    (field(m,"clock_in","clock_in","datetime-local",&datetime(&d["clock"]["clock_in"]),true))
                    (field(m,"clock_out","clock_out","datetime-local",&datetime(&d["clock"]["clock_out"]),true))
                }
                (field(m,"reason","reason","text",&Value::Null,true))
                small{(m.t("entry_reason"))}
                (footer(m))
            }}
            "pay_details"=>{
                @let row=&d["row"];
                (heading(m,&m.name(&row["name"])))
                @for key in ["days","late","absences","overtime_minutes","regular","overtime","bonus","commission","deduction","gross","net"]{
                    div class="list-row"{
                        span{(m.t(key))}
                        strong{@if matches!(key,"days"|"late"|"absences"|"overtime_minutes"){(m.locale.digits(number(&row["pay"][key])))}
                            @else{(m.money(number(&row["pay"][key])))}}
                    }
                }
            }
            "compensation"=>{
                @let mode=d["tab"].as_str().unwrap_or("salary");
                div class="stack"{
                    (heading(m,&m.name(&staff["name"])))
                    div class="tabs"{
                        @for key in ["salary","reward"]{(action("pay_tab",key,&m.t(key),"",if key==mode{"active"}else{""}))}
                    }
                    @if mode=="salary"{
                        form class="stack" data-form="salary"{
                            (field(m,"effective","effective","date",&today,true))
                            div class="grid"{
                                (amount_field("amount",&m.t("salary"),&Value::Null,m.decimals(),true))
                                (choices(m,"frequency","frequency",&Value::Null,&["monthly","hourly","daily"]))
                            }
                            (submit(&m.t("save"),"check"))
                        }
                        h3{(m.t("salaries"))}
                        @for s in array(&d["history"]["salaries"]){
                            div class="list-row"{span{(m.locale.date(text(&s["effective"])))}span{(m.t(text(&s["frequency"])))}strong{(m.money(number(&s["amount"])))}}
                        }
                    }@else{
                        form class="stack" data-form="reward"{
                            (field(m,"day","date","date",&today,true))
                            div class="grid"{
                                (choices(m,"kind","mode",&Value::Null,&["bonus","commission","deduction","note"]))
                                (amount_field("amount",&m.t("amount"),&Value::Null,m.decimals(),false))
                            }
                            (field(m,"reason","reason","text",&Value::Null,true))
                            (submit(&m.t("save"),"check"))
                        }
                        h3{(m.t("rewards"))}
                        @for r in array(&d["history"]["rewards"]){
                            div class="list-row"{div{strong{(m.t(text(&r["kind"])))}small{(m.locale.date(text(&r["day"])))" · "(text(&r["reason"]))}}strong{(m.money(number(&r["amount"])))}}
                        }
                    }
                }
            }
            _=>{}
        }
    }
}

pub async fn process(ui: Ui, action: &str, key: &str, mut data: Value) -> UiResult {
    let id = key.parse::<i64>().unwrap_or_default();
    match action {
        "new_shift" => ui.show(json!({"type":"new_shift","employee":id})),
        "clock" => {
            invoke("clock", json!({"employee":id})).await?;
            crate::refresh(ui).await?;
            ui.notify("clock_saved");
        }
        "correct" => {
            let mut dialog = json!({"type":"correct"});
            ui.model.with_untracked(|m| {
                for r in m.items() {
                    if let Some(clock) = array(&r["clocks"]).iter().find(|v| v["id"] == id) {
                        dialog["employee"] = r["employee"].clone();
                        dialog["clock"] = clock.clone();
                    }
                }
            });
            ui.show(dialog);
        }
        "pay_details" => {
            let row = ui
                .model
                .with_untracked(|m| m.items().iter().find(|v| v["employee"] == id).cloned());
            ui.show(json!({"type":"pay_details","row":row}));
        }
        "compensation" => {
            let history = invoke("employee_history", json!({"employee":id})).await?;
            ui.show(json!({"type":"compensation","employee":id,"history":history}));
        }
        "pay_tab" => ui.modal.update(|d| d["tab"] = json!(key)),
        "shift" | "correction" | "salary" | "reward" => {
            if matches!(action, "salary" | "reward") {
                data["employee"] = ui.modal.with_untracked(|d| d["employee"].clone());
                data["amount"] = json!(parse(
                    &data["amount"],
                    ui.model.with_untracked(Model::decimals)
                )?);
            } else {
                data["employee"] = json!(number(&data["employee"]));
                data["id"] = ui.modal.with_untracked(|d| d["clock"]["id"].clone());
            }
            invoke(action, data.clone()).await?;
            if matches!(action, "salary" | "reward") {
                let history =
                    invoke("employee_history", json!({"employee":data["employee"]})).await?;
                ui.modal.update(|d| d["history"] = history);
            } else {
                ui.close();
            }
            crate::refresh(ui).await?;
            ui.notify("saved");
        }
        _ => return Err("invalid".into()),
    }
    Ok(())
}
