//! Typed `spur.sqlite` positional parameter lists bound by `exec` and `query`.

use crate::buf::{read_byte_slice, read_utf8_slice};
use crate::handles::{ERR_INVALID_ARG, ListTable};
use rusqlite::types::Value;

/// Maximum bound parameters per list (`SQLITE_MAX_VARIABLE_NUMBER`).
pub const SQL_MAX_PARAMS: usize = 32_766;

pub(crate) static PARAMS: ListTable<Value> = ListTable::new(SQL_MAX_PARAMS);

pub(crate) fn sql_params_of(params: i64) -> Result<Vec<Value>, i32> {
    PARAMS.snapshot(params)
}

/// Allocates a new, empty parameter list (`0` only on handle exhaustion).
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_params_new() -> i64 {
    PARAMS.create()
}

/// Appends SQL `NULL`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_params_push_null(handle: i64) -> i32 {
    PARAMS.push(handle, Value::Null)
}

/// Appends a 64-bit signed integer.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_params_push_int(handle: i64, value: i64) -> i32 {
    PARAMS.push(handle, Value::Integer(value))
}

/// Appends a 64-bit float (`NaN` is rejected with [`ERR_INVALID_ARG`]).
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_params_push_float(handle: i64, value: f64) -> i32 {
    if value.is_nan() {
        return ERR_INVALID_ARG;
    }
    PARAMS.push(handle, Value::Real(value))
}

/// Appends a copy of the UTF-8 `(ptr, len)` slice as `TEXT`.
///
/// # Safety
/// If `len > 0`, `ptr` must point to at least `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spur_sqlite_params_push_text(
    handle: i64,
    ptr: *const u8,
    len: i64,
) -> i32 {
    let Some(text) = (unsafe { read_utf8_slice(ptr, len) }) else { return ERR_INVALID_ARG };
    PARAMS.push(handle, Value::Text(text))
}

/// Appends a copy of the raw `(ptr, len)` byte slice as `BLOB`.
///
/// # Safety
/// If `len > 0`, `ptr` must point to at least `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spur_sqlite_params_push_blob(
    handle: i64,
    ptr: *const u8,
    len: i64,
) -> i32 {
    let Some(bytes) = (unsafe { read_byte_slice(ptr, len) }) else { return ERR_INVALID_ARG };
    PARAMS.push(handle, Value::Blob(bytes.to_vec()))
}

/// Frees parameter list `handle`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_params_free(handle: i64) -> i32 {
    PARAMS.free(handle)
}
