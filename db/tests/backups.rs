mod common;
use base64::{Engine, engine::general_purpose::STANDARD};
use common::{first_run, start};
use pos_db::Register;
use serde_json::json;
use std::fs::{self, File};
use std::io::Write;
use zip::write::SimpleFileOptions;

#[tokio::test]
async fn restore_checks_password_and_recovers_photos_after_full_restart() {
    let (root, db) = start().await;
    let key=db.request("upload",json!({"kind":"item","content":STANDARD.encode(include_bytes!("../../ui/public/mark.png"))})).await.unwrap();
    db.request(
        "record_save",
        json!({"kind":"item","data":{"name":{"en":"Tea"},"photos":[key],"prices":{"IQD":1000}}}),
    )
    .await
    .unwrap();
    let original = db.request("images", json!({"keys":[key]})).await.unwrap();
    let id = db.request("backup_create", json!({})).await.unwrap();
    let list = db.request("backups", json!({})).await.unwrap();
    assert_eq!(list["rows"][0]["id"], id);
    assert_eq!(list["rows"][0]["kind"], "manual");
    db.request("settings_save", json!({"key":"language","value":"ar"}))
        .await
        .unwrap();
    assert!(
        db.request("restore", json!({"id":id,"secret":"5291"}))
            .await
            .is_err()
    );
    assert!(!root.path().join("restore-pending").exists());
    let result = db
        .request("restore", json!({"id":id,"secret":first_run()["password"]}))
        .await
        .unwrap();
    assert!(
        db.backup_path()
            .join(result["safety"].as_str().unwrap())
            .is_file()
    );
    assert_eq!(
        db.request("config", json!({}))
            .await
            .unwrap_err()
            .to_string(),
        "restart_required"
    );
    db.pool.close().await;
    drop(db);
    let db = Register::open(root.path()).await.unwrap();
    assert!(db.request("config", json!({})).await.is_err());
    db.request(
        "login",
        json!({"username":"owner.test","secret":first_run()["password"]}),
    )
    .await
    .unwrap();
    assert_eq!(
        db.request("config", json!({})).await.unwrap()["language"],
        "en"
    );
    assert_eq!(
        db.request("images", json!({"keys":[key]})).await.unwrap(),
        original
    );
    assert_eq!(db.request("backups", json!({})).await.unwrap()["count"], 2);
    let logs = db.request("audit", json!({})).await.unwrap();
    assert!(
        logs.as_array()
            .unwrap()
            .iter()
            .any(|v| v["action"] == "restore")
    );
    assert!(!logs.to_string().contains("test password only"));
    db.pool.close().await;
}

#[tokio::test]
async fn scheduled_snapshots_honor_interval_and_permissions() {
    let root = tempfile::tempdir().unwrap();
    let db = Register::open(root.path()).await.unwrap();
    assert!(!db.automatic_backup().await.unwrap());
    db.request("setup", first_run()).await.unwrap();
    assert!(db.automatic_backup().await.unwrap());
    assert!(!db.automatic_backup().await.unwrap());
    let mut policy = db.request("config", json!({})).await.unwrap()["policy"].clone();
    policy["backup_hours"] = json!(0);
    db.request("settings_save", json!({"key":"policy","value":policy}))
        .await
        .unwrap();
    let list = db.request("backups", json!({})).await.unwrap();
    assert_eq!(list["rows"][0]["kind"], "automatic");
    fs::remove_file(
        db.backup_path()
            .join(list["rows"][0]["id"].as_str().unwrap()),
    )
    .unwrap();
    assert!(!db.automatic_backup().await.unwrap());
    db.request(
        "user_save",
        json!({"username":"front","display_name":"Store","role_id":3,
        "language":"en","theme":"light","password":"not an owner","enabled":true}),
    )
    .await
    .unwrap();
    db.request("logout", json!({})).await.unwrap();
    db.request("login", json!({"username":"front","secret":"not an owner"}))
        .await
        .unwrap();
    for action in ["backups", "backup_create", "restore"] {
        assert_eq!(
            db.request(action, json!({})).await.unwrap_err().to_string(),
            "denied"
        );
    }
}

#[tokio::test]
async fn invalid_archives_cannot_replace_the_live_database_or_escape_the_staging_folder() {
    let (root, db) = start().await;
    let id = "1800000000000000-manual.zip";
    let file = db.backup_path().join(id);
    let args = json!({"id":id,"secret":first_run()["password"]});
    fs::write(&file, b"corrupt backup").unwrap();
    assert!(db.request("restore", args.clone()).await.is_err());
    assert!(
        db.request(
            "restore",
            json!({"id":"../data/register.sqlite","secret":first_run()["password"]})
        )
        .await
        .is_err()
    );
    let mut zip = zip::ZipWriter::new(File::create(&file).unwrap());
    zip.start_file("../unexpected.txt", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"unexpected").unwrap();
    zip.finish().unwrap();
    assert!(db.request("restore", args).await.is_err());
    assert!(!root.path().join("unexpected.txt").exists());
    assert!(!root.path().join("restore-pending").exists());
    assert_eq!(
        db.request("config", json!({})).await.unwrap()["language"],
        "en"
    );
}

#[tokio::test]
async fn missing_required_thumbnail_blocks_a_restore() {
    let (_root, db) = start().await;
    let key=db.request("upload",json!({"kind":"profile","content":STANDARD.encode(include_bytes!("../../ui/public/mark.png"))})).await.unwrap();
    let mut profile = db.request("config", json!({})).await.unwrap()["profile"].clone();
    profile["logo"] = key.clone();
    db.request("settings_save", json!({"key":"profile","value":profile}))
        .await
        .unwrap();
    let id = db.request("backup_create", json!({})).await.unwrap();
    let file = db.backup_path().join(id.as_str().unwrap());
    let mut original = zip::ZipArchive::new(File::open(&file).unwrap()).unwrap();
    let mut damaged = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..original.len() {
        let mut entry = original.by_index(i).unwrap();
        if entry.name().ends_with("-thumb.jpg") {
            continue;
        }
        damaged
            .start_file(entry.name(), SimpleFileOptions::default())
            .unwrap();
        std::io::copy(&mut entry, &mut damaged).unwrap();
    }
    drop(original);
    fs::write(file, damaged.finish().unwrap().into_inner()).unwrap();
    assert_eq!(
        db.request("restore", json!({"id":id,"secret":first_run()["password"]}))
            .await
            .unwrap_err()
            .to_string(),
        "invalid_backup"
    );
}
