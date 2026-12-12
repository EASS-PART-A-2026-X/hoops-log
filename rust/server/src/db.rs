//! The database: SQLite (rusqlite) or PostgreSQL (postgres), with the same tables as the Python backend
//! (`account`, `auth_token`, `shot`, `chatline`), so the two servers can share a database. The PostgreSQL
//! schema is the one SQLModel creates for the backend (compared by `rust/equiv/run_postgres_gate.sh`).

use std::fmt;
use std::time::Duration;

use postgres::config::SslMode;
use postgres::error::SqlState;
use rusqlite::{Connection, OptionalExtension, params};
use tokio_postgres_rustls::MakeRustlsConnect;

pub struct User {
    pub id: i64,
    pub email: String,
    pub username: String,
    pub password_hash: String,
}

pub struct ShotRow {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub made: bool,
    pub game_date: String,
    pub note: String,
    pub player: String,
    pub owner_id: Option<i64>,
}


/// One open database. A Postgres one remembers its address, to reconnect when the server dropped it.
pub enum Db {
    Sqlite(Connection),
    Postgres(Box<postgres::Client>, String),
}

#[derive(Debug)]
pub enum DbError {
    Sqlite(rusqlite::Error),
    Postgres(postgres::Error),
    /// Connecting took too long as a whole (the driver's own timeout covers only the TCP connect).
    Unreachable,
}

/// An error with every cause behind it: the Postgres driver's own text is only "error connecting to server".
pub fn causes(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut cause = e.source();
    while let Some(c) = cause {
        // from the database server only the message and code: its DETAIL can quote a whole row, password hash too
        text = match c.downcast_ref::<postgres::error::DbError>() {
            Some(db) => format!("{text}: {} (SQLSTATE {})", db.message(), db.code().code()),
            None => format!("{text}: {c}"),
        };
        cause = c.source();
    }
    text
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbError::Sqlite(e) => write!(f, "{e}"),
            DbError::Postgres(e) => f.write_str(&causes(e)),
            DbError::Unreachable => write!(f, "the database did not answer within {} seconds", CONNECT_LIMIT.as_secs()),
        }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Sqlite(e)
    }
}

impl From<postgres::Error> for DbError {
    fn from(e: postgres::Error) -> Self {
        DbError::Postgres(e)
    }
}

pub type Result<T> = std::result::Result<T, DbError>;

pub fn open(path: &str) -> Result<Db> {
    // no URI mode: the address is a plain file name, never a `file:` address with options
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_CREATE | rusqlite::OpenFlags::SQLITE_OPEN_FULL_MUTEX;
    let conn = if path == ":memory:" { Connection::open_in_memory()? } else { Connection::open_with_flags(path, flags)? };
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS account (
            id INTEGER NOT NULL PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            username TEXT NOT NULL,
            username_key TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            created_at TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS auth_token (
            id INTEGER NOT NULL PRIMARY KEY,
            token_hash TEXT NOT NULL UNIQUE,
            user_id INTEGER NOT NULL REFERENCES account(id),
            created_at TEXT NOT NULL,
            expires_at TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS ix_auth_token_user_id ON auth_token (user_id);
         CREATE TABLE IF NOT EXISTS shot (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            x REAL NOT NULL, y REAL NOT NULL, made INTEGER NOT NULL,
            game_date TEXT NOT NULL, note TEXT NOT NULL, player TEXT NOT NULL,
            owner_id INTEGER REFERENCES account(id));
         CREATE INDEX IF NOT EXISTS ix_shot_owner_id ON shot (owner_id);
         CREATE TABLE IF NOT EXISTS chatline (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            player_key TEXT NOT NULL, role TEXT NOT NULL, text TEXT NOT NULL, created_at TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS ix_chatline_player_key ON chatline (player_key);",
    )?;
    Ok(Db::Sqlite(conn))
}

const POSTGRES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS account (
        id SERIAL PRIMARY KEY,
        email VARCHAR NOT NULL,
        username VARCHAR NOT NULL,
        username_key VARCHAR NOT NULL,
        password_hash VARCHAR NOT NULL,
        created_at TIMESTAMPTZ NOT NULL);
    CREATE UNIQUE INDEX IF NOT EXISTS ix_account_email ON account (email);
    CREATE UNIQUE INDEX IF NOT EXISTS ix_account_username_key ON account (username_key);
    CREATE TABLE IF NOT EXISTS auth_token (
        id SERIAL PRIMARY KEY,
        token_hash VARCHAR NOT NULL,
        user_id INTEGER NOT NULL REFERENCES account(id),
        created_at TIMESTAMPTZ NOT NULL,
        expires_at TIMESTAMPTZ NOT NULL);
    CREATE UNIQUE INDEX IF NOT EXISTS ix_auth_token_token_hash ON auth_token (token_hash);
    CREATE INDEX IF NOT EXISTS ix_auth_token_user_id ON auth_token (user_id);
    CREATE TABLE IF NOT EXISTS shot (
        x DOUBLE PRECISION NOT NULL,
        y DOUBLE PRECISION NOT NULL,
        made BOOLEAN NOT NULL,
        game_date DATE NOT NULL,
        note VARCHAR(200) NOT NULL,
        player VARCHAR(50) NOT NULL,
        id SERIAL PRIMARY KEY,
        owner_id INTEGER REFERENCES account(id));
    ALTER TABLE shot ADD COLUMN IF NOT EXISTS owner_id INTEGER REFERENCES account(id);
    CREATE INDEX IF NOT EXISTS ix_shot_owner_id ON shot (owner_id);
    CREATE TABLE IF NOT EXISTS chatline (
        id SERIAL PRIMARY KEY,
        player_key VARCHAR(200) NOT NULL,
        role VARCHAR(4) NOT NULL,
        text VARCHAR NOT NULL,
        created_at TIMESTAMPTZ NOT NULL);
    CREATE INDEX IF NOT EXISTS ix_chatline_player_key ON chatline (player_key);";

/// The longest one connection attempt may take, handshake and login included.
const CONNECT_LIMIT: Duration = Duration::from_secs(15);
/// The longest the check before a query waits for an answer.
const PING_LIMIT: Duration = Duration::from_secs(5);

/// Is every address the configuration can connect to on this machine?
pub fn is_local(config: &postgres::Config) -> bool {
    let hosts = config.get_hosts().iter().all(|h| match h {
        postgres::config::Host::Tcp(name) => matches!(name.as_str(), "localhost" | "127.0.0.1" | "::1"),
        #[cfg(unix)]
        postgres::config::Host::Unix(_) => true,
    });
    // `hostaddr` sends the connection somewhere else than `host` says
    hosts && config.get_hostaddrs().iter().all(|a| a.is_loopback())
}

fn configuration(url: &str) -> Result<postgres::Config> {
    let mut config: postgres::Config = url.parse()?;
    if !is_local(&config) {
        // never in plain text across a network, whatever the address says (the default, `prefer`, would)
        config.ssl_mode(SslMode::Require);
    }
    // a connection dropped without a word must be noticed in seconds, not after the system's own long wait
    config.connect_timeout(CONNECT_LIMIT);
    config.tcp_user_timeout(Duration::from_secs(30));
    config.keepalives_idle(Duration::from_secs(30));
    Ok(config)
}

fn connect(url: &str) -> Result<postgres::Client> {
    let config = configuration(url)?;
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let tls = rustls::ClientConfig::builder_with_provider(rustls::crypto::aws_lc_rs::default_provider().into())
        .with_safe_default_protocol_versions()
        .expect("the provider supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    // on its own thread, so that a server that accepts the connection and then says nothing cannot hold us
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(config.connect(MakeRustlsConnect::new(tls)));
    });
    Ok(receive.recv_timeout(CONNECT_LIMIT).map_err(|_| DbError::Unreachable)??)
}

/// Open a Postgres database and make the tables that are missing. Call it outside an async context.
pub fn open_postgres(url: &str) -> Result<Db> {
    let mut client = connect(url)?;
    client.batch_execute(POSTGRES_SCHEMA)?;
    Ok(Db::Postgres(Box::new(client), url.to_string()))
}

impl Db {
    /// Make sure the connection still works before using it: a hosted database that sleeps when idle drops
    /// it (the Python backend does the same with `pool_pre_ping`). SQLite needs nothing.
    pub fn ready(&mut self) -> Result<()> {
        if let Db::Postgres(client, url) = self {
            if client.is_closed() || client.is_valid(PING_LIMIT).is_err() {
                let old = std::mem::replace(&mut **client, connect(url)?);
                // dropping a client waits for its connection to finish, which a silent one never does:
                // that must not happen here, under the lock every request needs
                std::thread::spawn(move || drop(old));
            }
        }
        Ok(())
    }
}

fn user_from(row: &rusqlite::Row) -> rusqlite::Result<User> {
    Ok(User { id: row.get(0)?, email: row.get(1)?, username: row.get(2)?, password_hash: row.get(3)? })
}

fn pg_user(row: &postgres::Row) -> Result<User> {
    Ok(User { id: row.try_get::<_, i32>(0)?.into(), email: row.try_get(1)?, username: row.try_get(2)?, password_hash: row.try_get(3)? })
}

const USER_COLUMNS: &str = "id, email, username, password_hash";

pub fn user_by_email(db: &mut Db, email: &str) -> Result<Option<User>> {
    match db {
        Db::Sqlite(c) => Ok(c.query_row(&format!("SELECT {USER_COLUMNS} FROM account WHERE email = ?1"), [email], user_from).optional()?),
        Db::Postgres(c, _) => c.query_opt(&format!("SELECT {USER_COLUMNS} FROM account WHERE email = $1"), &[&email])?.as_ref().map(pg_user).transpose(),
    }
}

pub fn user_by_key(db: &mut Db, key: &str) -> Result<Option<User>> {
    match db {
        Db::Sqlite(c) => Ok(c.query_row(&format!("SELECT {USER_COLUMNS} FROM account WHERE username_key = ?1"), [key], user_from).optional()?),
        Db::Postgres(c, _) => c.query_opt(&format!("SELECT {USER_COLUMNS} FROM account WHERE username_key = $1"), &[&key])?.as_ref().map(pg_user).transpose(),
    }
}

pub fn user_by_id(db: &mut Db, id: i64) -> Result<Option<User>> {
    match db {
        Db::Sqlite(c) => Ok(c.query_row(&format!("SELECT {USER_COLUMNS} FROM account WHERE id = ?1"), [id], user_from).optional()?),
        Db::Postgres(c, _) => c.query_opt(&format!("SELECT {USER_COLUMNS} FROM account WHERE id = $1::bigint"), &[&id])?.as_ref().map(pg_user).transpose(),
    }
}

/// Insert an account. Err(true) when the email or the name key is already taken.
pub fn insert_user(db: &mut Db, email: &str, username: &str, key: &str, hash: &str, now: &str) -> std::result::Result<i64, bool> {
    match db {
        Db::Sqlite(c) => match c.execute(
            "INSERT INTO account (email, username, username_key, password_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![email, username, key, hash, now],
        ) {
            Ok(_) => Ok(c.last_insert_rowid()),
            Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => Err(true),
            Err(e) => {
                eprintln!("database error: {e}");
                Err(false)
            }
        },
        Db::Postgres(c, _) => match c.query_one(
            "INSERT INTO account (email, username, username_key, password_hash, created_at) VALUES ($1, $2, $3, $4, $5::text::timestamptz) RETURNING id",
            &[&email, &username, &key, &hash, &now],
        ) {
            Ok(row) => row.try_get::<_, i32>(0).map(i64::from).map_err(|e| {
                eprintln!("database error: {}", causes(&e));
                false
            }),
            Err(e) if e.code() == Some(&SqlState::UNIQUE_VIOLATION) => Err(true),
            Err(e) => {
                eprintln!("database error: {}", causes(&e));
                Err(false)
            }
        },
    }
}

pub const TOKEN_LIFETIME_DAYS: i64 = 7;
pub const MAX_TOKENS_PER_USER: usize = 10;

/// Store a login for `user_id`; expired logins go and the user keeps at most the newest ten.
pub fn insert_token(db: &mut Db, user_id: i64, hash: &str, now: &str, expires: &str) -> Result<()> {
    match db {
        Db::Sqlite(c) => {
            c.execute("INSERT INTO auth_token (token_hash, user_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)", params![hash, user_id, now, expires])?;
            c.execute("DELETE FROM auth_token WHERE user_id = ?1 AND expires_at <= ?2", params![user_id, now])?;
            c.execute(
                "DELETE FROM auth_token WHERE user_id = ?1 AND id NOT IN
                   (SELECT id FROM auth_token WHERE user_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2)",
                params![user_id, MAX_TOKENS_PER_USER as i64],
            )?;
        }
        Db::Postgres(c, _) => {
            let mut tx = c.transaction()?;
            tx.execute(
                "INSERT INTO auth_token (token_hash, user_id, created_at, expires_at) VALUES ($1, $2::bigint, $3::text::timestamptz, $4::text::timestamptz)",
                &[&hash, &user_id, &now, &expires],
            )?;
            tx.execute("DELETE FROM auth_token WHERE user_id = $1::bigint AND expires_at <= $2::text::timestamptz", &[&user_id, &now])?;
            tx.execute(
                "DELETE FROM auth_token WHERE user_id = $1::bigint AND id NOT IN
                   (SELECT id FROM auth_token WHERE user_id = $1::bigint ORDER BY created_at DESC, id DESC LIMIT $2)",
                &[&user_id, &(MAX_TOKENS_PER_USER as i64)],
            )?;
            tx.commit()?;
        }
    }
    Ok(())
}

/// (token row id, user id) of a login that exists and has not expired.
pub fn find_login(db: &mut Db, hash: &str, now: &str) -> Result<Option<(i64, i64)>> {
    match db {
        Db::Sqlite(c) => Ok(c
            .query_row("SELECT id, user_id FROM auth_token WHERE token_hash = ?1 AND expires_at > ?2", params![hash, now], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?),
        Db::Postgres(c, _) => c
            .query_opt("SELECT id, user_id FROM auth_token WHERE token_hash = $1 AND expires_at > $2::text::timestamptz", &[&hash, &now])?
            .map(|r| Ok((r.try_get::<_, i32>(0)?.into(), r.try_get::<_, i32>(1)?.into())))
            .transpose(),
    }
}

pub fn delete_token(db: &mut Db, id: i64) -> Result<()> {
    match db {
        Db::Sqlite(c) => {
            c.execute("DELETE FROM auth_token WHERE id = ?1", [id])?;
        }
        Db::Postgres(c, _) => {
            c.execute("DELETE FROM auth_token WHERE id = $1::bigint", &[&id])?;
        }
    }
    Ok(())
}

fn shot_from(r: &rusqlite::Row) -> rusqlite::Result<ShotRow> {
    Ok(ShotRow { id: r.get(0)?, x: r.get(1)?, y: r.get(2)?, made: r.get::<_, i64>(3)? != 0, game_date: r.get(4)?, note: r.get(5)?, player: r.get(6)?, owner_id: r.get(7)? })
}

fn pg_shot(r: &postgres::Row) -> Result<ShotRow> {
    Ok(ShotRow {
        id: r.try_get::<_, i32>(0)?.into(),
        x: r.try_get(1)?,
        y: r.try_get(2)?,
        made: r.try_get(3)?,
        game_date: r.try_get(4)?,
        note: r.try_get(5)?,
        player: r.try_get(6)?,
        owner_id: r.try_get::<_, Option<i32>>(7)?.map(i64::from),
    })
}

const SHOT_COLUMNS: &str = "id, x, y, made, game_date, note, player, owner_id";
const PG_SHOT_COLUMNS: &str = "id, x, y, made, to_char(game_date, 'YYYY-MM-DD'), note, player, owner_id";

pub fn insert_shot(db: &mut Db, s: &ShotRow) -> Result<i64> {
    match db {
        Db::Sqlite(c) => {
            c.execute(
                "INSERT INTO shot (x, y, made, game_date, note, player, owner_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![s.x, s.y, s.made as i64, s.game_date, s.note, s.player, s.owner_id],
            )?;
            Ok(c.last_insert_rowid())
        }
        Db::Postgres(c, _) => Ok(c
            .query_one(
                "INSERT INTO shot (x, y, made, game_date, note, player, owner_id) VALUES ($1, $2, $3, $4::text::date, $5, $6, $7::bigint) RETURNING id",
                &[&s.x, &s.y, &s.made, &s.game_date, &s.note, &s.player, &s.owner_id],
            )?
            .try_get::<_, i32>(0)?
            .into()),
    }
}

pub fn shot_by_id(db: &mut Db, id: i64) -> Result<Option<ShotRow>> {
    match db {
        Db::Sqlite(c) => Ok(c.query_row(&format!("SELECT {SHOT_COLUMNS} FROM shot WHERE id = ?1"), [id], shot_from).optional()?),
        Db::Postgres(c, _) => c.query_opt(&format!("SELECT {PG_SHOT_COLUMNS} FROM shot WHERE id = $1::bigint"), &[&id])?.as_ref().map(pg_shot).transpose(),
    }
}

pub fn shots_of(db: &mut Db, owner: i64, offset: i64, limit: i64) -> Result<Vec<ShotRow>> {
    match db {
        Db::Sqlite(c) => {
            let mut q = c.prepare(&format!("SELECT {SHOT_COLUMNS} FROM shot WHERE owner_id = ?1 ORDER BY id LIMIT ?2 OFFSET ?3"))?;
            Ok(q.query_map(params![owner, limit, offset], shot_from)?.collect::<rusqlite::Result<_>>()?)
        }
        Db::Postgres(c, _) => c
            .query(&format!("SELECT {PG_SHOT_COLUMNS} FROM shot WHERE owner_id = $1::bigint ORDER BY id LIMIT $2 OFFSET $3"), &[&owner, &limit, &offset])?
            .iter()
            .map(pg_shot)
            .collect(),
    }
}

pub fn all_shots_of(db: &mut Db, owner: i64) -> Result<Vec<ShotRow>> {
    shots_of(db, owner, 0, i64::MAX)
}

pub fn update_shot(db: &mut Db, s: &ShotRow) -> Result<()> {
    match db {
        Db::Sqlite(c) => {
            c.execute("UPDATE shot SET x=?1, y=?2, made=?3, game_date=?4, note=?5 WHERE id=?6", params![s.x, s.y, s.made as i64, s.game_date, s.note, s.id])?;
        }
        Db::Postgres(c, _) => {
            c.execute("UPDATE shot SET x=$1, y=$2, made=$3, game_date=$4::text::date, note=$5 WHERE id=$6::bigint", &[&s.x, &s.y, &s.made, &s.game_date, &s.note, &s.id])?;
        }
    }
    Ok(())
}

pub fn delete_shot(db: &mut Db, id: i64) -> Result<()> {
    match db {
        Db::Sqlite(c) => {
            c.execute("DELETE FROM shot WHERE id = ?1", [id])?;
        }
        Db::Postgres(c, _) => {
            c.execute("DELETE FROM shot WHERE id = $1::bigint", &[&id])?;
        }
    }
    Ok(())
}

// --- the saved conversation with Deni (one per account, text only) -------------------------------------------

/// The newest lines kept for one account; older ones go when new ones come in.
pub const KEEP_LINES: i64 = 100;

/// The saved lines of an account, oldest first (at most the newest `KEEP_LINES`).
pub fn history(db: &mut Db, key: &str) -> Result<Vec<(String, String)>> {
    let mut rows: Vec<(String, String)> = match db {
        Db::Sqlite(c) => {
            let mut q = c.prepare("SELECT role, text FROM chatline WHERE player_key = ?1 ORDER BY id DESC LIMIT ?2")?;
            q.query_map(params![key, KEEP_LINES], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        }
        Db::Postgres(c, _) => c
            .query("SELECT role, text FROM chatline WHERE player_key = $1 ORDER BY id DESC LIMIT $2", &[&key, &KEEP_LINES])?
            .iter()
            .map(|r| Ok((r.try_get(0)?, r.try_get(1)?)))
            .collect::<Result<_>>()?,
    };
    rows.reverse();
    Ok(rows)
}

pub fn forget(db: &mut Db, key: &str) -> Result<()> {
    match db {
        Db::Sqlite(c) => {
            c.execute("DELETE FROM chatline WHERE player_key = ?1", [key])?;
        }
        Db::Postgres(c, _) => {
            c.execute("DELETE FROM chatline WHERE player_key = $1", &[&key])?;
        }
    }
    Ok(())
}

/// Save new lines for an account and keep only the newest `KEEP_LINES`: all of it, or none.
pub fn remember(db: &mut Db, key: &str, lines: &[(&str, &str)], now: &str) -> Result<()> {
    match db {
        Db::Sqlite(c) => {
            let c = c.unchecked_transaction()?;
            for (role, text) in lines {
                c.execute("INSERT INTO chatline (player_key, role, text, created_at) VALUES (?1, ?2, ?3, ?4)", params![key, role, text, now])?;
            }
            c.execute(
                "DELETE FROM chatline WHERE player_key = ?1 AND id < (SELECT MIN(id) FROM (SELECT id FROM chatline WHERE player_key = ?1 ORDER BY id DESC LIMIT ?2))",
                params![key, KEEP_LINES],
            )?;
            c.commit()?;
        }
        Db::Postgres(c, _) => {
            let mut tx = c.transaction()?;
            for (role, text) in lines {
                tx.execute("INSERT INTO chatline (player_key, role, text, created_at) VALUES ($1, $2, $3, $4::text::timestamptz)", &[&key, role, text, &now])?;
            }
            tx.execute(
                "DELETE FROM chatline WHERE player_key = $1 AND id < (SELECT MIN(id) FROM (SELECT id FROM chatline WHERE player_key = $1 ORDER BY id DESC LIMIT $2) AS newest)",
                &[&key, &KEEP_LINES],
            )?;
            tx.commit()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_elsewhere_is_only_reached_with_tls() {
        for weak in ["", "?sslmode=disable", "?sslmode=prefer"] {
            let remote = configuration(&format!("postgresql://u@db.example.com/x{weak}")).unwrap();
            assert_eq!(remote.get_ssl_mode(), SslMode::Require, "{weak}");
        }
        assert_eq!(configuration("postgresql://u@localhost/x?sslmode=disable").unwrap().get_ssl_mode(), SslMode::Disable);
    }

    #[test]
    fn errors_name_their_cause() {
        let e = connect("postgresql://u@127.0.0.1:1/x").err().unwrap().to_string();
        assert!(e.starts_with("error connecting to server: "), "{e}");
    }

    #[test]
    fn both_lines_of_a_chat_are_saved_or_neither() {
        let mut c = open(":memory:").unwrap();
        let Db::Sqlite(raw) = &c else { unreachable!() };
        raw.execute_batch("CREATE TRIGGER no_deni BEFORE INSERT ON chatline WHEN NEW.role = 'deni' BEGIN SELECT RAISE(ABORT, 'full'); END").unwrap();
        assert!(remember(&mut c, "ana", &[("user", "hi"), ("deni", "hello")], "2026-12-08T00:00:00Z").is_err());
        assert!(history(&mut c, "ana").unwrap().is_empty());
    }
}
