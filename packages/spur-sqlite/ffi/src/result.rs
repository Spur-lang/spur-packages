//! Materialized query result sets and typed cell accessors.

use crate::buf::{buf_put_bytes, buf_put_str};
use crate::handles::{ERR_INVALID_ARG, ERR_INVALID_HANDLE, ERR_NOT_FOUND, ERR_OK, ERR_SQL, HandleTable};
use crate::{SQL_KIND_TYPE_MISMATCH, SqlFail};
use rusqlite::types::ValueRef;

#[derive(Clone)]
pub(crate) enum SqlCell {
    Null,
    Int(i64),
    Float(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqlCell {
    pub(crate) fn of(value: ValueRef<'_>) -> Self {
        match value {
            ValueRef::Null => Self::Null,
            ValueRef::Integer(i) => Self::Int(i),
            ValueRef::Real(f) => Self::Float(f),
            ValueRef::Text(t) => std::str::from_utf8(t)
                .map_or_else(|_| Self::Blob(t.to_vec()), |s| Self::Text(s.to_owned())),
            ValueRef::Blob(b) => Self::Blob(b.to_vec()),
        }
    }

    fn kind(&self) -> i64 {
        match self {
            Self::Null => 0,
            Self::Int(_) => 1,
            Self::Float(_) => 2,
            Self::Text(_) => 3,
            Self::Blob(_) => 4,
        }
    }

    pub(crate) fn cost(&self) -> usize {
        16 + match self {
            Self::Text(t) => t.len(),
            Self::Blob(b) => b.len(),
            Self::Null | Self::Int(_) | Self::Float(_) => 0,
        }
    }
}

pub(crate) struct QueryResult {
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Vec<SqlCell>>,
}

pub(crate) static RESULTS: HandleTable<QueryResult> = HandleTable::new();

fn sql_count(res: i64, out: Option<&mut i64>, f: impl FnOnce(&QueryResult) -> usize) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    let Some(n) = RESULTS.with(res, f) else { return ERR_INVALID_HANDLE };
    *slot = i64::try_from(n).unwrap_or(i64::MAX);
    ERR_OK
}

fn sql_cell(res: i64, row: i64, col: i64) -> Result<SqlCell, i32> {
    let found = RESULTS.with(res, |q| {
        let r = usize::try_from(row).ok()?;
        let c = usize::try_from(col).ok()?;
        q.rows.get(r)?.get(c).cloned()
    });
    found.ok_or(ERR_INVALID_HANDLE)?.ok_or(ERR_NOT_FOUND)
}

fn sql_mismatch(want: &str) -> i32 {
    SqlFail::new(ERR_SQL, SQL_KIND_TYPE_MISMATCH, want).status()
}

/// Writes the number of rows in result set `res`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_row_count(res: i64, out: Option<&mut i64>) -> i32 {
    sql_count(res, out, |q| q.rows.len())
}

/// Writes the number of columns in result set `res`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_col_count(res: i64, out: Option<&mut i64>) -> i32 {
    sql_count(res, out, |q| q.columns.len())
}

/// Writes an opaque buffer handle containing the name of column `col`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_col_name(res: i64, col: i64, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    let found =
        RESULTS.with(res, |q| usize::try_from(col).ok().and_then(|c| q.columns.get(c).cloned()));
    match found {
        None => ERR_INVALID_HANDLE,
        Some(None) => ERR_NOT_FOUND,
        Some(Some(name)) => buf_put_str(slot, name),
    }
}

/// Writes the kind code (`0` NULL, `1` Int, `2` Float, `3` Text, `4` Blob) of cell `(row, col)`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_cell_kind(res: i64, row: i64, col: i64, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    match sql_cell(res, row, col) {
        Ok(cell) => {
            *slot = cell.kind();
            ERR_OK
        }
        Err(code) => code,
    }
}

/// Writes an integer cell value; non-integer cells return `ERR_SQL` (`SQL_KIND_TYPE_MISMATCH`).
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_cell_int(res: i64, row: i64, col: i64, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    match sql_cell(res, row, col) {
        Ok(SqlCell::Int(v)) => {
            *slot = v;
            ERR_OK
        }
        Ok(_) => sql_mismatch("cell is not an integer"),
        Err(code) => code,
    }
}

/// Writes a float cell value; non-float cells return `ERR_SQL` (`SQL_KIND_TYPE_MISMATCH`).
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_cell_float(res: i64, row: i64, col: i64, out: Option<&mut f64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    match sql_cell(res, row, col) {
        Ok(SqlCell::Float(v)) => {
            *slot = v;
            ERR_OK
        }
        Ok(_) => sql_mismatch("cell is not a float"),
        Err(code) => code,
    }
}

/// Writes an opaque buffer handle containing a UTF-8 text cell.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_cell_text(res: i64, row: i64, col: i64, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    match sql_cell(res, row, col) {
        Ok(SqlCell::Text(text)) => buf_put_str(slot, text),
        Ok(_) => sql_mismatch("cell is not text"),
        Err(code) => code,
    }
}

/// Writes an opaque buffer handle containing a blob cell.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_cell_blob(res: i64, row: i64, col: i64, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    match sql_cell(res, row, col) {
        Ok(SqlCell::Blob(data)) => buf_put_bytes(slot, data),
        Ok(_) => sql_mismatch("cell is not a blob"),
        Err(code) => code,
    }
}

/// Frees result set `res`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_result_free(res: i64) -> i32 {
    RESULTS.remove_status(res)
}
