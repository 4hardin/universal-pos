mod common;
use base64::{Engine, engine::general_purpose::STANDARD};
use common::start;
use serde_json::json;

#[tokio::test]
async fn validated_photos_catalog_and_currency_change() {
    let (_root, db) = start().await;
    let image = STANDARD.encode(include_bytes!("../../ui/public/mark.png"));
    let key = db
        .request("upload", json!({"kind":"item","content":image}))
        .await
        .unwrap();
    assert!(
        db.request(
            "upload",
            json!({"kind":"item","content":STANDARD.encode(b"fake jpeg")})
        )
        .await
        .is_err()
    );
    assert!(
        db.request("images", json!({"keys":["../config"]}))
            .await
            .is_err()
    );
    let thumb = db.request("images", json!({"keys":[key]})).await.unwrap();
    assert!(
        thumb[key.as_str().unwrap()]
            .as_str()
            .unwrap()
            .starts_with("data:image/jpeg;base64,")
    );
    let item = db
        .request(
            "record_save",
            json!({"kind":"item","data":{"name":{"ar":"قهوة","en":"Coffee"},
        "sku":"CF1","photos":[key],"stock":10,"track":true,"prices":{"IQD":5000}}}),
        )
        .await
        .unwrap();
    let result = db
        .request("records", json!({"kind":"item","query":"قهو"}))
        .await
        .unwrap();
    assert_eq!(result["rows"][0]["id"], item["id"]);
    assert_eq!(item["data"]["active"], true);
    db.request("record_save", item.clone()).await.unwrap();
    assert_eq!(
        db.request("record_save", item)
            .await
            .unwrap_err()
            .to_string(),
        "conflict"
    );
    let eur = db
        .request(
            "record_save",
            json!({"kind":"currency","data":{"name":{"en":"Euro"},"code":"EUR","symbol":"€",
        "decimals":2,"rate":700,"position":"after","active":true}}),
        )
        .await
        .unwrap();
    db.request("settings_save", json!({"key":"base","value":eur["id"]}))
        .await
        .unwrap();
    let result = db
        .request("records", json!({"kind":"item","query":"cf1"}))
        .await
        .unwrap();
    assert_eq!(result["rows"][0]["data"]["prices"]["EUR"], 350);
    let history = db.request("rates", json!({"id":eur["id"]})).await.unwrap();
    assert_eq!(history[0]["rate"], 1_000_000);
    assert_eq!(history[1]["rate"], 700);
}
