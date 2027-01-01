use crate::{error, journal_error, now};
use core_contracts::{CoreError, EventEnvelope};
use core_domain::{
    EngineFamily, ErrorCode, IdentitySeed, LaunchId, OperationId, OperationState, PackageDigest,
    ProfileId, RequestId, SessionId, SessionLifecycle,
};
use core_identity::DerivationRevision;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use uuid::Uuid;

#[derive(Debug)]
pub struct Journal {
    db: Mutex<Connection>,
    event_retention: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileRecord {
    pub id: ProfileId,
    pub engine: core_domain::EngineFamily,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub format: String,
    pub owner: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdatePolicyRecord {
    pub engine_family: EngineFamily,
    pub automatic_updates: bool,
    pub active_digest: Option<PackageDigest>,
    pub previous_digest: Option<PackageDigest>,
    pub last_checked_utc: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SessionRecord {
    pub id: SessionId,
    pub profile: ProfileId,
    pub launch: LaunchId,
    pub engine: core_domain::EngineFamily,
    pub package: PackageDigest,
    pub lifecycle: SessionLifecycle,
    pub lifetime: core_domain::LifetimePolicy,
    pub pid: Option<u32>,
    pub nonce: String,
    pub endpoint: String,
    pub config: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct OperationRecord {
    pub id: OperationId,
    pub session: SessionId,
    pub state: OperationState,
    pub result: Option<Value>,
    pub failure: Option<CoreError>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS profiles (
 profile_id TEXT PRIMARY KEY, engine_family TEXT NOT NULL, canonical_data_dir TEXT NOT NULL UNIQUE,
 canonical_cache_dir TEXT NOT NULL UNIQUE, native_profile_format TEXT NOT NULL,
 owner_principal TEXT NOT NULL, created_at_utc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS profile_identities (
 profile_id TEXT PRIMARY KEY REFERENCES profiles(profile_id), identity_seed TEXT NOT NULL,
 derivation_revision INTEGER NOT NULL CHECK(derivation_revision > 0), created_at_utc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS admissions (
 profile_id TEXT PRIMARY KEY REFERENCES profiles(profile_id), canonical_data_dir TEXT NOT NULL UNIQUE,
 session_id TEXT NOT NULL UNIQUE REFERENCES sessions(session_id), launch_id TEXT NOT NULL UNIQUE,
 lease_nonce TEXT NOT NULL, package_digest TEXT NOT NULL, admitted_at_utc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS idempotency_keys (
 principal TEXT NOT NULL, operation TEXT NOT NULL, request_id TEXT NOT NULL,
 operation_id TEXT NOT NULL REFERENCES operations(operation_id), session_id TEXT NOT NULL REFERENCES sessions(session_id),
 response_json TEXT NOT NULL, created_at_utc TEXT NOT NULL, PRIMARY KEY(principal, operation, request_id));
CREATE TABLE IF NOT EXISTS operations (
 operation_id TEXT PRIMARY KEY, request_id TEXT NOT NULL, principal TEXT NOT NULL, operation_name TEXT NOT NULL,
 state TEXT NOT NULL, session_id TEXT NOT NULL REFERENCES sessions(session_id), result_json TEXT, error_json TEXT,
 created_at_utc TEXT NOT NULL, updated_at_utc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sessions (
 session_id TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES profiles(profile_id), launch_id TEXT NOT NULL UNIQUE,
 engine_family TEXT NOT NULL, package_digest TEXT NOT NULL, lifecycle TEXT NOT NULL, lifetime_policy TEXT NOT NULL,
 worker_pid INTEGER, worker_nonce TEXT NOT NULL, worker_endpoint TEXT NOT NULL, effective_config_json TEXT NOT NULL,
 created_at_utc TEXT NOT NULL, updated_at_utc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS events (
 seq INTEGER PRIMARY KEY AUTOINCREMENT, event_id TEXT NOT NULL UNIQUE, kind TEXT NOT NULL,
 session_id TEXT NOT NULL REFERENCES sessions(session_id), operation_id TEXT REFERENCES operations(operation_id),
 payload_json TEXT NOT NULL, emitted_at_utc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS themes (
 principal TEXT NOT NULL, target TEXT NOT NULL, value_json TEXT NOT NULL, PRIMARY KEY(principal,target));
CREATE TABLE IF NOT EXISTS update_policies (
 engine_family TEXT PRIMARY KEY, automatic_updates INTEGER NOT NULL, active_digest TEXT,
 previous_digest TEXT, last_checked_utc TEXT);
CREATE TABLE IF NOT EXISTS profile_snapshots (
 snapshot_id TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES profiles(profile_id),
 principal TEXT NOT NULL, manifest_path TEXT NOT NULL, created_at_utc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS package_events (
 id INTEGER PRIMARY KEY, kind TEXT NOT NULL, engine_family TEXT NOT NULL,
 active_digest TEXT, emitted_at_utc TEXT NOT NULL);";

impl Journal {
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        Self::open_with_retention(path, 1024)
    }

    pub fn open_with_retention(path: &Path, retained_events: u32) -> Result<Self, CoreError> {
        if retained_events == 0 {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "Event retention must be nonzero.",
            ));
        }
        let db = sql(Connection::open(path))?;
        sql(db.busy_timeout(Duration::from_secs(5)))?;
        sql(db.pragma_update(None, "journal_mode", "WAL"))?;
        sql(db.pragma_update(None, "foreign_keys", true))?;
        sql(db.pragma_update(None, "synchronous", "FULL"))?;
        sql(db.execute_batch(SCHEMA))?;
        Ok(Self {
            db: Mutex::new(db),
            event_retention: retained_events,
        })
    }

    pub(crate) fn write<T>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        let mut db = self.db.lock().map_err(|_| journal_error())?;
        let tx = sql(db.transaction_with_behavior(TransactionBehavior::Immediate))?;
        let result = f(&tx)?;
        sql(tx.commit())?;
        Ok(result)
    }

    pub(crate) fn read<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        let db = self.db.lock().map_err(|_| journal_error())?;
        f(&db)
    }

    pub(crate) fn profile_identity(
        &self,
        id: &ProfileId,
    ) -> Result<Option<(IdentitySeed, DerivationRevision)>, CoreError> {
        self.read(|db| read_profile_identity(db, id))
    }

    pub(crate) fn ensure_profile_identity(
        &self,
        profile_id: &ProfileId,
        requested_seed: &IdentitySeed,
        requested_revision: u32,
    ) -> Result<(IdentitySeed, DerivationRevision), CoreError> {
        self.write(|tx| {
            if let Some(identity) = read_profile_identity(tx, profile_id)? {
                return Ok(identity);
            }
            let revision = DerivationRevision::new(requested_revision.max(1))?;
            sql(tx.execute(
                "INSERT INTO profile_identities VALUES (?1,?2,?3,?4)",
                params![
                    profile_id.as_str(),
                    requested_seed.as_hex(),
                    revision.value(),
                    now()
                ],
            ))?;
            Ok((requested_seed.clone(), revision))
        })
    }

    pub(crate) fn profile(
        &self,
        id: &ProfileId,
        principal: &str,
    ) -> Result<ProfileRecord, CoreError> {
        self.read(|db| {
            let profile = sql(db.query_row("SELECT profile_id, engine_family, canonical_data_dir, canonical_cache_dir, native_profile_format, owner_principal FROM profiles WHERE profile_id=?1", [id.as_str()], profile_row).optional())?;
            match profile {
                Some(profile) if profile.owner == principal => Ok(profile),
                Some(_) => Err(error(ErrorCode::AuthorizationDenied, "Profile access was denied.")),
                None => Err(error(ErrorCode::InvalidConfiguration, "The profile is not registered.")),
            }
        })
    }

    pub fn profiles(&self, owner: Option<&str>) -> Result<Vec<ProfileRecord>, CoreError> {
        self.read(|db| {
            let mut stmt = sql(db.prepare("SELECT profile_id, engine_family, canonical_data_dir, canonical_cache_dir, native_profile_format, owner_principal FROM profiles WHERE (?1 IS NULL OR owner_principal=?1) ORDER BY profile_id"))?;
            let rows = sql(stmt.query_map([owner], profile_row))?;
            sql(rows.collect())
        })
    }

    pub fn record_profile_snapshot(
        &self,
        profile_id: &ProfileId,
        principal: &str,
        snapshot_id: &str,
        manifest: &Path,
    ) -> Result<(), CoreError> {
        self.write(|tx| {
            let count = sql(tx.execute("INSERT INTO profile_snapshots SELECT ?1,profile_id,owner_principal,?2,?3 FROM profiles WHERE profile_id=?4 AND owner_principal=?5", params![snapshot_id, path(manifest)?, now(), profile_id.as_str(), principal]))?;
            if count != 1 { return Err(error(ErrorCode::AuthorizationDenied, "Profile access was denied.")); }
            Ok(())
        })
    }

    pub fn update_policy(
        &self,
        engine_family: EngineFamily,
    ) -> Result<UpdatePolicyRecord, CoreError> {
        Ok(self
            .stored_update_policy(engine_family)?
            .unwrap_or(UpdatePolicyRecord {
                engine_family,
                automatic_updates: true,
                active_digest: None,
                previous_digest: None,
                last_checked_utc: None,
            }))
    }

    pub(crate) fn stored_update_policy(
        &self,
        engine_family: EngineFamily,
    ) -> Result<Option<UpdatePolicyRecord>, CoreError> {
        self.read(|db| {
            sql(db.query_row("SELECT automatic_updates,active_digest,previous_digest,last_checked_utc FROM update_policies WHERE engine_family=?1", [tag(&engine_family)?], |row| Ok(UpdatePolicyRecord {
                engine_family,
                automatic_updates: row.get(0)?,
                active_digest: row.get::<_, Option<String>>(1)?.map(|value| value.parse()).transpose().map_err(conversion)?,
                previous_digest: row.get::<_, Option<String>>(2)?.map(|value| value.parse()).transpose().map_err(conversion)?,
                last_checked_utc: row.get(3)?,
            })).optional())
        })
    }

    pub fn upsert_update_policy(&self, record: &UpdatePolicyRecord) -> Result<(), CoreError> {
        self.save_update_policy(record, None)
    }

    pub(crate) fn save_update_policy(
        &self,
        record: &UpdatePolicyRecord,
        event: Option<&str>,
    ) -> Result<(), CoreError> {
        self.write(|tx| {
            let engine = tag(&record.engine_family)?;
            let active = record.active_digest.as_ref().map(PackageDigest::as_str);
            sql(tx.execute("INSERT INTO update_policies VALUES (?1,?2,?3,?4,?5) ON CONFLICT(engine_family) DO UPDATE SET automatic_updates=excluded.automatic_updates,active_digest=excluded.active_digest,previous_digest=excluded.previous_digest,last_checked_utc=excluded.last_checked_utc", params![engine, record.automatic_updates, active, record.previous_digest.as_ref().map(PackageDigest::as_str), record.last_checked_utc]))?;
            if let Some(kind) = event {
                sql(tx.execute("INSERT INTO package_events (kind,engine_family,active_digest,emitted_at_utc) VALUES (?1,?2,?3,?4)", params![kind,engine, active, now()]))?;
            }
            Ok(())
        })
    }

    pub(crate) fn recent_event_count(&self, principal: &str) -> Result<u64, CoreError> {
        self.read(|db| {
            let count = sql(db.query_row("SELECT COUNT(*) FROM events e JOIN sessions s ON e.session_id=s.session_id JOIN profiles p ON s.profile_id=p.profile_id WHERE p.owner_principal=?1", [principal], |row| row.get::<_, i64>(0)))?;
            u64::try_from(count).map_err(|_| journal_error())
        })
    }

    pub(crate) fn profile_unscoped(&self, id: &ProfileId) -> Result<ProfileRecord, CoreError> {
        self.read(|db| sql(db.query_row("SELECT profile_id, engine_family, canonical_data_dir, canonical_cache_dir, native_profile_format, owner_principal FROM profiles WHERE profile_id=?1", [id.as_str()], profile_row)))
    }

    pub(crate) fn register(
        &self,
        mut profile: ProfileRecord,
        prepare: impl FnOnce(&Path, &Path) -> Result<(PathBuf, PathBuf), CoreError>,
    ) -> Result<ProfileRecord, CoreError> {
        self.write(|tx| {
            // Reject already-owned paths before changing the filesystem. Keep the
            // immediate transaction across preparation so another daemon registration
            // cannot interleave between the ownership check and insert.
            registration_exists(tx, &profile)?;
            let (data, cache) = prepare(&profile.data, &profile.cache)?;
            profile.data = data;
            profile.cache = cache;
            // Recheck the actual canonical paths, not just the preflight resolution.
            if registration_exists(tx, &profile)? {
                return Ok(profile);
            }
            sql(tx.execute("INSERT INTO profiles VALUES (?1,?2,?3,?4,?5,?6,?7)", params![profile.id.as_str(), tag(&profile.engine)?, path(&profile.data)?, path(&profile.cache)?, profile.format, profile.owner, now()]))?;
            Ok(profile)
        })
    }

    pub fn session_effective_config(
        &self,
        id: &SessionId,
    ) -> Result<Option<core_domain::EffectiveConfig>, CoreError> {
        let row = self.read(|db| {
            sql(db
                .query_row(
                    &format!("{SESSION_QUERY} WHERE session_id=?1"),
                    [id.as_str()],
                    session_row,
                )
                .optional())
        })?;
        row.map(|session| serde_json::from_value(session.config).map_err(|_| journal_error()))
            .transpose()
    }

    pub(crate) fn session(&self, id: &SessionId) -> Result<SessionRecord, CoreError> {
        self.read(|db| {
            sql(db
                .query_row(
                    &format!("{SESSION_QUERY} WHERE session_id=?1"),
                    [id.as_str()],
                    session_row,
                )
                .optional())?
            .ok_or_else(|| {
                error(
                    ErrorCode::InvalidConfiguration,
                    "The session is not registered.",
                )
            })
        })
    }

    pub(crate) fn sessions(
        &self,
        principal: Option<&str>,
    ) -> Result<Vec<SessionRecord>, CoreError> {
        self.read(|db| {
            let query = format!("{SESSION_QUERY} WHERE (?1 IS NULL OR profile_id IN (SELECT profile_id FROM profiles WHERE owner_principal=?1)) ORDER BY created_at_utc, session_id");
            let mut statement = sql(db.prepare(&query))?;
            let mapped = sql(statement.query_map([principal], session_row))?;
            sql(mapped.collect())
        })
    }

    pub(crate) fn update_session(
        &self,
        session: &SessionRecord,
        release: bool,
    ) -> Result<(), CoreError> {
        self.write(|tx| {
            sql(tx.execute("UPDATE sessions SET lifecycle=?2,worker_pid=?3,updated_at_utc=?4 WHERE session_id=?1", params![session.id.as_str(), tag(&session.lifecycle)?, session.pid, now()]))?;
            if release {
                sql(tx.execute("DELETE FROM admissions WHERE session_id=?1", [session.id.as_str()]))?;
            }
            self.append_event(tx, session, None)
        })
    }

    pub(crate) fn update_worker(&self, session: &SessionRecord) -> Result<(), CoreError> {
        self.write(|tx| {
            sql(tx.execute("UPDATE sessions SET lifecycle=?2,worker_pid=?3,worker_endpoint=?4,updated_at_utc=?5 WHERE session_id=?1", params![session.id.as_str(),tag(&session.lifecycle)?,session.pid,session.endpoint,now()]))?;
            self.append_event(tx, session, None)
        })
    }

    pub(crate) fn set_theme(
        &self,
        principal: &str,
        target: &str,
        theme: &core_domain::ChromeTheme,
    ) -> Result<(), CoreError> {
        self.write(|tx| {
            sql(tx.execute("INSERT INTO themes VALUES (?1,?2,?3) ON CONFLICT(principal,target) DO UPDATE SET value_json=excluded.value_json", params![principal,target,encode(theme)?]))?;
            Ok(())
        })
    }

    pub(crate) fn append_event(
        &self,
        tx: &Transaction<'_>,
        session: &SessionRecord,
        operation: Option<&OperationId>,
    ) -> Result<(), CoreError> {
        let payload = serde_json::json!({"lifecycle":session.lifecycle});
        sql(tx.execute("INSERT INTO events (event_id,kind,session_id,operation_id,payload_json,emitted_at_utc) VALUES (?1,?2,?3,?4,?5,?6)", params![Uuid::new_v4().to_string(), "session.lifecycle", session.id.as_str(), operation.map(OperationId::as_str), encode(&payload)?, now()]))?;
        sql(tx.execute(
            "DELETE FROM events WHERE seq <= (SELECT MAX(seq) FROM events) - ?1",
            [self.event_retention],
        ))?;
        Ok(())
    }

    pub fn events_after(
        &self,
        principal: &str,
        stream: &str,
        after: Option<u64>,
    ) -> Result<Vec<EventEnvelope>, CoreError> {
        if stream != "sessions" {
            return Err(error(
                ErrorCode::InvalidConfiguration,
                "The event stream is unknown.",
            ));
        }
        self.read(|db| {
            let oldest: Option<i64> = sql(db.query_row("SELECT MIN(seq) FROM events", [], |row| row.get(0)))?;
            let oldest = oldest.map(u64::try_from).transpose().map_err(|_| journal_error())?;
            if let (Some(oldest), Some(after)) = (oldest, after)
                && after < oldest.saturating_sub(1) {
                let mut err = error(ErrorCode::EventCursorExpired, "The event cursor has expired. Inspect current state before resuming.");
                err.safe_details.insert("earliest_available_sequence".into(), oldest.to_string());
                return Err(err);
            }
            let after = i64::try_from(after.unwrap_or_default()).map_err(|_| error(ErrorCode::InvalidConfiguration, "The event cursor is out of range."))?;
            let mut stmt = sql(db.prepare("SELECT e.seq,e.session_id,e.operation_id,e.payload_json FROM events e JOIN sessions s ON e.session_id=s.session_id JOIN profiles p ON s.profile_id=p.profile_id WHERE p.owner_principal=?1 AND e.seq>?2 ORDER BY e.seq LIMIT 64"))?;
            let mapped = sql(stmt.query_map(params![principal,after], |row| Ok(EventEnvelope {
                kind: core_contracts::EventKind::Event,
                namespace: core_contracts::NCB_NAMESPACE.into(), wire_major: core_contracts::NCB_WIRE_MAJOR,
                stream_id: stream.into(), sequence: sequence_at(row)?, session_id: Some(id_at(row, 1)?),
                operation_id: row.get::<_, Option<String>>(2)?.map(|s| s.parse()).transpose().map_err(conversion)?, event: decode_at(row, 3)?,
            })))?;
            sql(mapped.collect())
        })
    }
}

const SESSION_QUERY: &str = "SELECT session_id,profile_id,launch_id,engine_family,package_digest,lifecycle,lifetime_policy,worker_pid,worker_nonce,worker_endpoint,effective_config_json FROM sessions";
fn session_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRecord> {
    Ok(SessionRecord {
        id: id_at(row, 0)?,
        profile: id_at(row, 1)?,
        launch: id_at(row, 2)?,
        engine: decode_at(row, 3)?,
        package: id_at(row, 4)?,
        lifecycle: decode_at(row, 5)?,
        lifetime: decode_at(row, 6)?,
        pid: row.get(7)?,
        nonce: row.get(8)?,
        endpoint: row.get(9)?,
        config: decode_at(row, 10)?,
    })
}

fn read_profile_identity(
    db: &Connection,
    id: &ProfileId,
) -> Result<Option<(IdentitySeed, DerivationRevision)>, CoreError> {
    let entry = sql(db
        .query_row(
            "SELECT identity_seed, derivation_revision FROM profile_identities WHERE profile_id=?1",
            [id.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
        )
        .optional())?;
    entry
        .map(|(seed, revision)| {
            Ok((
                IdentitySeed::parse(seed).map_err(|_| journal_error())?,
                DerivationRevision::new(revision).map_err(|_| journal_error())?,
            ))
        })
        .transpose()
}

fn profile_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProfileRecord> {
    Ok(ProfileRecord {
        id: id_at(row, 0)?,
        engine: decode_at(row, 1)?,
        data: PathBuf::from(row.get::<_, String>(2)?),
        cache: PathBuf::from(row.get::<_, String>(3)?),
        format: row.get(4)?,
        owner: row.get(5)?,
    })
}

pub(crate) fn id_at<T>(row: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<T>
where
    T: std::str::FromStr,
    T::Err: std::error::Error + Send + Sync + 'static,
{
    row.get::<_, String>(at)?.parse().map_err(conversion)
}

pub(crate) fn decode_at<T: DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    at: usize,
) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(at)?).map_err(conversion)
}

pub(crate) fn optional_json_at<T: DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    at: usize,
) -> rusqlite::Result<Option<T>> {
    row.get::<_, Option<String>>(at)?
        .map(|text| serde_json::from_str(&text).map_err(conversion))
        .transpose()
}

fn conversion(e: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
}

pub(crate) fn sql<T>(value: rusqlite::Result<T>) -> Result<T, CoreError> {
    value.map_err(|_| journal_error())
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Result<String, CoreError> {
    serde_json::to_string(value).map_err(|_| journal_error())
}

pub(crate) fn tag<T: Serialize>(value: &T) -> Result<String, CoreError> {
    encode(value)
}

pub(crate) fn path(value: &Path) -> Result<&str, CoreError> {
    value.to_str().ok_or_else(|| {
        error(
            ErrorCode::InvalidConfiguration,
            "Storage must have a UTF-8 path.",
        )
    })
}

fn registration_exists(db: &Connection, profile: &ProfileRecord) -> Result<bool, CoreError> {
    let mut statement = sql(db.prepare("SELECT profile_id, engine_family, canonical_data_dir, canonical_cache_dir, native_profile_format, owner_principal FROM profiles"))?;
    let mut found = sql(statement.query([]))?;
    while let Some(row) = sql(found.next())? {
        let existing = sql(profile_row(row))?;
        if existing.id == profile.id
            && existing.owner == profile.owner
            && existing.engine == profile.engine
            && existing.data == profile.data
            && existing.cache == profile.cache
        {
            return Ok(true);
        }
        if existing.id == profile.id
            || [&existing.data, &existing.cache].into_iter().any(|a| {
                [&profile.data, &profile.cache]
                    .into_iter()
                    .any(|b| overlaps(a, b))
            })
        {
            return Err(error(
                ErrorCode::OwnershipConflict,
                "The profile or native storage is already registered.",
            ));
        }
    }
    Ok(false)
}

pub(crate) fn overlaps(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let a = PathBuf::from(a.to_string_lossy().to_lowercase());
        let b = PathBuf::from(b.to_string_lossy().to_lowercase());
        a.starts_with(&b) || b.starts_with(&a)
    }
    #[cfg(not(windows))]
    {
        a.starts_with(b) || b.starts_with(a)
    }
}

pub(crate) fn persist_launch(
    tx: &Transaction<'_>,
    profile: &ProfileRecord,
    session: &SessionRecord,
    operation: &OperationRecord,
    request: &RequestId,
) -> Result<(), CoreError> {
    let conflicts: bool = sql(tx.query_row("SELECT EXISTS(SELECT 1 FROM admissions WHERE profile_id=?1 OR canonical_data_dir=?2) OR EXISTS(SELECT 1 FROM sessions WHERE launch_id=?3)", params![profile.id.as_str(),path(&profile.data)?,session.launch.as_str()], |row| row.get(0)))?;
    if conflicts {
        return Err(error(
            ErrorCode::OwnershipConflict,
            "A session already owns this profile or launch identity.",
        ));
    }
    let timestamp = now();
    sql(tx.execute(
        "INSERT INTO sessions VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",
        params![
            session.id.as_str(),
            profile.id.as_str(),
            session.launch.as_str(),
            tag(&session.engine)?,
            session.package.as_str(),
            tag(&session.lifecycle)?,
            tag(&session.lifetime)?,
            session.pid,
            session.nonce,
            session.endpoint,
            encode(&session.config)?,
            timestamp
        ],
    ))?;
    sql(tx.execute(
        "INSERT INTO admissions VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            profile.id.as_str(),
            path(&profile.data)?,
            session.id.as_str(),
            session.launch.as_str(),
            session.nonce,
            session.package.as_str(),
            timestamp
        ],
    ))?;
    persist_operation(tx, operation, request, &profile.owner, "session.launch")
}

pub(crate) fn persist_operation(
    tx: &Transaction<'_>,
    operation: &OperationRecord,
    request: &RequestId,
    principal: &str,
    kind: &str,
) -> Result<(), CoreError> {
    let timestamp = now();
    sql(tx.execute(
        "INSERT INTO operations VALUES (?1,?2,?3,?4,?5,?6,NULL,NULL,?7,?7)",
        params![
            operation.id.as_str(),
            request.as_str(),
            principal,
            kind,
            tag(&operation.state)?,
            operation.session.as_str(),
            timestamp
        ],
    ))?;
    sql(tx.execute(
        "INSERT INTO idempotency_keys VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![
            principal,
            kind,
            request.as_str(),
            operation.id.as_str(),
            operation.session.as_str(),
            encode(operation)?,
            timestamp
        ],
    ))?;
    Ok(())
}

fn sequence_at(row: &rusqlite::Row<'_>) -> rusqlite::Result<u64> {
    let seq: i64 = row.get(0)?;
    u64::try_from(seq).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, seq))
}
