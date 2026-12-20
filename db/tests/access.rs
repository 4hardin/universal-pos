mod common;
use common::*;
use serde_json::json;

#[tokio::test]
async fn session_and_roles_are_enforced_in_the_native_service() {
    let (dir, db) = start().await;
    assert!(pos_db::Register::open(dir.path()).await.is_err());
    assert!(db.request("setup", first_run()).await.is_err());
    let access = db.request("access", json!({})).await.unwrap();
    assert!(!access.to_string().contains("hash"));
    let role = db
        .request(
            "role_save",
            json!({"name":"Counter","permissions":["sell"]}),
        )
        .await
        .unwrap();
    let user = db
        .request(
            "user_save",
            json!({"display_name":"Cashier","role_id":role["id"],
        "language":"ar","theme":"dark","pin":"0438","enabled":true,"limits":{"refund":500}}),
        )
        .await
        .unwrap();
    assert_eq!(user["limits"]["refund"], 500);
    let locked = db.request("lock", json!({})).await.unwrap();
    assert_eq!(locked["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(locked["accounts"][0]["display_name"], "Amina");
    assert!(
        db.request("unlock", json!({"user_id":user["id"],"secret":"0438"}))
            .await
            .is_err()
    );
    assert_eq!(
        db.request("access", json!({}))
            .await
            .unwrap_err()
            .to_string(),
        "locked"
    );
    db.request("unlock", json!({"secret":"5291"}))
        .await
        .unwrap();
    let log = db.request("audit", json!({})).await.unwrap();
    for row in log.as_array().unwrap() {
        for secret in ["5291", "0438", "argon2", "pin_hash"] {
            assert!(!row["new"].as_str().unwrap_or_default().contains(secret));
        }
    }
    db.request("logout", json!({})).await.unwrap();
    assert!(db.request("access", json!({})).await.is_err());
    let session = db
        .request("login", json!({"user_id":user["id"],"secret":"0438"}))
        .await
        .unwrap();
    assert_eq!(session["language"], "ar");
    for action in ["role_save", "user_save", "access", "audit"] {
        assert_eq!(
            db.request(action, json!({})).await.unwrap_err().to_string(),
            "denied"
        );
    }
}

#[tokio::test]
async fn failed_login_counts_commit_even_when_authentication_fails() {
    let (_dir, db) = start().await;
    db.request("logout", json!({})).await.unwrap();
    for _ in 0..5 {
        assert!(
            db.request("login", json!({"user_id":1,"secret":"5123"}))
                .await
                .is_err()
        );
    }
    assert_eq!(
        db.request("login", json!({"user_id":1,"secret":"5291"}))
            .await
            .unwrap_err()
            .to_string(),
        "account_locked"
    );
    let hash: String = sqlx::query_scalar("SELECT pin_hash FROM users")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(hash.starts_with("$argon2id$"));
}

#[tokio::test]
async fn delegated_user_management_cannot_remove_financial_limits_or_reset_superiors() {
    let (_dir, db) = start().await;
    let role = db
        .request(
            "role_save",
            json!({"name":"Desk lead","permissions":["sell","users","discounts"]}),
        )
        .await
        .unwrap();
    let limits = json!({"discount_bps":1000,"daily_cash":10000,"daily_voids":2,"refund":500});
    let lead = json!({"role_id":role["id"],"language":"en","theme":"system","display_name":"Lead",
        "enabled":true,"pin":"0374","limits":limits});
    let lead = db.request("user_save", lead).await.unwrap();
    let mut user = json!({"role_id":role["id"],"language":"en","theme":"system","display_name":"Other",
        "enabled":true,"pin":"3679"});
    let existing = db.request("user_save", user.clone()).await.unwrap();
    db.request("logout", json!({})).await.unwrap();
    db.request("login", json!({"user_id":lead["id"],"secret":"0374"}))
        .await
        .unwrap();
    user["display_name"] = json!("Junior");
    assert_eq!(
        db.request("user_save", user.clone())
            .await
            .unwrap_err()
            .to_string(),
        "limit_delegation"
    );
    user["limits"] = limits;
    user["id"] = existing["id"].clone();
    assert_eq!(
        db.request("user_save", user.clone())
            .await
            .unwrap_err()
            .to_string(),
        "limit_delegation"
    );
    user["id"] = json!(0);
    user["limits"]["daily_cash"] = json!(10001);
    assert!(db.request("user_save", user.clone()).await.is_err());
    user["limits"]["daily_cash"] = json!(9000);
    db.request("user_save", user).await.unwrap();
}

#[tokio::test]
async fn only_enabled_profiles_and_their_thumbnails_are_public() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (_dir, db) = start().await;
    let image = STANDARD.encode(include_bytes!("../../ui/public/mark.png"));
    let photo = db
        .request("upload", json!({"kind":"user","content":image}))
        .await
        .unwrap();
    let item = db
        .request("upload", json!({"kind":"item","content":image}))
        .await
        .unwrap();
    let mut staff = json!({"display_name":"Sam","role_id":3,"language":"ar","theme":"system","enabled":true,"photo":photo});
    for invalid in [
        json!(null),
        json!(""),
        json!("123"),
        json!("12a4"),
        json!("12345"),
        json!(1234),
    ] {
        staff["pin"] = invalid;
        assert!(db.request("user_save", staff.clone()).await.is_err());
    }
    staff["pin"] = json!("٠١٢٣");
    let user = db.request("user_save", staff.clone()).await.unwrap();
    staff["id"] = user["id"].clone();
    staff["pin"] = json!(null);
    staff["display_name"] = json!("Samira");
    db.request("user_save", staff.clone()).await.unwrap();
    let disabled = db.request("user_save",json!({"display_name":"Disabled","role_id":3,"language":"en","theme":"system","enabled":false,"pin":"3210"})).await.unwrap();
    let boot = db.request("logout", json!({})).await.unwrap();
    let accounts = boot["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), 2);
    assert_eq!(
        accounts[1],
        json!({"id":user["id"],"display_name":"Samira","photo":photo,"has_password":false,"has_pin":true})
    );
    assert!(
        db.request("images", json!({"keys":[photo],"full":true}))
            .await
            .is_err()
    );
    assert!(db.request("images", json!({"keys":[item]})).await.is_err());
    let thumbs = db.request("images", json!({"keys":[photo]})).await.unwrap();
    assert!(thumbs[photo.as_str().unwrap()].is_string());
    assert!(
        db.request("login", json!({"user_id":disabled["id"],"secret":"3210"}))
            .await
            .is_err()
    );
    let session = db
        .request("login", json!({"user_id":user["id"],"secret":"0123"}))
        .await
        .unwrap();
    assert_eq!(session["user"]["display_name"], "Samira");
    assert!(session["user"].get("username").is_none());
    db.request("lock", json!({})).await.unwrap();
    db.request("unlock", json!({"secret":"۰۱۲۳"}))
        .await
        .unwrap();
}

#[tokio::test]
async fn legacy_credentials_work_until_a_pin_is_set() {
    use argon2::{Argon2, PasswordHasher, password_hash::SaltString};
    let (_dir, db) = start().await;
    let legacy = Argon2::default()
        .hash_password(
            b"old password",
            &SaltString::generate(&mut rand_core::OsRng),
        )
        .unwrap()
        .to_string();
    sqlx::query("UPDATE users SET password_hash=? WHERE id=1")
        .bind(&legacy)
        .execute(&db.pool)
        .await
        .unwrap();
    db.request("logout", json!({})).await.unwrap();
    db.request("login", json!({"user_id":1,"secret":"5291"}))
        .await
        .unwrap();
    assert_eq!(
        db.request("restore", json!({"secret":"5291"}))
            .await
            .unwrap_err()
            .to_string(),
        "bad_login"
    );
    sqlx::query("UPDATE users SET password_hash=?, pin_hash=NULL WHERE id=1")
        .bind(legacy)
        .execute(&db.pool)
        .await
        .unwrap();
    let boot = db.request("logout", json!({})).await.unwrap();
    assert_eq!(boot["accounts"][0]["has_password"], true);
    assert_eq!(boot["accounts"][0]["has_pin"], false);
    let old = json!({"user_id":1,"secret":"old password"});
    db.request("login", old.clone()).await.unwrap();
    db.request(
        "user_save",
        json!({"id":1,"display_name":"Owner","role_id":1,
        "language":"en","theme":"system","enabled":true,"pin":"0824"}),
    )
    .await
    .unwrap();
    db.request("logout", json!({})).await.unwrap();
    assert!(db.request("login", old).await.is_err());
    let session = db
        .request("login", json!({"user_id":1,"secret":"0824"}))
        .await
        .unwrap();
    assert_eq!(session["user"]["has_password"], false);
}

#[tokio::test]
async fn retail_setup_preserves_hidden_role_permissions_and_only_owners_can_switch() {
    let root = tempfile::tempdir().unwrap();
    let db = pos_db::Register::open(root.path()).await.unwrap();
    let mut setup = first_run();
    setup["business_mode"] = json!("retail");
    setup["table"] = json!("Unused");
    setup["pin"] = json!("12345");
    assert!(db.request("setup", setup.clone()).await.is_err());
    setup["pin"] = json!("٠٥٤٣");
    db.request("setup", setup).await.unwrap();
    let cfg = db.request("config", json!({})).await.unwrap();
    assert_eq!(cfg["business_mode"], "retail");
    assert!(cfg["retail_type"].as_i64().unwrap() > 0);
    let tables: i64 = sqlx::query_scalar("SELECT count(*) FROM records WHERE kind='table'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(tables, 0);
    let manager = db
        .request(
            "role_save",
            json!({"id":2,"name":"Store lead","permissions":["settings","sell"]}),
        )
        .await
        .unwrap();
    for key in ["tables", "transfers", "moves"] {
        assert!(
            manager["permissions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == key)
        );
    }
    let lead = db.request("user_save",json!({"role_id":2,"display_name":"Lead","theme":"light","language":"en","pin":"4096","enabled":true})).await.unwrap();
    db.request("logout", json!({})).await.unwrap();
    db.request("login", json!({"user_id":lead["id"],"secret":"4096"}))
        .await
        .unwrap();
    let change = json!({"key":"business_mode","value":"restaurant"});
    assert_eq!(
        db.request("settings_save", change)
            .await
            .unwrap_err()
            .to_string(),
        "denied"
    );
}
