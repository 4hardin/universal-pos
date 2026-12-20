//! Database snapshots use SQLite's own consistent read, including the WAL.
//! Only immutable, app-generated JPEGs and the database enter the archive.
//! ZIP entry names are never used directly as destination paths.
use crate::{
    Error, Register, Result,
    common::{audit, check, get_setting, page},
    photos, storage,
};
use chrono::Utc;
use pos_shared::{Actor, Policy};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, SqlitePool, sqlite::SqliteConnectOptions};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use tempfile::{NamedTempFile, TempDir};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const PENDING: &str = "restore-pending";
const DB: &str = "register.sqlite";
const INVALID: &str = "invalid_backup";

#[derive(Serialize)]
struct Snapshot {
    id: String,
    created: i64,
    kind: String,
    bytes: u64,
}

fn read_snapshots(folder: &Path) -> Result<Vec<Snapshot>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some((stamp, kind)) = id.strip_suffix(".zip").and_then(|s| s.split_once('-')) else {
            continue;
        };
        if !matches!(kind, "manual" | "automatic" | "safety")
            || stamp.len() != 16
            || !stamp.bytes().all(|n| n.is_ascii_digit())
        {
            continue;
        }
        let Ok(micros) = stamp.parse::<i64>() else {
            continue;
        };
        entries.push(Snapshot {
            created: micros / 1_000_000,
            kind: kind.to_owned(),
            bytes: entry.metadata()?.len(),
            id,
        });
    }
    entries.sort_unstable_by(|a, b| b.id.cmp(&a.id));
    Ok(entries)
}

fn photo_name(name: &str) -> bool {
    let stem = name
        .strip_suffix("-thumb.jpg")
        .or_else(|| name.strip_suffix(".jpg"));
    stem.is_some_and(photos::valid_key)
}

fn pack(temp: TempDir, photos: PathBuf, destination: PathBuf) -> Result<()> {
    let mut output = NamedTempFile::new_in(temp.path())?;
    {
        let mut zip = ZipWriter::new(output.as_file_mut());
        let db_opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(fs::metadata(temp.path().join(DB))?.len() >= u64::from(u32::MAX));
        zip.start_file(DB, db_opts)
            .map_err(|_| Error::Code("backup_failed"))?;
        io::copy(&mut File::open(temp.path().join(DB))?, &mut zip)?;
        let image_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for entry in fs::read_dir(photos)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|n| photo_name(n)) else {
                continue;
            };
            check(entry.file_type()?.is_file(), "backup_failed")?;
            zip.start_file(format!("images/{name}"), image_opts)
                .map_err(|_| Error::Code("backup_failed"))?;
            io::copy(&mut File::open(entry.path())?, &mut zip)?;
        }
        zip.finish().map_err(|_| Error::Code("backup_failed"))?;
    }
    output.as_file().sync_all()?;
    output
        .persist_noclobber(destination)
        .map_err(|e| Error::Io(e.error))?;
    Ok(())
}

fn unpack(root: PathBuf, archive: PathBuf) -> Result<TempDir> {
    let temp = tempfile::Builder::new()
        .prefix("restore-")
        .tempdir_in(root)?;
    let images = temp.path().join("images");
    fs::create_dir(&images)?;
    let mut zip = ZipArchive::new(File::open(archive)?).map_err(|_| Error::Code(INVALID))?;
    let mut remaining = 64_u64 * 1024 * 1024 * 1024;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|_| Error::Code(INVALID))?;
        let size = entry.size();
        check(
            size > 0 && size <= remaining && entry.is_file() && !entry.is_symlink(),
            INVALID,
        )?;
        remaining -= size;
        let dest = if entry.name() == DB {
            temp.path().join(DB)
        } else if let Some(name) = entry
            .name()
            .strip_prefix("images/")
            .filter(|s| photo_name(s))
        {
            check(size <= 8 * 1024 * 1024, INVALID)?;
            images.join(name)
        } else {
            return Err(Error::Code(INVALID));
        };
        let mut file = File::create_new(dest)?;
        // Read past the advertised end to trigger the ZIP CRC check. Bound damaged archives.
        let count = io::copy(&mut (&mut entry).take(size + 1), &mut file)
            .map_err(|_| Error::Code(INVALID))?;
        check(count == size, INVALID)?;
        file.sync_all()?;
    }
    check(temp.path().join(DB).is_file(), INVALID)?;
    Ok(temp)
}

async fn check_snapshot(dir: &Path) -> Result<()> {
    let opts = SqliteConnectOptions::new()
        .filename(dir.join(DB))
        .read_only(true)
        .pragma("trusted_schema", "OFF")
        .foreign_keys(true);
    let mut conn = SqliteConnection::connect_with(&opts).await?;
    let check_result: String = sqlx::query_scalar("PRAGMA quick_check(1)")
        .fetch_one(&mut conn)
        .await?;
    check(check_result == "ok", INVALID)?;
    let missing_ref: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)")
            .fetch_one(&mut conn)
            .await?;
    let owner:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users u JOIN roles r ON r.id=u.role_id WHERE u.enabled=1 AND r.owner=1)").fetch_one(&mut conn).await?;
    let version: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM _sqlx_migrations WHERE success=1 AND version=1)",
    )
    .fetch_one(&mut conn)
    .await?;
    check(!missing_ref && owner && version, INVALID)?;
    let images = dir.join("images");
    // Backups made before account photos are checked again after migration.
    let has_photos: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('users') WHERE name='photo')",
    )
    .fetch_one(&mut conn)
    .await?;
    let user_photos = if has_photos {
        "UNION ALL SELECT photo FROM users"
    } else {
        ""
    };
    let mut offset = 0;
    loop {
        let keys:Vec<String>=sqlx::query_scalar(&format!("SELECT key FROM (
            SELECT json_extract(value,'$.logo') AS key FROM settings WHERE key='profile'
            UNION ALL SELECT json_extract(data,'$.photo') FROM records WHERE kind='employee'
            UNION ALL SELECT photo.value FROM records r,json_each(r.data,'$.photos') photo WHERE r.kind='item'
            {user_photos}
        ) WHERE key IS NOT NULL AND key<>'' LIMIT 500 OFFSET ?")).bind(offset).fetch_all(&mut conn).await?;
        for key in &keys {
            check(
                photos::valid_key(key)
                    && images.join(format!("{key}.jpg")).is_file()
                    && images.join(format!("{key}-thumb.jpg")).is_file(),
                INVALID,
            )?;
        }
        if keys.len() < 500 {
            break;
        }
        offset += 500;
    }
    conn.close().await?;
    Ok(())
}

/// Called only with the exclusive instance lock, before opening any live connection.
/// A crash between the two directory renames leaves the verified incoming directory in place.
pub(crate) async fn open_live(root: &Path) -> Result<SqlitePool> {
    let live = root.join("data");
    let pending = root.join(PENDING);
    if !pending.try_exists()? {
        fs::create_dir_all(live.join("images"))?;
        return storage::connect(&live.join(DB)).await;
    }
    check_snapshot(&pending)
        .await
        .map_err(|_| Error::Code(INVALID))?;
    let rollback = tempfile::Builder::new()
        .prefix("rollback-")
        .tempdir_in(root)?;
    let original = rollback.path().join("original");
    if live.exists() {
        fs::rename(&live, &original)?;
    }
    let result = async {
        fs::rename(&pending, &live)?;
        storage::connect(&live.join(DB)).await
    }
    .await;
    if result.is_err() {
        // Keep the original directory even if an external file lock prevents rollback.
        let _preserved = rollback.keep();
        if live.exists() {
            fs::rename(&live, &pending)?;
        }
        if original.exists() {
            fs::rename(&original, &live)?;
        }
    }
    result
}

impl Register {
    pub fn backup_path(&self) -> PathBuf {
        self.root.join("Backups")
    }

    async fn snapshot(&self, kind: &str, actor: Option<i64>) -> Result<String> {
        let folder = self.backup_path();
        let id = format!("{}-{kind}.zip", Utc::now().timestamp_micros());
        let temp = tempfile::Builder::new()
            .prefix("snapshot-")
            .tempdir_in(&folder)?;
        let name = temp.path().join(DB);
        sqlx::query("VACUUM INTO ?")
            .bind(name.to_str().ok_or(Error::Code("storage"))?)
            .execute(&self.pool)
            .await?;
        let photos = self.data_path().join("images");
        let destination = folder.join(&id);
        tokio::task::spawn_blocking(move || pack(temp, photos, destination))
            .await
            .map_err(|_| Error::Code("backup_failed"))??;
        let mut conn = self.pool.acquire().await?;
        audit(&mut conn, actor, "backup_create", &id, (), kind).await?;
        self.backup_failed.store(false, Ordering::Release);
        Ok(id)
    }

    // Images are immutable and uniquely named. While automatic compression runs, the
    // cashier may continue selling. A simultaneous restore or backup must wait.
    pub async fn automatic_backup(&self) -> Result<bool> {
        let Ok(_job) = self.backup_job.try_lock() else {
            return Ok(false);
        };
        if self.pending.load(Ordering::Acquire) {
            return Ok(false);
        }
        let result = async {
            let mut conn = self.pool.acquire().await?;
            let policy: Policy = get_setting(&mut conn, "policy").await?;
            drop(conn);
            if policy.backup_hours == 0 {
                return Ok(false);
            }
            let now = Utc::now().timestamp();
            let interval = policy.backup_hours.min(720) as i64 * 3600;
            if read_snapshots(&self.backup_path())?
                .iter()
                .any(|v| v.bytes > 0 && v.created <= now && now - v.created < interval)
            {
                return Ok(false);
            }
            self.snapshot("automatic", None).await?;
            Ok(true)
        }
        .await;
        if result.is_err() {
            self.backup_failed.store(true, Ordering::Release);
        }
        result
    }

    pub(crate) async fn backup_request(
        &self,
        me: &Actor,
        action: &str,
        data: &Value,
    ) -> Result<Value> {
        let folder = self.backup_path();
        if action == "backups" {
            let (limit, offset) = page(data);
            let snapshots = read_snapshots(&folder)?;
            let total = snapshots.len();
            let rows = snapshots
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .collect::<Vec<_>>();
            return Ok(
                json!({"rows":rows,"more":total>(limit+offset) as usize,"count":total,
                "folder":folder,"failed":self.backup_failed.load(Ordering::Acquire)}),
            );
        }
        let _job = self
            .backup_job
            .try_lock()
            .map_err(|_| Error::Code("backup_busy"))?;
        if action == "backup_create" {
            return self
                .snapshot("manual", Some(me.id))
                .await
                .map(Value::String);
        }
        let id = data["id"].as_str().ok_or(Error::Code(INVALID))?;
        check(read_snapshots(&folder)?.iter().any(|s| s.id == id), INVALID)?;
        let root = self.root.clone();
        let archive = folder.join(id);
        let temp = tokio::task::spawn_blocking(move || unpack(root, archive))
            .await
            .map_err(|_| Error::Code(INVALID))??;
        check_snapshot(temp.path())
            .await
            .map_err(|_| Error::Code(INVALID))?;
        let staged = storage::connect(&temp.path().join(DB))
            .await
            .map_err(|_| Error::Code(INVALID))?;
        let safety = self.snapshot("safety", Some(me.id)).await?;
        {
            let mut conn = staged.acquire().await?;
            let actor: Option<i64> = sqlx::query_scalar("SELECT id FROM users WHERE username=?")
                .bind(&me.username)
                .fetch_optional(&mut *conn)
                .await?;
            audit(
                &mut conn,
                actor,
                "restore",
                id,
                json!({"safety":safety,"requested_by":me.display_name}),
                id,
            )
            .await?;
        }
        staged.close().await;
        check_snapshot(temp.path())
            .await
            .map_err(|_| Error::Code(INVALID))?;
        fs::rename(temp.path(), self.root.join(PENDING))?;
        self.pending.store(true, Ordering::Release);
        Ok(json!({"restored":id,"safety":safety}))
    }
}
