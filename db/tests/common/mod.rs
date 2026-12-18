use pos_db::Register;
use serde_json::{Value, json};

pub fn first_run() -> Value {
    json!({"username":"owner.test","password":"test password only","pin":"5291","display_name":"Amina",
           "business":"Register test","language":"en","code":"IQD","symbol":"د.ع","decimals":0})
}

pub async fn start() -> (tempfile::TempDir, Register) {
    let root = tempfile::tempdir().unwrap();
    let db = Register::open(root.path()).await.unwrap();
    db.request("setup", first_run()).await.unwrap();
    (root, db)
}
