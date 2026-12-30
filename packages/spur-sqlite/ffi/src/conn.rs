//! `spur.sqlite` connections behind the linear Spur record `Connection`.

use crate::buf::{buf_put_str, read_path_slice};
use crate::handles::{ERR_INVALID_ARG, ERR_INVALID_HANDLE, ERR_OK, HandleTable};
use crate::{SqlFail, sql_fail_of};
use rusqlite::{Connection, OpenFlags};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// `flags` of [`spur_sqlite_open`]: read-write file database, created if missing.
pub const SQL_OPEN_READ_WRITE: i64 = 0;
/// `flags` of [`spur_sqlite_open`]: existing file database, read-only.
pub const SQL_OPEN_READ_ONLY: i64 = 1;
/// `flags` of [`spur_sqlite_open`]: private in-memory database (path is ignored).
pub const SQL_OPEN_MEMORY: i64 = 2;
/// Busy timeout applied to file-backed connections.
pub const SQL_BUSY_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct ConnEntry {
    pub(crate) db: Connection,
    pub(crate) active_tx: i64,
    pub(crate) last_error: String,
}

impl ConnEntry {
    pub(crate) fn fail(&mut self, fail: &SqlFail) -> i32 {
        self.last_error.clone_from(&fail.message);
        fail.status()
    }
}

pub(crate) type SharedConn = Arc<Mutex<ConnEntry>>;

pub(crate) static CONNS: HandleTable<SharedConn> = HandleTable::new();

pub(crate) fn conn_lock(entry: &Mutex<ConnEntry>) -> MutexGuard<'_, ConnEntry> {
    entry.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn conn_shared(conn: i64) -> Option<SharedConn> {
    CONNS.with(conn, Arc::clone)
}

fn sql_configure(db: &Connection, flags: i64) -> rusqlite::Result<()> {
    db.execute_batch("PRAGMA foreign_keys = ON;")?;
    if flags != SQL_OPEN_MEMORY {
        db.busy_timeout(SQL_BUSY_TIMEOUT)?;
    }
    if flags == SQL_OPEN_READ_WRITE {
        let _mode: String = db.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    }
    Ok(())
}

fn sql_open(path: Option<String>, flags: i64) -> Result<Connection, SqlFail> {
    let db = match flags {
        SQL_OPEN_MEMORY => Connection::open_in_memory(),
        SQL_OPEN_READ_WRITE | SQL_OPEN_READ_ONLY => {
            let path = path.ok_or_else(|| {
                SqlFail::bad_arg("database path must be a non-empty UTF-8 string without NUL")
            })?;
            let path = if path.starts_with("file:") { format!("./{path}") } else { path };
            let mode = if flags == SQL_OPEN_READ_ONLY {
                OpenFlags::SQLITE_OPEN_READ_ONLY
            } else {
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
            };
            Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        }
        _ => {
            return Err(SqlFail::bad_arg(
                "open flags must be 0 (read-write), 1 (read-only), or 2 (memory)",
            ));
        }
    }
    .map_err(|e| sql_fail_of(&e))?;
    sql_configure(&db, flags).map_err(|e| sql_fail_of(&e))?;
    Ok(db)
}

/// Opens the database at `(path_ptr, path_len)` in mode `flags` (`SQL_OPEN_*`).
///
/// # Safety
/// If `flags != SQL_OPEN_MEMORY` and `path_len > 0`, `path_ptr` must point to at least
/// `path_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spur_sqlite_open(
    path_ptr: *const u8,
    path_len: i64,
    flags: i64,
    out: Option<&mut i64>,
) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    let path = if flags == SQL_OPEN_MEMORY {
        None
    } else {
        unsafe { read_path_slice(path_ptr, path_len) }
    };
    match sql_open(path, flags) {
        Ok(db) => CONNS.insert_out(
            Arc::new(Mutex::new(ConnEntry { db, active_tx: 0, last_error: String::new() })),
            slot,
        ),
        Err(fail) => fail.status(),
    }
}

/// Closes a connection, rolling back any open transaction first.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_close(conn: i64) -> i32 {
    let Some(shared) = CONNS.remove(conn) else { return ERR_INVALID_HANDLE };
    let mut entry = conn_lock(&shared);
    if entry.active_tx == 0 {
        return ERR_OK;
    }
    entry.active_tx = 0;
    let _ = entry.db.execute_batch("ROLLBACK");
    SqlFail::tx_rule(
        "connection closed while a transaction was open: the transaction was rolled back",
    )
    .status()
}

/// Writes the rowid of the last successful `INSERT` on `conn` (`0` if none).
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_last_insert_rowid(conn: i64, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    let Some(shared) = conn_shared(conn) else { return ERR_INVALID_HANDLE };
    *slot = conn_lock(&shared).db.last_insert_rowid();
    ERR_OK
}

/// Writes an opaque buffer handle containing the connection's last failure message.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_last_error(conn: i64, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    let Some(shared) = conn_shared(conn) else { return ERR_INVALID_HANDLE };
    let text = conn_lock(&shared).last_error.clone();
    buf_put_str(slot, text)
}
