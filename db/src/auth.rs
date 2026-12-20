use crate::{Error, Register, Result, common::*, photos};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use pos_shared::{Actor, Limits, PERMISSIONS, Role, Setup, UserEdit};
use rand_core::OsRng;
use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Session {
    user: Option<i64>,
    last_input: Option<Instant>,
    locked: bool,
}

impl Session {
    pub fn expire(&mut self, minutes: u64) {
        if self
            .last_input
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(60 * minutes.clamp(1, 1440)))
        {
            self.locked = true;
        }
    }
    fn sign_in(&mut self, user: i64) {
        self.user = Some(user);
        self.last_input = Some(Instant::now());
        self.locked = false;
    }
    pub fn active(&self) -> Result<i64> {
        check(!self.locked, "locked")?;
        self.user.ok_or(Error::Code("login_required"))
    }
}

pub(crate) fn require(actor: &Actor, permission: &str) -> Result<()> {
    check(actor.can(permission), "denied")
}

async fn hash_pin(pin: &str) -> Result<String> {
    let secret = pos_shared::pin_digits(pin);
    check(pos_shared::valid_pin(&secret), "pin_length")?;
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(secret.as_bytes(), &salt)
            .map(|v| v.to_string())
            .map_err(|_| Error::Code("auth_error"))
    })
    .await
    .map_err(|_| Error::Code("auth_error"))?
}

async fn verify(secret: String, encoded: String) -> bool {
    if secret.len() > 512 || secret.is_empty() {
        return false;
    }
    tokio::task::spawn_blocking(move || {
        PasswordHash::new(&encoded).is_ok_and(|parsed| {
            Argon2::default()
                .verify_password(secret.as_bytes(), &parsed)
                .is_ok()
        })
    })
    .await
    .unwrap_or(false)
}

fn role_from(row: &SqliteRow) -> Result<Role> {
    Ok(Role {
        id: row.try_get("role_id")?,
        name: row.try_get("role_name")?,
        owner: row.try_get("owner")?,
        permissions: serde_json::from_str(row.try_get("permissions")?)?,
    })
}

fn actor_from(row: &SqliteRow) -> Result<Actor> {
    Ok(Actor {
        id: row.try_get("id")?,
        username: row.try_get("username")?,
        display_name: row.try_get("display_name")?,
        language: row.try_get("language")?,
        theme: row.try_get("theme")?,
        enabled: row.try_get("enabled")?,
        photo: row.try_get("photo")?,
        has_password: row.try_get("has_password")?,
        role: role_from(row)?,
        limits: serde_json::from_str(row.try_get("limits")?)?,
    })
}

pub(crate) async fn actor(c: &mut SqliteConnection, user: i64) -> Result<Actor> {
    let row = sqlx::query(
        "SELECT u.*,u.password_hash <> '' AS has_password, r.name AS role_name,r.permissions,r.owner
        FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?",
    )
    .bind(user)
    .fetch_one(c)
    .await?;
    actor_from(&row)
}

async fn role(c: &mut SqliteConnection, id: i64) -> Result<Role> {
    let row = sqlx::query(
        "SELECT id AS role_id,name AS role_name,permissions,owner FROM roles WHERE id=?",
    )
    .bind(id)
    .fetch_one(c)
    .await?;
    role_from(&row)
}

async fn validate_preferences(c: &mut SqliteConnection, language: &str, theme: &str) -> Result<()> {
    check(matches!(theme, "system" | "light" | "dark"), "invalid")?;
    if !matches!(language, "ar" | "en") {
        let languages: Value = get_setting(c, "languages").await?;
        check(languages.get(language).is_some(), "invalid")?;
    }
    Ok(())
}

async fn setup(c: &mut SqliteConnection, setup: Setup) -> Result<i64> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&mut *c)
        .await?;
    check(count == 0, "already_configured")?;
    required(&setup.display_name, 80)?;
    required(&setup.business, 140)?;
    validate_preferences(c, &setup.language, "system").await?;
    let pin = hash_pin(&setup.pin).await?;
    let presets: &[(&str, &[&str])] = &[
        ("owner", PERMISSIONS),
        (
            "manager",
            &[
                "sell",
                "items",
                "prices",
                "discounts",
                "refunds",
                "voids",
                "transfers",
                "moves",
                "tables",
                "reports",
                "employees",
            ],
        ),
        ("cashier", &["sell", "discounts"]),
        ("waiter", &["sell", "transfers", "moves"]),
        ("accountant", &["reports", "payroll", "employees"]),
    ];
    for (name, permissions) in presets {
        sqlx::query("INSERT INTO roles(name,permissions,owner) VALUES (?,?,?)")
            .bind(*name)
            .bind(serde_json::to_string(permissions)?)
            .bind(*name == "owner")
            .execute(&mut *c)
            .await?;
    }
    let user = sqlx::query(
        "INSERT INTO users(username,display_name,password_hash,pin_hash,role_id,language,limits)
            VALUES (lower(hex(randomblob(16))),?,'',?,(SELECT id FROM roles WHERE owner=1),?,?)",
    )
    .bind(&setup.display_name)
    .bind(pin)
    .bind(&setup.language)
    .bind(serde_json::to_string(&Limits::default())?)
    .execute(&mut *c)
    .await?
    .last_insert_rowid();
    set_setting(c, "language", &setup.language).await?;
    set_setting(c, "idle_minutes", 15).await?;
    set_setting(c, "business", &setup.business).await?;
    crate::catalog::initialize(c, user, &setup).await?;
    let owner = actor(c, user).await?;
    audit(
        c,
        Some(user),
        "setup",
        "register",
        (),
        json!({"business":setup.business,"user":owner,"roles":presets}),
    )
    .await?;
    Ok(user)
}

async fn authenticate(
    c: &mut SqliteConnection,
    user_id: i64,
    secret: &Value,
    action: &str,
) -> Result<i64> {
    let secret = secret.as_str().ok_or(Error::Code("bad_login"))?;
    let row = sqlx::query("SELECT * FROM users WHERE id=? AND enabled=1")
        .bind(user_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        audit(c, None, "login_failed", "register", (), ()).await?;
        return Err(Error::Code("bad_login"));
    };
    let user: i64 = row.get("id");
    let now = chrono::Utc::now().timestamp();
    check(row.get::<i64, _>("locked_until") <= now, "account_locked")?;
    // Legacy accounts keep their password for restores until a new PIN replaces it.
    let password: String = row.get("password_hash");
    let mut accepted = false;
    if (action != "restore" || password.is_empty())
        && let Some(pin) = row.get::<Option<String>, _>("pin_hash")
    {
        accepted = verify(pos_shared::pin_digits(secret), pin).await;
    }
    if !accepted && !password.is_empty() {
        accepted = verify(secret.to_owned(), password).await;
    }
    let before: i64 = row.get("failures");
    let mut failures = if accepted { 0 } else { before + 1 };
    let until = if failures >= 5 {
        failures = 0;
        now + 300
    } else {
        0
    };
    sqlx::query("UPDATE users SET failures=?,locked_until=? WHERE id=?")
        .bind(failures)
        .bind(until)
        .bind(user)
        .execute(&mut *c)
        .await?;
    let action = match (accepted, action == "unlock") {
        (false, _) => "login_failed",
        (true, true) => "unlock",
        _ => "login",
    };
    audit(
        c,
        Some(user),
        action,
        "register",
        json!({"failures":before,"locked_until":row.get::<i64,_>("locked_until")}),
        json!({"failures":failures,"locked_until":until}),
    )
    .await?;
    check(until == 0, "account_locked")?;
    check(accepted, "bad_login")?;
    Ok(user)
}

async fn bootstrap(c: &mut SqliteConnection, session: &Session) -> Result<Value> {
    let configured: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users)")
        .fetch_one(&mut *c)
        .await?;
    let user = match session.user {
        Some(id) => Some(actor(c, id).await?),
        None => None,
    };
    let language: String = get_setting(c, "language").await?;
    let langs: Value = get_setting(c, "languages").await?;
    let public = if session.locked { None } else { user.as_ref() };
    let mut accounts = Vec::new();
    if configured && public.is_none() {
        let rows = sqlx::query("SELECT id,display_name,photo,password_hash<>'' AS has_password,pin_hash IS NOT NULL AS has_pin
            FROM users WHERE enabled=1 AND (?1 IS NULL OR id=?1) ORDER BY display_name COLLATE NOCASE,id")
            .bind(session.user).fetch_all(&mut *c).await?;
        for row in rows {
            accounts.push(json!({"id":row.get::<i64,_>("id"),"display_name":row.get::<String,_>("display_name"),
                "photo":row.get::<String,_>("photo"),"has_password":row.get::<bool,_>("has_password"),
                "has_pin":row.get::<bool,_>("has_pin")}));
        }
    }
    Ok(
        json!({"configured":configured,"locked":session.locked, "user":public,
        "accounts":accounts,
        "language":user.as_ref().map(|u|u.language.as_str()).unwrap_or(if language.is_empty(){"en"}else{&language}),
        "theme":user.as_ref().map(|u|u.theme.as_str()).unwrap_or("system"),
        "languages":langs, "business":get_setting::<String>(c,"business").await?,
        "appearance":get_setting::<Value>(c,"appearance").await?}),
    )
}

impl Register {
    /// A single native session serializes access to the register and guards every operation.
    pub async fn request(&self, action: &str, data: Value) -> Result<Value> {
        let mut session = self.session.lock().await;
        check(
            !self.pending.load(std::sync::atomic::Ordering::Acquire),
            "restart_required",
        )?;
        let mut tx = self.pool.begin().await?;
        session.expire(get_setting::<u64>(&mut tx, "idle_minutes").await?);
        let result = match action {
            "bootstrap" => bootstrap(&mut tx, &session).await?,
            "setup" | "login" | "unlock" => {
                let id = if action == "setup" {
                    setup(&mut tx, serde_json::from_value(data)?).await?
                } else {
                    let user = if action == "unlock" {
                        check(session.locked, "bad_login")?;
                        session.user.ok_or(Error::Code("bad_login"))?
                    } else {
                        id(&data, "user_id")?
                    };
                    match authenticate(&mut tx, user, &data["secret"], action).await {
                        Ok(id) => id,
                        Err(e @ Error::Code("bad_login" | "account_locked")) => {
                            tx.commit().await?;
                            return Err(e);
                        }
                        Err(e) => return Err(e),
                    }
                };
                tx.commit().await?;
                session.sign_in(id);
                let mut conn = self.pool.acquire().await?;
                return bootstrap(&mut conn, &session).await;
            }
            "lock" | "logout" => {
                if let Some(uid) = session.user {
                    audit(&mut tx, Some(uid), action, "register", (), ()).await?;
                }
                if action == "logout" {
                    *session = Session::default();
                } else {
                    session.locked = session.user.is_some();
                }
                bootstrap(&mut tx, &session).await?
            }
            "images" if session.user.is_none() || session.locked => {
                let keys = data["keys"].as_array().ok_or(Error::Code("invalid"))?;
                check(data["full"] != true && keys.len() <= 80, "denied")?;
                let allowed: Vec<String> = sqlx::query_scalar(
                    "SELECT photo FROM users WHERE enabled=1 AND photo<>'' AND (?1 IS NULL OR id=?1)")
                    .bind(session.user).fetch_all(&mut *tx).await?;
                check(
                    keys.iter()
                        .all(|key| allowed.iter().any(|photo| key == photo.as_str())),
                    "denied",
                )?;
                photos::load(&self.data_path().join("images"), &data)?
            }
            "touch" | "heartbeat" => {
                session.active()?;
                if action == "touch" {
                    session.last_input = Some(Instant::now());
                }
                Value::Null
            }
            _ => {
                let me = actor(&mut tx, session.active()?).await?;
                check(me.enabled, "login_required")?;
                if matches!(action, "backups" | "backup_create" | "restore") {
                    require(&me, "backup")?;
                    if action == "restore" {
                        let result = authenticate(&mut tx, me.id, &data["secret"], "restore").await;
                        if let Err(e @ Error::Code("bad_login" | "account_locked")) = result {
                            tx.commit().await?;
                            if matches!(e, Error::Code("account_locked")) {
                                session.locked = true;
                                return Err(Error::Code("locked"));
                            }
                            return Err(e);
                        }
                        check(result? == me.id, "denied")?;
                    }
                    tx.commit().await?;
                    return self.backup_request(&me, action, &data).await;
                }
                self.authorized(&mut tx, &me, action, data).await?
            }
        };
        tx.commit().await?;
        Ok(result)
    }

    async fn authorized(
        &self,
        c: &mut SqliteConnection,
        me: &Actor,
        action: &str,
        data: Value,
    ) -> Result<Value> {
        match action {
            "language_save" => {
                require(me, "settings")?;
                let code = data["code"].as_str().unwrap_or("");
                let name = data["name"].as_str().unwrap_or("");
                let rtl = data["rtl"].as_bool().unwrap_or(false);
                let entries = data["strings"]
                    .as_object()
                    .ok_or(Error::Code("language_invalid"))?;
                let keys = pos_i18n::bundled("en");
                check(
                    (2..=12).contains(&code.len())
                        && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                        && !name.trim().is_empty()
                        && valid_text(name, 64)
                        && entries.iter().all(|(k, v)| {
                            keys.contains_key(k)
                                && v.as_str().is_some_and(|text| valid_text(text, 500))
                        }),
                    "language_invalid",
                )?;
                let mut languages: Value = get_setting(c, "languages").await?;
                let old = languages[code].clone();
                let new = json!({"name":name,"rtl":if code=="ar"{true}else{rtl},"strings":entries});
                languages[code] = new.clone();
                set_setting(c, "languages", &languages).await?;
                audit(c, Some(me.id), "language_save", code, old, new).await?;
                Ok(languages)
            }
            "dashboard" => crate::reports::dashboard(c, me, &data).await,
            "report" => crate::reports::report(c, me, data).await,
            "export_check" => {
                match data["kind"].as_str() {
                    Some("receipt") => check(me.can("sell") || me.can("reports"), "denied")?,
                    Some("report") => require(me, "reports")?,
                    Some("payroll") => require(me, "payroll")?,
                    _ => return Err(Error::Code("invalid")),
                }
                get_setting(c, "policy").await
            }
            "staff" | "employee_history" | "attendance" | "clock" | "shift" | "correction"
            | "salary" | "reward" | "payroll" => crate::hr::request(c, me, action, data).await,
            "checkout" | "orders" | "sale" | "transfer" | "refund" | "void" | "history" => {
                crate::orders::request(c, me, action, data).await
            }
            "config" | "settings_save" | "records" | "record" | "record_save" | "record_delete"
            | "rates" | "upload" | "images" => self.catalog(c, me, action, data).await,
            "user_save" => {
                require(me, "users")?;
                let user: UserEdit = serde_json::from_value(data)?;
                if let Some(photo) = user.photo.as_deref().filter(|key| !key.is_empty()) {
                    photos::verify(&self.data_path().join("images"), photo)?;
                }
                save_user(c, me, user).await
            }
            "access" | "role_save" | "preferences" | "audit" => manage(c, me, action, data).await,
            _ => Err(Error::Code("invalid")),
        }
    }
}

fn can_manage(me: &Actor, target: &Role) -> Result<()> {
    check(
        me.role.owner || (!target.owner && target.permissions.is_subset(&me.role.permissions)),
        "denied",
    )
}

// Delegation must respect the issuing operator's financial limits, including
// PIN resets on users whose role has the same permission set.
fn allow_limits(me: &Actor, requested: &Limits) -> Result<()> {
    let current = &me.limits;
    let permitted = [
        (current.discount_bps, requested.discount_bps),
        (current.refund, requested.refund),
        (current.daily_cash, requested.daily_cash),
        (current.daily_voids, requested.daily_voids),
    ]
    .into_iter()
    .all(|(limit, grant)| limit.is_none_or(|max| grant.is_some_and(|amount| amount <= max)));
    check(me.role.owner || permitted, "limit_delegation")
}

async fn save_user(c: &mut SqliteConnection, me: &Actor, user: UserEdit) -> Result<Value> {
    required(&user.display_name, 80)?;
    validate_preferences(c, &user.language, &user.theme).await?;
    let limits = &user.limits;
    check(
        (0..=10000).contains(&limits.discount_bps.unwrap_or_default())
            && [limits.refund, limits.daily_cash, limits.daily_voids]
                .into_iter()
                .flatten()
                .all(|n| (0..=9_000_000_000_000_000).contains(&n)),
        "limit_invalid",
    )?;
    let old = if user.id > 0 {
        Some(actor(c, user.id).await?)
    } else {
        None
    };
    let target = role(c, user.role_id).await?;
    can_manage(me, &target)?;
    allow_limits(me, &user.limits)?;
    if let Some(before) = &old {
        allow_limits(me, &before.limits)?;
        can_manage(me, &before.role)?;
        if me.id == user.id {
            check(
                user.enabled
                    && user.role_id == me.role.id
                    && (me.role.owner || user.limits == me.limits),
                "self_edit",
            )?;
        }
    }
    let pin = match user.pin.as_deref() {
        None if old.is_some() => None,
        value => Some(hash_pin(value.unwrap_or_default()).await?),
    };
    let limits = serde_json::to_string(&user.limits)?;
    let uid = if old.is_some() {
        sqlx::query(
            "UPDATE users SET display_name=?,role_id=?,language=?,theme=?,limits=?,enabled=?,
            photo=COALESCE(?,photo),password_hash=CASE WHEN ? THEN '' ELSE password_hash END,
            pin_hash=COALESCE(?,pin_hash) WHERE id=?",
        )
        .bind(user.display_name)
        .bind(user.role_id)
        .bind(user.language)
        .bind(user.theme)
        .bind(limits)
        .bind(user.enabled)
        .bind(user.photo)
        .bind(pin.is_some())
        .bind(&pin)
        .bind(user.id)
        .execute(&mut *c)
        .await?;
        user.id
    } else {
        sqlx::query("INSERT INTO users(username,display_name,role_id,language,theme,limits,enabled,photo,password_hash,pin_hash)
            VALUES(lower(hex(randomblob(16))),?,?,?,?,?,?,?,'',?)")
            .bind(user.display_name).bind(user.role_id).bind(user.language).bind(user.theme)
            .bind(limits).bind(user.enabled).bind(user.photo.unwrap_or_default()).bind(&pin).execute(&mut *c).await?.last_insert_rowid()
    };
    let saved = actor(c, uid).await?;
    audit(
        c,
        Some(me.id),
        "user_save",
        &format!("user/{uid}"),
        old,
        json!({"user":saved,"pin_changed":pin.is_some()}),
    )
    .await?;
    Ok(json!(saved))
}

async fn manage(c: &mut SqliteConnection, me: &Actor, action: &str, data: Value) -> Result<Value> {
    if action == "preferences" {
        let language = data["language"].as_str().unwrap_or(&me.language);
        let theme = data["theme"].as_str().unwrap_or(&me.theme);
        validate_preferences(c, language, theme).await?;
        sqlx::query("UPDATE users SET language=?,theme=? WHERE id=?")
            .bind(language)
            .bind(theme)
            .bind(me.id)
            .execute(&mut *c)
            .await?;
        let new = actor(c, me.id).await?;
        audit(
            c,
            Some(me.id),
            "preferences",
            &format!("user/{}", me.id),
            me,
            &new,
        )
        .await?;
        return Ok(json!(new));
    }
    let (limit, offset) = page(&data);
    if action == "audit" {
        require(me, "audit")?;
        let rows=sqlx::query("SELECT a.*, u.display_name FROM audit a LEFT JOIN users u ON a.actor=u.id ORDER BY a.id DESC LIMIT ? OFFSET ?")
            .bind(limit).bind(offset).fetch_all(c).await?;
        let entries=rows.iter().map(|r| json!({"id":r.get::<i64,_>("id"),"actor":r.get::<Option<String>,_>("display_name"),
            "occurred":r.get::<i64,_>("occurred"),"action":r.get::<String,_>("action"),"subject":r.get::<String,_>("subject"),
            "old":r.get::<Option<String>,_>("old_value"),"new":r.get::<Option<String>,_>("new_value")})).collect::<Vec<_>>();
        return Ok(json!(entries));
    }
    require(me, "users")?;
    match action {
        "role_save" => {
            let mut new: Role = serde_json::from_value(data)?;
            required(&new.name, 64)?;
            check(
                !new.owner
                    && new
                        .permissions
                        .iter()
                        .all(|p| PERMISSIONS.contains(&p.as_str())),
                "denied",
            )?;
            can_manage(me, &new)?;
            let old = if new.id > 0 {
                Some(role(c, new.id).await?)
            } else {
                None
            };
            if retail_mode(c).await? {
                check(
                    !new.permissions
                        .iter()
                        .any(|p| pos_shared::restaurant_permission(p)),
                    "denied",
                )?;
                if let Some(old) = &old {
                    new.permissions.extend(
                        old.permissions
                            .iter()
                            .filter(|p| pos_shared::restaurant_permission(p))
                            .cloned(),
                    );
                }
            }
            let id = if let Some(ref old) = old {
                can_manage(me, old)?;
                check(!old.owner && old.id != me.role.id, "self_edit")?;
                sqlx::query("UPDATE roles SET name=?,permissions=? WHERE id=?")
                    .bind(new.name)
                    .bind(serde_json::to_string(&new.permissions)?)
                    .bind(new.id)
                    .execute(&mut *c)
                    .await?;
                new.id
            } else {
                sqlx::query("INSERT INTO roles(name,permissions) VALUES (?,?)")
                    .bind(new.name)
                    .bind(serde_json::to_string(&new.permissions)?)
                    .execute(&mut *c)
                    .await?
                    .last_insert_rowid()
            };
            let saved = role(c, id).await?;
            audit(
                c,
                Some(me.id),
                "role_save",
                &format!("role/{id}"),
                old,
                &saved,
            )
            .await?;
            Ok(json!(saved))
        }
        "access" => {
            let users=sqlx::query("SELECT u.*,u.password_hash <> '' AS has_password,r.name AS role_name,r.permissions,r.owner
                FROM users u JOIN roles r ON r.id=u.role_id ORDER BY u.id LIMIT ? OFFSET ?")
                .bind(limit).bind(offset).fetch_all(&mut *c).await?.iter().map(actor_from).collect::<Result<Vec<_>>>()?;
            let roles = sqlx::query(
                "SELECT id AS role_id,name AS role_name,permissions,owner FROM roles ORDER BY id",
            )
            .fetch_all(c)
            .await?
            .iter()
            .map(role_from)
            .collect::<Result<Vec<_>>>()?;
            Ok(json!({"users":users,"roles":roles}))
        }
        _ => Err(Error::Code("invalid")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inactivity_locks_the_native_session_until_reauthentication() {
        let mut session = Session::default();
        session.sign_in(9);
        session.last_input = Some(Instant::now() - Duration::from_secs(61));
        session.expire(2);
        assert_eq!(session.active().unwrap(), 9);
        session.expire(1);
        assert!(matches!(session.active(), Err(Error::Code("locked"))));
        session.expire(30);
        assert!(session.active().is_err());
        session.sign_in(9);
        assert_eq!(session.active().unwrap(), 9);
    }
}
