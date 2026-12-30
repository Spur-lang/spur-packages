//! Parameterized statement execution and materialized query execution.

use crate::buf::read_utf8_slice;
use crate::conn::{conn_lock, conn_shared};
use crate::handles::{ERR_INVALID_ARG, ERR_INVALID_HANDLE, ERR_LIMIT};
use crate::params::sql_params_of;
use crate::result::{QueryResult, RESULTS, SqlCell};
use crate::tx::TXS;
use crate::{SQL_KIND_SQL, SqlFail, deliver_int, sql_fail_of};
use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

/// Approximate byte cap for a single materialized query result set.
pub const SQL_MAX_RESULT_BYTES: usize = 256 * 1024 * 1024;

const SQL_TX_KEYWORDS: [&str; 6] = ["BEGIN", "COMMIT", "END", "ROLLBACK", "SAVEPOINT", "RELEASE"];

#[derive(Clone, Copy)]
enum SqlVia {
    Conn(i64),
    Tx(i64),
}

fn sql_lead_word(sql: &str) -> String {
    let mut rest = sql;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';');
        if let Some(after) = rest.strip_prefix("--") {
            rest = after.find('\n').and_then(|i| after.get(i..)).unwrap_or("");
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.find("*/").and_then(|i| after.get(i + 2..)).unwrap_or("");
        } else {
            break;
        }
    }
    rest.chars().take_while(char::is_ascii_alphabetic).collect::<String>().to_ascii_uppercase()
}

fn sql_run_exec(db: &Connection, sql: &str, params: &[Value]) -> Result<i64, SqlFail> {
    let mut stmt = db.prepare(sql).map_err(|e| sql_fail_of(&e))?;
    let changed = stmt.execute(params_from_iter(params.iter())).map_err(|e| sql_fail_of(&e))?;
    Ok(i64::try_from(changed).unwrap_or(i64::MAX))
}

fn sql_run_query(db: &Connection, sql: &str, params: &[Value]) -> Result<QueryResult, SqlFail> {
    let mut stmt = db.prepare(sql).map_err(|e| sql_fail_of(&e))?;
    let columns: Vec<String> = stmt.column_names().map(str::to_owned).collect();
    let width = columns.len();
    let mut budget = SQL_MAX_RESULT_BYTES;
    let mut rows = Vec::new();
    let mut cursor = stmt.query(params_from_iter(params.iter())).map_err(|e| sql_fail_of(&e))?;
    while let Some(row) = cursor.next().map_err(|e| sql_fail_of(&e))? {
        let mut cells = Vec::with_capacity(width);
        for i in 0..width {
            let cell = SqlCell::of(row.get_ref(i).map_err(|e| sql_fail_of(&e))?);
            budget = budget.checked_sub(cell.cost()).ok_or_else(|| {
                SqlFail::new(ERR_LIMIT, SQL_KIND_SQL, "result set exceeds SQL_MAX_RESULT_BYTES")
            })?;
            cells.push(cell);
        }
        rows.push(cells);
    }
    Ok(QueryResult { columns, rows })
}

fn sql_with_db<R>(
    via: SqlVia,
    text: &str,
    params: i64,
    run: impl FnOnce(&Connection, &str, &[Value]) -> Result<R, SqlFail>,
) -> Result<R, i32> {
    let bound = sql_params_of(params)?;
    let (conn, tx) = match via {
        SqlVia::Conn(c) => (c, 0),
        SqlVia::Tx(t) => (TXS.with(t, |c| *c).ok_or(ERR_INVALID_HANDLE)?, t),
    };
    let Some(shared) = conn_shared(conn) else {
        return Err(if tx == 0 {
            ERR_INVALID_HANDLE
        } else {
            SqlFail::tx_rule("transaction's connection was closed").status()
        });
    };
    let mut entry = conn_lock(&shared);
    if entry.active_tx != tx {
        let why = if tx == 0 {
            "a transaction is open on this connection: run statements through it (txExec / txQuery)"
        } else {
            "transaction is no longer active (the engine rolled it back)"
        };
        return Err(entry.fail(&SqlFail::tx_rule(why)));
    }
    if SQL_TX_KEYWORDS.contains(&sql_lead_word(text).as_str()) {
        return Err(entry.fail(&SqlFail::bad_arg(
            "transaction-control SQL is not allowed here: use begin / commit / rollback",
        )));
    }
    let outcome = run(&entry.db, text, &bound);
    let drifted = entry.db.is_autocommit() == (tx != 0);
    if drifted && tx == 0 {
        let _ = entry.db.execute_batch("ROLLBACK");
    }
    if drifted && tx != 0 {
        entry.active_tx = 0;
    }
    match outcome {
        Err(fail) => Err(entry.fail(&fail)),
        Ok(_) if drifted => Err(entry.fail(&SqlFail::tx_rule(
            "statement changed the transaction state; it was undone",
        ))),
        Ok(value) => Ok(value),
    }
}

fn sql_put_result(outcome: Result<QueryResult, i32>, out: Option<&mut i64>) -> i32 {
    let Some(slot) = out else { return ERR_INVALID_ARG };
    match outcome {
        Ok(res) => RESULTS.insert_out(res, slot),
        Err(code) => code,
    }
}

/// Runs one non-query statement on `conn`; writes changed row count to `out_changes`.
///
/// # Safety
/// If `sql_len > 0`, `sql_ptr` must point to at least `sql_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spur_sqlite_exec(
    conn: i64,
    sql_ptr: *const u8,
    sql_len: i64,
    params: i64,
    out_changes: Option<&mut i64>,
) -> i32 {
    if out_changes.is_none() {
        return ERR_INVALID_ARG;
    }
    let Some(sql) = (unsafe { read_utf8_slice(sql_ptr, sql_len) }) else {
        return ERR_INVALID_ARG;
    };
    deliver_int(out_changes, sql_with_db(SqlVia::Conn(conn), &sql, params, sql_run_exec))
}

/// Runs one non-query statement inside open transaction `tx`.
///
/// # Safety
/// If `sql_len > 0`, `sql_ptr` must point to at least `sql_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spur_sqlite_tx_exec(
    tx: i64,
    sql_ptr: *const u8,
    sql_len: i64,
    params: i64,
    out_changes: Option<&mut i64>,
) -> i32 {
    if out_changes.is_none() {
        return ERR_INVALID_ARG;
    }
    let Some(sql) = (unsafe { read_utf8_slice(sql_ptr, sql_len) }) else {
        return ERR_INVALID_ARG;
    };
    deliver_int(out_changes, sql_with_db(SqlVia::Tx(tx), &sql, params, sql_run_exec))
}

/// Runs one query on `conn`; writes a result set handle to `out_res`.
///
/// # Safety
/// If `sql_len > 0`, `sql_ptr` must point to at least `sql_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spur_sqlite_query(
    conn: i64,
    sql_ptr: *const u8,
    sql_len: i64,
    params: i64,
    out_res: Option<&mut i64>,
) -> i32 {
    if out_res.is_none() {
        return ERR_INVALID_ARG;
    }
    let Some(sql) = (unsafe { read_utf8_slice(sql_ptr, sql_len) }) else {
        return ERR_INVALID_ARG;
    };
    sql_put_result(sql_with_db(SqlVia::Conn(conn), &sql, params, sql_run_query), out_res)
}

/// Runs one query inside open transaction `tx`; writes a result set handle to `out_res`.
///
/// # Safety
/// If `sql_len > 0`, `sql_ptr` must point to at least `sql_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn spur_sqlite_tx_query(
    tx: i64,
    sql_ptr: *const u8,
    sql_len: i64,
    params: i64,
    out_res: Option<&mut i64>,
) -> i32 {
    if out_res.is_none() {
        return ERR_INVALID_ARG;
    }
    let Some(sql) = (unsafe { read_utf8_slice(sql_ptr, sql_len) }) else {
        return ERR_INVALID_ARG;
    };
    sql_put_result(sql_with_db(SqlVia::Tx(tx), &sql, params, sql_run_query), out_res)
}

#[cfg(test)]
mod tests {
    use super::sql_lead_word;

    #[test]
    fn lead_word_skips_space_semicolons_and_comments() {
        for (sql, want) in [
            ("begin", "BEGIN"),
            ("  \n\tCommit;", "COMMIT"),
            ("-- note\n  rollback to x", "ROLLBACK"),
            ("/* a */ /* b */savepoint s", "SAVEPOINT"),
            (";; end", "END"),
            ("SELECT 1", "SELECT"),
            ("-- only a comment", ""),
            ("/* unterminated", ""),
            ("", ""),
        ] {
            assert_eq!(sql_lead_word(sql), want, "{sql:?}");
        }
    }
}
