#![deny(unsafe_op_in_unsafe_fn)]
//! Standalone bundled `SQLite` C-ABI static library (`libspur_sqlite_ffi.a`) for the
//! `spur.sqlite` Spur package.
//!
//! All exported symbols use the `spur_sqlite_*` prefix, accept borrowed `(ptr, len)` slices
//! matching Spur's `StrSlice` / `Slice<UInt8>` foreign ABI, return `i32` status codes with
//! trailing out-parameters matching Spur's `Result<T, Int32>` foreign ABI, and return text/blob
//! values through opaque buffer handles (`spur_sqlite_buf_{len,word,drop}`). Zero coupling to
//! `spur_runtime_*` or `spur_std_*` symbols.

pub mod buf;
pub mod conn;
pub mod exec;
pub mod handles;
pub mod params;
pub mod result;
pub mod tx;

use crate::handles::{ERR_INVALID_ARG, ERR_IO, ERR_NOT_FOUND, ERR_OK, ERR_SQL};
use rusqlite::ffi::ErrorCode;
use std::cell::Cell;

/// No error recorded on this thread yet.
pub const SQL_KIND_NONE: i64 = 0;
/// Generic engine error (syntax, missing table, read-only database, etc.).
pub const SQL_KIND_SQL: i64 = 1;
/// The database stayed locked past the busy timeout.
pub const SQL_KIND_BUSY: i64 = 2;
/// A `UNIQUE`, `NOT NULL`, `CHECK`, or `FOREIGN KEY` constraint failed.
pub const SQL_KIND_CONSTRAINT: i64 = 3;
/// A cell was read with the wrong typed accessor, or the engine reported a datatype mismatch.
pub const SQL_KIND_TYPE_MISMATCH: i64 = 4;
/// A transaction rule was broken.
pub const SQL_KIND_TX_ACTIVE: i64 = 5;

thread_local! {
    static LAST_KIND: Cell<i64> = const { Cell::new(SQL_KIND_NONE) };
}

/// Internal failure payload: C status code, `SQL_KIND_*` subcode, and engine message.
pub(crate) struct SqlFail {
    pub(crate) status: i32,
    pub(crate) kind: i64,
    pub(crate) message: String,
}

impl SqlFail {
    pub(crate) fn new(status: i32, kind: i64, message: &str) -> Self {
        Self { status, kind, message: message.to_owned() }
    }

    pub(crate) fn tx_rule(message: &str) -> Self {
        Self::new(ERR_SQL, SQL_KIND_TX_ACTIVE, message)
    }

    pub(crate) fn bad_arg(message: &str) -> Self {
        Self::new(ERR_INVALID_ARG, SQL_KIND_SQL, message)
    }

    pub(crate) fn status(&self) -> i32 {
        LAST_KIND.with(|k| k.set(self.kind));
        self.status
    }
}

/// Maps a `rusqlite::Error` to its stable C status and `SQL_KIND_*`.
pub(crate) fn sql_fail_of(err: &rusqlite::Error) -> SqlFail {
    use rusqlite::Error as E;
    let (status, kind) = match err {
        E::InvalidParameterCount(..)
        | E::MultipleStatement
        | E::Empty
        | E::NulError(_)
        | E::InvalidPath(_) => (ERR_INVALID_ARG, SQL_KIND_SQL),
        _ => match err.sqlite_error_code() {
            Some(ErrorCode::ConstraintViolation) => (ERR_SQL, SQL_KIND_CONSTRAINT),
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => (ERR_SQL, SQL_KIND_BUSY),
            Some(ErrorCode::TypeMismatch) => (ERR_SQL, SQL_KIND_TYPE_MISMATCH),
            Some(ErrorCode::CannotOpen) => (ERR_NOT_FOUND, SQL_KIND_SQL),
            Some(ErrorCode::SystemIoFailure | ErrorCode::DiskFull) => (ERR_IO, SQL_KIND_SQL),
            _ => (ERR_SQL, SQL_KIND_SQL),
        },
    };
    SqlFail { status, kind, message: err.to_string() }
}

/// Writes an `i64` result to `out` on `Ok`, or returns the error status code.
pub(crate) fn deliver_int(out: Option<&mut i64>, outcome: Result<i64, i32>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    match outcome {
        Ok(value) => {
            *slot = value;
            ERR_OK
        }
        Err(code) => code,
    }
}

/// Returns the `SQL_KIND_*` of the last failed `spur_sqlite_*` call on the calling thread.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_last_error_kind() -> i64 {
    LAST_KIND.with(Cell::get)
}

/// Total live handles across connections, transactions, parameter lists, result sets, and buffers.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_open_count() -> i64 {
    [
        conn::CONNS.live_count(),
        tx::TXS.live_count(),
        params::PARAMS.live_count(),
        result::RESULTS.live_count(),
        buf::BUFS.live_count(),
    ]
    .into_iter()
    .fold(0_i64, i64::saturating_add)
}
