//! The database: SQLite through rusqlite, the same tables as the Python backend
//! (`account`, `auth_token`, `shot`, `chatline`), so the two servers could share a file format.

use rusqlite::{Connection, OptionalExtension, params};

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

pub fn open(path: &str) -> rusqlite::Result<Connection> {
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
    Ok(conn)
}

fn user_from(row: &rusqlite::Row) -> rusqlite::Result<User> {
    Ok(User { id: row.get(0)?, email: row.get(1)?, username: row.get(2)?, password_hash: row.get(3)? })
}

const USER_COLUMNS: &str = "id, email, username, password_hash";

pub fn user_by_email(c: &Connection, email: &str) -> rusqlite::Result<Option<User>> {
    c.query_row(&format!("SELECT {USER_COLUMNS} FROM account WHERE email = ?1"), [email], user_from).optional()
}

pub fn user_by_key(c: &Connection, key: &str) -> rusqlite::Result<Option<User>> {
    c.query_row(&format!("SELECT {USER_COLUMNS} FROM account WHERE username_key = ?1"), [key], user_from).optional()
}

pub fn user_by_id(c: &Connection, id: i64) -> rusqlite::Result<Option<User>> {
    c.query_row(&format!("SELECT {USER_COLUMNS} FROM account WHERE id = ?1"), [id], user_from).optional()
}

/// Insert an account. Err(true) when the email or the name key is already taken.
pub fn insert_user(c: &Connection, email: &str, username: &str, key: &str, hash: &str, now: &str) -> Result<i64, bool> {
    match c.execute(
        "INSERT INTO account (email, username, username_key, password_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![email, username, key, hash, now],
    ) {
        Ok(_) => Ok(c.last_insert_rowid()),
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::ConstraintViolation => Err(true),
        Err(_) => Err(false),
    }
}

pub const TOKEN_LIFETIME_DAYS: i64 = 7;
pub const MAX_TOKENS_PER_USER: usize = 10;

/// Store a login for `user_id`; expired logins go and the user keeps at most the newest ten.
pub fn insert_token(c: &Connection, user_id: i64, hash: &str, now: &str, expires: &str) -> rusqlite::Result<()> {
    c.execute("INSERT INTO auth_token (token_hash, user_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)", params![hash, user_id, now, expires])?;
    c.execute("DELETE FROM auth_token WHERE user_id = ?1 AND expires_at <= ?2", params![user_id, now])?;
    c.execute(
        "DELETE FROM auth_token WHERE user_id = ?1 AND id NOT IN
           (SELECT id FROM auth_token WHERE user_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2)",
        params![user_id, MAX_TOKENS_PER_USER as i64],
    )?;
    Ok(())
}

/// (token row id, user id) of a login that exists and has not expired.
pub fn find_login(c: &Connection, hash: &str, now: &str) -> rusqlite::Result<Option<(i64, i64)>> {
    c.query_row("SELECT id, user_id FROM auth_token WHERE token_hash = ?1 AND expires_at > ?2", params![hash, now], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
}

pub fn delete_token(c: &Connection, id: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM auth_token WHERE id = ?1", [id])?;
    Ok(())
}

fn shot_from(r: &rusqlite::Row) -> rusqlite::Result<ShotRow> {
    Ok(ShotRow { id: r.get(0)?, x: r.get(1)?, y: r.get(2)?, made: r.get::<_, i64>(3)? != 0, game_date: r.get(4)?, note: r.get(5)?, player: r.get(6)?, owner_id: r.get(7)? })
}

const SHOT_COLUMNS: &str = "id, x, y, made, game_date, note, player, owner_id";

pub fn insert_shot(c: &Connection, s: &ShotRow) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO shot (x, y, made, game_date, note, player, owner_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![s.x, s.y, s.made as i64, s.game_date, s.note, s.player, s.owner_id],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn shot_by_id(c: &Connection, id: i64) -> rusqlite::Result<Option<ShotRow>> {
    c.query_row(&format!("SELECT {SHOT_COLUMNS} FROM shot WHERE id = ?1"), [id], shot_from).optional()
}

pub fn shots_of(c: &Connection, owner: i64, offset: i64, limit: i64) -> rusqlite::Result<Vec<ShotRow>> {
    let mut q = c.prepare(&format!("SELECT {SHOT_COLUMNS} FROM shot WHERE owner_id = ?1 ORDER BY id LIMIT ?2 OFFSET ?3"))?;
    q.query_map(params![owner, limit, offset], shot_from)?.collect()
}

pub fn all_shots_of(c: &Connection, owner: i64) -> rusqlite::Result<Vec<ShotRow>> {
    shots_of(c, owner, 0, i64::MAX)
}

pub fn update_shot(c: &Connection, s: &ShotRow) -> rusqlite::Result<()> {
    c.execute("UPDATE shot SET x=?1, y=?2, made=?3, game_date=?4, note=?5 WHERE id=?6", params![s.x, s.y, s.made as i64, s.game_date, s.note, s.id])?;
    Ok(())
}

pub fn delete_shot(c: &Connection, id: i64) -> rusqlite::Result<()> {
    c.execute("DELETE FROM shot WHERE id = ?1", [id])?;
    Ok(())
}

// --- the saved conversation with Deni (one per account, text only) -------------------------------------------

/// The newest lines kept for one account; older ones go when new ones come in.
pub const KEEP_LINES: i64 = 100;

/// The saved lines of an account, oldest first (at most the newest `KEEP_LINES`).
pub fn history(c: &Connection, key: &str) -> rusqlite::Result<Vec<(String, String)>> {
    let mut q = c.prepare("SELECT role, text FROM chatline WHERE player_key = ?1 ORDER BY id DESC LIMIT ?2")?;
    let mut rows: Vec<(String, String)> = q.query_map(params![key, KEEP_LINES], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    rows.reverse();
    Ok(rows)
}

pub fn forget(c: &Connection, key: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM chatline WHERE player_key = ?1", [key])?;
    Ok(())
}

/// Save new lines for an account and keep only the newest `KEEP_LINES`: all of it, or none.
pub fn remember(c: &Connection, key: &str, lines: &[(&str, &str)], now: &str) -> rusqlite::Result<()> {
    let c = c.unchecked_transaction()?;
    for (role, text) in lines {
        c.execute("INSERT INTO chatline (player_key, role, text, created_at) VALUES (?1, ?2, ?3, ?4)", params![key, role, text, now])?;
    }
    c.execute(
        "DELETE FROM chatline WHERE player_key = ?1 AND id < (SELECT MIN(id) FROM (SELECT id FROM chatline WHERE player_key = ?1 ORDER BY id DESC LIMIT ?2))",
        params![key, KEEP_LINES],
    )?;
    c.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_lines_of_a_chat_are_saved_or_neither() {
        let c = open(":memory:").unwrap();
        c.execute_batch("CREATE TRIGGER no_deni BEFORE INSERT ON chatline WHEN NEW.role = 'deni' BEGIN SELECT RAISE(ABORT, 'full'); END").unwrap();
        assert!(remember(&c, "ana", &[("user", "hi"), ("deni", "hello")], "2026-12-08T00:00:00Z").is_err());
        assert!(history(&c, "ana").unwrap().is_empty());
    }
}
