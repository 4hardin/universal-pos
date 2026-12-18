use std::path::Path;
use std::time::Duration;

use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};

use crate::{Error, Result};

pub async fn connect(path: &Path) -> Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| {
            eprintln!("Migration failed: {e}");
            Error::Code("migration_failed")
        })?;
    Ok(pool)
}

#[cfg(windows)]
pub fn private_directory(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const NO_WINDOW: u32 = 0x08000000;
    std::fs::create_dir_all(path)?;
    let system =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(Error::Code("storage"))?)
            .join("System32");
    let output = Command::new(system.join("whoami.exe"))
        .args(["/user", "/fo", "csv", "/nh"])
        .creation_flags(NO_WINDOW)
        .output()?;
    let result = String::from_utf8_lossy(&output.stdout);
    let sid = result
        .trim()
        .rsplit(',')
        .next()
        .unwrap_or_default()
        .trim_matches('"');
    if !sid.starts_with("S-1-") || !sid[1..].chars().all(|c| c == '-' || c.is_ascii_digit()) {
        return Err(Error::Code("storage"));
    }
    let output = Command::new(system.join("icacls.exe"))
        .arg(path)
        .args(["/inheritance:r", "/grant:r", &format!("*{sid}:(OI)(CI)F")])
        .creation_flags(NO_WINDOW)
        .output()?;
    if !output.status.success() {
        return Err(Error::Code("storage"));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn private_directory(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    Ok(())
}
