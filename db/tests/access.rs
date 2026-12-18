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
    let user=db.request("user_save",json!({"username":"new.user","display_name":"Cashier","role_id":role["id"],
        "language":"ar","theme":"dark","password":"cashier test password","enabled":true,"limits":{"refund":500}})).await.unwrap();
    assert_eq!(user["limits"]["refund"], 500);
    db.request("lock", json!({})).await.unwrap();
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
    let log = db.request("audit", json!({})).await.unwrap().to_string();
    for secret in ["5291", "cashier test password", "argon2", "password_hash"] {
        assert!(!log.contains(secret));
    }
    db.request("logout", json!({})).await.unwrap();
    assert!(db.request("access", json!({})).await.is_err());
    let session = db
        .request(
            "login",
            json!({"username":"new.user","secret":"cashier test password"}),
        )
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
            db.request("login", json!({"username":"owner.test","secret":"wrong"}))
                .await
                .is_err()
        );
    }
    assert_eq!(
        db.request(
            "login",
            json!({"username":"owner.test","secret":"test password only"})
        )
        .await
        .unwrap_err()
        .to_string(),
        "account_locked"
    );
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users")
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
    let lead = json!({"role_id":role["id"],"language":"en","theme":"system","username":"lead","display_name":"Lead",
        "enabled":true,"password":"desk test only","limits":limits});
    db.request("user_save", lead).await.unwrap();
    let mut user = json!({"role_id":role["id"],"language":"en","theme":"system","username":"other","display_name":"Other",
        "enabled":true,"password":"another test password"});
    let existing = db.request("user_save", user.clone()).await.unwrap();
    db.request("logout", json!({})).await.unwrap();
    db.request(
        "login",
        json!({"username":"lead","secret":"desk test only"}),
    )
    .await
    .unwrap();
    user["username"] = json!("junior");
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
