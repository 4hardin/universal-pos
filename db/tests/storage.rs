#[tokio::test]
async fn migrations_are_repeatable_and_foreign_keys_are_enabled() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("register.sqlite");
    let first = pos_db::storage::connect(&path).await.unwrap();
    sqlx::query("INSERT INTO settings VALUES ('language','\"ar\"')")
        .execute(&first)
        .await
        .unwrap();
    first.close().await;
    let pool = pos_db::storage::connect(&path).await.unwrap();
    let language: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'language'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(language, "\"ar\"");
    assert!(sqlx::query("INSERT INTO salaries(employee,effective,amount,frequency) VALUES (100,'2026-07-01',5,'daily')").execute(&pool).await.is_err());
    pool.close().await;
}
