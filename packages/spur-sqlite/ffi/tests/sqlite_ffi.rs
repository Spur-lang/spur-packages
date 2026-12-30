//! Integration tests for `spur-sqlite-ffi` C-ABI exports.
//!
//! Handle tables are process-wide, so tests serialize on `SERIAL` and assert
//! `spur_sqlite_open_count() == 0` at the end of every scenario.

use spur_sqlite_ffi::buf::{spur_sqlite_buf_drop, spur_sqlite_buf_len, spur_sqlite_buf_word};
use spur_sqlite_ffi::conn::{
    SQL_OPEN_MEMORY, SQL_OPEN_READ_ONLY, SQL_OPEN_READ_WRITE, spur_sqlite_close,
    spur_sqlite_last_error, spur_sqlite_last_insert_rowid, spur_sqlite_open,
};
use spur_sqlite_ffi::exec::{
    spur_sqlite_exec, spur_sqlite_query, spur_sqlite_tx_exec, spur_sqlite_tx_query,
};
use spur_sqlite_ffi::handles::{
    ERR_INVALID_ARG, ERR_INVALID_HANDLE, ERR_NOT_FOUND, ERR_OK, ERR_SQL,
};
use spur_sqlite_ffi::params::{
    spur_sqlite_params_free, spur_sqlite_params_new, spur_sqlite_params_push_blob,
    spur_sqlite_params_push_float, spur_sqlite_params_push_int, spur_sqlite_params_push_null,
    spur_sqlite_params_push_text,
};
use spur_sqlite_ffi::result::{
    spur_sqlite_cell_blob, spur_sqlite_cell_float, spur_sqlite_cell_int, spur_sqlite_cell_kind,
    spur_sqlite_cell_text, spur_sqlite_col_count, spur_sqlite_col_name, spur_sqlite_result_free,
    spur_sqlite_row_count,
};
use spur_sqlite_ffi::tx::{spur_sqlite_tx_begin, spur_sqlite_tx_commit, spur_sqlite_tx_rollback};
use spur_sqlite_ffi::{
    SQL_KIND_CONSTRAINT, SQL_KIND_SQL, SQL_KIND_TX_ACTIVE, SQL_KIND_TYPE_MISMATCH,
    spur_sqlite_last_error_kind, spur_sqlite_open_count,
};
use std::sync::{Mutex, MutexGuard, PoisonError};

static SERIAL: Mutex<()> = Mutex::new(());

fn serial_lock() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

fn slice_len(bytes: &[u8]) -> i64 {
    i64::try_from(bytes.len()).unwrap_or(i64::MAX)
}

fn decode_buf_bytes(handle: i64) -> Vec<u8> {
    let len = usize::try_from(spur_sqlite_buf_len(handle)).unwrap_or(0);
    let mut out = Vec::with_capacity(len);
    let mut offset = 0_usize;
    while offset < len {
        let word = spur_sqlite_buf_word(handle, i64::try_from(offset).unwrap_or(i64::MAX));
        let limit = (offset + 8).min(len);
        let mut shift = 0_u32;
        while offset < limit {
            out.push(((word >> shift) & 0xff) as u8);
            shift += 8;
            offset += 1;
        }
    }
    assert_eq!(spur_sqlite_buf_drop(handle), ERR_OK);
    out
}

fn decode_buf_string(handle: i64) -> String {
    String::from_utf8(decode_buf_bytes(handle)).expect("buffer should be valid UTF-8")
}

fn open_mem() -> i64 {
    let mut conn = 0_i64;
    let status = unsafe { spur_sqlite_open(std::ptr::null(), 0, SQL_OPEN_MEMORY, Some(&mut conn)) };
    assert_eq!(status, ERR_OK);
    assert!(conn > 0);
    conn
}

fn exec_simple(conn: i64, sql: &str) -> Result<i64, i32> {
    let mut changed = 0_i64;
    let status = unsafe {
        spur_sqlite_exec(conn, sql.as_ptr(), slice_len(sql.as_bytes()), 0, Some(&mut changed))
    };
    if status == ERR_OK { Ok(changed) } else { Err(status) }
}

#[test]
fn round_trip_all_value_kinds_and_buffer_word_boundaries() {
    let _guard = serial_lock();
    let before = spur_sqlite_open_count();
    let conn = open_mem();
    assert_eq!(exec_simple(conn, "CREATE TABLE v (n, i, f, t, b)"), Ok(0));

    let blob_data: [u8; 17] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 255];
    let text_data = "héllo, 世界 🦀 — 17+ byte boundary test!";

    let p = spur_sqlite_params_new();
    assert!(p > 0);
    assert_eq!(spur_sqlite_params_push_null(p), ERR_OK);
    assert_eq!(spur_sqlite_params_push_int(p, i64::MIN), ERR_OK);
    assert_eq!(spur_sqlite_params_push_float(p, 2.5), ERR_OK);
    assert_eq!(
        unsafe { spur_sqlite_params_push_text(p, text_data.as_ptr(), slice_len(text_data.as_bytes())) },
        ERR_OK
    );
    assert_eq!(
        unsafe { spur_sqlite_params_push_blob(p, blob_data.as_ptr(), slice_len(&blob_data)) },
        ERR_OK
    );

    let insert_sql = "INSERT INTO v VALUES (?1, ?2, ?3, ?4, ?5)";
    let mut changed = 0_i64;
    assert_eq!(
        unsafe {
            spur_sqlite_exec(
                conn,
                insert_sql.as_ptr(),
                slice_len(insert_sql.as_bytes()),
                p,
                Some(&mut changed),
            )
        },
        ERR_OK
    );
    assert_eq!(changed, 1);
    assert_eq!(spur_sqlite_params_free(p), ERR_OK);

    let select_sql = "SELECT n, i, f, t, b FROM v";
    let mut res = 0_i64;
    assert_eq!(
        unsafe {
            spur_sqlite_query(
                conn,
                select_sql.as_ptr(),
                slice_len(select_sql.as_bytes()),
                0,
                Some(&mut res),
            )
        },
        ERR_OK
    );

    let mut rows = 0_i64;
    let mut cols = 0_i64;
    assert_eq!(spur_sqlite_row_count(res, Some(&mut rows)), ERR_OK);
    assert_eq!(spur_sqlite_col_count(res, Some(&mut cols)), ERR_OK);
    assert_eq!(rows, 1);
    assert_eq!(cols, 5);

    let mut col_buf = 0_i64;
    assert_eq!(spur_sqlite_col_name(res, 3, Some(&mut col_buf)), ERR_OK);
    assert_eq!(decode_buf_string(col_buf), "t");

    let mut kind = -1_i64;
    assert_eq!(spur_sqlite_cell_kind(res, 0, 0, Some(&mut kind)), ERR_OK);
    assert_eq!(kind, 0);

    let mut int_val = 0_i64;
    assert_eq!(spur_sqlite_cell_int(res, 0, 1, Some(&mut int_val)), ERR_OK);
    assert_eq!(int_val, i64::MIN);

    let mut float_val = 0.0_f64;
    assert_eq!(spur_sqlite_cell_float(res, 0, 2, Some(&mut float_val)), ERR_OK);
    assert!((float_val - 2.5).abs() < f64::EPSILON);

    let mut text_buf = 0_i64;
    assert_eq!(spur_sqlite_cell_text(res, 0, 3, Some(&mut text_buf)), ERR_OK);
    assert_eq!(decode_buf_string(text_buf), text_data);

    let mut blob_buf = 0_i64;
    assert_eq!(spur_sqlite_cell_blob(res, 0, 4, Some(&mut blob_buf)), ERR_OK);
    assert_eq!(decode_buf_bytes(blob_buf), blob_data);

    // Type mismatch check
    assert_eq!(spur_sqlite_cell_int(res, 0, 3, Some(&mut int_val)), ERR_SQL);
    assert_eq!(spur_sqlite_last_error_kind(), SQL_KIND_TYPE_MISMATCH);

    assert_eq!(spur_sqlite_result_free(res), ERR_OK);
    assert_eq!(spur_sqlite_close(conn), ERR_OK);
    assert_eq!(spur_sqlite_open_count(), before);
}

#[test]
fn transactions_commit_rollback_and_reject_violations() {
    let _guard = serial_lock();
    let before = spur_sqlite_open_count();
    let conn = open_mem();
    assert_eq!(exec_simple(conn, "CREATE TABLE acct (id INTEGER PRIMARY KEY, bal INTEGER)"), Ok(0));

    // Direct BEGIN is rejected
    assert_eq!(exec_simple(conn, "BEGIN"), Err(ERR_INVALID_ARG));

    let mut tx = 0_i64;
    assert_eq!(spur_sqlite_tx_begin(conn, 0, Some(&mut tx)), ERR_OK);

    // Nested begin rejected
    let mut nested = 0_i64;
    assert_eq!(spur_sqlite_tx_begin(conn, 0, Some(&mut nested)), ERR_SQL);
    assert_eq!(spur_sqlite_last_error_kind(), SQL_KIND_TX_ACTIVE);

    // Direct exec on conn while tx active rejected
    assert_eq!(exec_simple(conn, "INSERT INTO acct VALUES (1, 10)"), Err(ERR_SQL));
    assert_eq!(spur_sqlite_last_error_kind(), SQL_KIND_TX_ACTIVE);

    // Exec inside tx succeeds
    let ins = "INSERT INTO acct VALUES (1, 100)";
    let mut changed = 0_i64;
    assert_eq!(
        unsafe { spur_sqlite_tx_exec(tx, ins.as_ptr(), slice_len(ins.as_bytes()), 0, Some(&mut changed)) },
        ERR_OK
    );
    assert_eq!(changed, 1);

    // Query inside tx succeeds
    let sel = "SELECT bal FROM acct WHERE id = 1";
    let mut res = 0_i64;
    assert_eq!(
        unsafe { spur_sqlite_tx_query(tx, sel.as_ptr(), slice_len(sel.as_bytes()), 0, Some(&mut res)) },
        ERR_OK
    );
    let mut bal = 0_i64;
    assert_eq!(spur_sqlite_cell_int(res, 0, 0, Some(&mut bal)), ERR_OK);
    assert_eq!(bal, 100);
    assert_eq!(spur_sqlite_result_free(res), ERR_OK);

    assert_eq!(spur_sqlite_tx_commit(tx), ERR_OK);

    // Rollback test
    let mut tx2 = 0_i64;
    assert_eq!(spur_sqlite_tx_begin(conn, 1, Some(&mut tx2)), ERR_OK);
    let del = "DELETE FROM acct";
    assert_eq!(
        unsafe { spur_sqlite_tx_exec(tx2, del.as_ptr(), slice_len(del.as_bytes()), 0, Some(&mut changed)) },
        ERR_OK
    );
    assert_eq!(spur_sqlite_tx_rollback(tx2), ERR_OK);

    // Row still exists after rollback
    let cnt = "SELECT count(*) FROM acct";
    let mut res2 = 0_i64;
    assert_eq!(
        unsafe { spur_sqlite_query(conn, cnt.as_ptr(), slice_len(cnt.as_bytes()), 0, Some(&mut res2)) },
        ERR_OK
    );
    let mut count = 0_i64;
    assert_eq!(spur_sqlite_cell_int(res2, 0, 0, Some(&mut count)), ERR_OK);
    assert_eq!(count, 1);
    assert_eq!(spur_sqlite_result_free(res2), ERR_OK);

    assert_eq!(spur_sqlite_close(conn), ERR_OK);
    assert_eq!(spur_sqlite_open_count(), before);
}

#[test]
fn constraints_last_error_and_invalid_inputs() {
    let _guard = serial_lock();
    let before = spur_sqlite_open_count();
    let conn = open_mem();
    assert_eq!(exec_simple(conn, "CREATE TABLE p (id INTEGER PRIMARY KEY)"), Ok(0));
    assert_eq!(exec_simple(conn, "CREATE TABLE c (pid INTEGER REFERENCES p(id))"), Ok(0));
    assert_eq!(exec_simple(conn, "INSERT INTO p VALUES (7)"), Ok(1));

    let mut rowid = 0_i64;
    assert_eq!(spur_sqlite_last_insert_rowid(conn, Some(&mut rowid)), ERR_OK);
    assert_eq!(rowid, 7);

    assert_eq!(exec_simple(conn, "INSERT INTO c VALUES (99)"), Err(ERR_SQL));
    assert_eq!(spur_sqlite_last_error_kind(), SQL_KIND_CONSTRAINT);

    let mut err_buf = 0_i64;
    assert_eq!(spur_sqlite_last_error(conn, Some(&mut err_buf)), ERR_OK);
    assert!(!decode_buf_string(err_buf).is_empty());

    // Null pointer with non-zero length and negative length rejected
    let p = spur_sqlite_params_new();
    assert_eq!(unsafe { spur_sqlite_params_push_text(p, std::ptr::null(), 5) }, ERR_INVALID_ARG);
    assert_eq!(unsafe { spur_sqlite_params_push_blob(p, std::ptr::null(), -1) }, ERR_INVALID_ARG);
    assert_eq!(spur_sqlite_params_push_float(p, f64::NAN), ERR_INVALID_ARG);
    // Invalid UTF-8 rejected
    let bad_utf8: [u8; 2] = [0xff, 0xfe];
    assert_eq!(unsafe { spur_sqlite_params_push_text(p, bad_utf8.as_ptr(), 2) }, ERR_INVALID_ARG);
    // Empty slice with null pointer accepted
    assert_eq!(unsafe { spur_sqlite_params_push_text(p, std::ptr::null(), 0) }, ERR_OK);
    assert_eq!(unsafe { spur_sqlite_params_push_blob(p, std::ptr::null(), 0) }, ERR_OK);
    assert_eq!(spur_sqlite_params_free(p), ERR_OK);

    // Invalid handles rejected
    assert_eq!(spur_sqlite_close(999_999), ERR_INVALID_HANDLE);
    assert_eq!(spur_sqlite_buf_drop(999_999), ERR_INVALID_HANDLE);
    assert_eq!(spur_sqlite_buf_len(999_999), 0);
    assert_eq!(spur_sqlite_buf_word(999_999, 0), 0);

    // Invalid path rejected
    let mut bad_conn = 0_i64;
    let missing = "/tmp/spur_sqlite_ffi_no_such_dir/db.sqlite";
    assert_eq!(
        unsafe {
            spur_sqlite_open(
                missing.as_ptr(),
                slice_len(missing.as_bytes()),
                SQL_OPEN_READ_ONLY,
                Some(&mut bad_conn),
            )
        },
        ERR_NOT_FOUND
    );
    assert_eq!(spur_sqlite_last_error_kind(), SQL_KIND_SQL);

    let mut empty_conn = 0_i64;
    assert_eq!(
        unsafe { spur_sqlite_open(std::ptr::null(), 0, SQL_OPEN_READ_WRITE, Some(&mut empty_conn)) },
        ERR_INVALID_ARG
    );

    assert_eq!(spur_sqlite_close(conn), ERR_OK);
    assert_eq!(spur_sqlite_open_count(), before);
}
