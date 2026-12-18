//! SQLite storage and access control for the desktop client.

mod auth;
mod backups;
mod catalog;
mod common;
mod hr;
mod orders;
mod photos;
mod reports;
pub mod storage;

#[derive(thiserror::Error, Debug)]
pub enum Error {
    #[error("{0}")]
    Code(&'static str),
    #[error("database")]
    Sql(#[from] sqlx::Error),
    #[error("storage")]
    Io(#[from] std::io::Error),
    #[error("invalid")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

use sqlx::SqlitePool;
use std::fs::File;
use std::path::{Path, PathBuf};

pub struct Register {
    session: tokio::sync::Mutex<auth::Session>,
    pub pool: SqlitePool,
    root: PathBuf,
    _instance: File,
    startup_setting: Option<fn(bool) -> Result<()>>,
    backup_job: tokio::sync::Mutex<()>,
    backup_failed: std::sync::atomic::AtomicBool,
    pending: std::sync::atomic::AtomicBool,
}

impl Register {
    pub async fn open(root: &Path) -> Result<Self> {
        storage::private_directory(root)?;
        let instance = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("register.lock"))?;
        instance
            .try_lock()
            .map_err(|_| Error::Code("already_running"))?;
        std::fs::create_dir_all(root.join("Backups"))?;
        let pool = backups::open_live(root).await?;
        Ok(Self {
            pool,
            root: root.to_owned(),
            _instance: instance,
            session: Default::default(),
            startup_setting: None,
            backup_job: Default::default(),
            backup_failed: Default::default(),
            pending: Default::default(),
        })
    }

    /// Applied only when a settings administrator explicitly saves a validated register policy.
    pub fn on_startup_setting(&mut self, handler: fn(bool) -> Result<()>) {
        self.startup_setting = Some(handler);
    }

    pub fn data_path(&self) -> PathBuf {
        self.root.join("data")
    }
    pub fn exports(&self) -> PathBuf {
        self.root.join("Exports")
    }
}
