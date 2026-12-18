mod common;
use serde_json::json;
#[tokio::test]
async fn attendance_corrections_and_payroll_are_audited() {
    let (_root, db) = common::start().await;
    let employee = db
        .request(
            "record_save",
            json!({"kind":"employee","data":{"name":{"en":"Rana"},"role":"Lead",
        "hire_date":"2025-01-01","custom":{"team":"Front"}}}),
        )
        .await
        .unwrap();
    let staff = &employee["id"];
    db.request(
        "salary",
        json!({"employee":staff,"effective":"2025-01-01","frequency":"hourly","amount":600}),
    )
    .await
    .unwrap();
    for day in ["2025-02-01", "2025-02-02"] {
        db.request(
            "shift",
            json!({"employee":staff,"day":day,"start":"08:00","finish":"16:00"}),
        )
        .await
        .unwrap();
    }
    let mut correction = json!({"employee":staff,"clock_in":"2025-02-01T08:05","clock_out":"2025-02-01T17:05","reason":""});
    assert!(db.request("correction", correction.clone()).await.is_err());
    correction["reason"] = json!("Time clock unavailable");
    db.request("correction", correction.clone()).await.unwrap();
    assert_eq!(
        db.request("correction", correction)
            .await
            .unwrap_err()
            .to_string(),
        "overlap"
    );
    db.request("reward",json!({"employee":staff,"day":"2025-02-01","kind":"commission","reason":"Sales","amount":300})).await.unwrap();
    db.request("reward",json!({"employee":staff,"day":"2025-02-01","kind":"deduction","reason":"Advance","amount":500})).await.unwrap();
    let range = json!({"from":"2025-02-01","to":"2025-02-28"});
    let report = db.request("payroll", range.clone()).await.unwrap();
    let pay = &report["rows"][0]["pay"];
    assert_eq!(pay["gross"], 6000);
    assert_eq!(pay["net"], 5500);
    assert_eq!(pay["late"], 5);
    assert_eq!(pay["overtime_minutes"], 60);
    assert_eq!(pay["absences"], 1);
    let audit = db.request("audit", json!({})).await.unwrap();
    assert!(audit.to_string().contains("Time clock unavailable"));
    let shifts = db.request("attendance", range).await.unwrap();
    assert_eq!(shifts["rows"].as_array().unwrap().len(), 2);
}
