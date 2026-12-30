#![forbid(unsafe_code)]
//! Thread-safe handle tables and error status codes for `spur-sqlite-ffi`.
//!
//! Spur code never observes a Rust object or raw pointer — only an opaque, non-zero `i64`
//! handle. Handles start at `1`, increase monotonically, and are never reused, so any stale
//! or double-closed handle deterministically fails with [`ERR_INVALID_HANDLE`].

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Success.
pub const ERR_OK: i32 = 0;
/// Unknown, closed, or stale handle.
pub const ERR_INVALID_HANDLE: i32 = 1;
/// Malformed argument (null pointer with non-zero length, negative length, bad UTF-8, NaN, etc.).
pub const ERR_INVALID_ARG: i32 = 2;
/// Operating-system I/O failure.
pub const ERR_IO: i32 = 3;
/// Missing file, row, or column.
pub const ERR_NOT_FOUND: i32 = 4;
/// `SQLite` engine or transaction-rule error (refine with `spur_sqlite_last_error_kind`).
pub const ERR_SQL: i32 = 10;
/// A size or count cap was exceeded.
pub const ERR_LIMIT: i32 = 11;

struct HandleInner<T> {
    next: i64,
    live: BTreeMap<i64, T>,
}

/// Thread-safe map from never-reused `i64` handles to owned values of type `T`.
pub struct HandleTable<T> {
    inner: Mutex<HandleInner<T>>,
}

impl<T> Default for HandleTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> HandleTable<T> {
    /// Creates an empty handle table (`const` for `static` initialization).
    #[must_use]
    pub const fn new() -> Self {
        Self { inner: Mutex::new(HandleInner { next: 1, live: BTreeMap::new() }) }
    }

    fn lock(&self) -> MutexGuard<'_, HandleInner<T>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Inserts `val` under a fresh monotonic handle, returning `0` only on `i64::MAX` exhaustion.
    pub fn insert(&self, val: T) -> i64 {
        let mut inner = self.lock();
        let handle = inner.next;
        let Some(next) = handle.checked_add(1) else { return 0 };
        inner.next = next;
        inner.live.insert(handle, val);
        handle
    }

    /// Inserts `val` and writes the handle to `slot`; returns [`ERR_LIMIT`] on exhaustion.
    pub fn insert_out(&self, val: T, slot: &mut i64) -> i32 {
        match self.insert(val) {
            0 => ERR_LIMIT,
            handle => {
                *slot = handle;
                ERR_OK
            }
        }
    }

    /// Runs `f` on the live entry for `handle`, or returns `None` if not live.
    pub fn with<R>(&self, handle: i64, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.lock().live.get(&handle).map(f)
    }

    /// Runs `f` mutably on the live entry for `handle`, or returns `None` if not live.
    pub fn with_mut<R>(&self, handle: i64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.lock().live.get_mut(&handle).map(f)
    }

    /// Removes and returns the live entry for `handle`.
    pub fn remove(&self, handle: i64) -> Option<T> {
        self.lock().live.remove(&handle)
    }

    /// Removes `handle`, returning [`ERR_OK`] if live or [`ERR_INVALID_HANDLE`] otherwise.
    pub fn remove_status(&self, handle: i64) -> i32 {
        self.remove(handle).map_or(ERR_INVALID_HANDLE, |_| ERR_OK)
    }

    /// Number of currently live handles.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().live.len()
    }

    /// Whether no handles are currently live.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().live.is_empty()
    }

    /// Number of live handles saturated to `i64`.
    #[must_use]
    pub fn live_count(&self) -> i64 {
        i64::try_from(self.len()).unwrap_or(i64::MAX)
    }
}

/// Capped handle table for incrementally built parameter lists.
pub struct ListTable<T> {
    table: HandleTable<Vec<T>>,
    cap: usize,
}

impl<T> ListTable<T> {
    /// Creates an empty list table whose lists hold at most `cap` items.
    #[must_use]
    pub const fn new(cap: usize) -> Self {
        Self { table: HandleTable::new(), cap }
    }

    /// Allocates a new empty list handle (`0` on handle exhaustion).
    #[must_use]
    pub fn create(&self) -> i64 {
        self.table.insert(Vec::new())
    }

    /// Appends `item` to list `handle`.
    pub fn push(&self, handle: i64, item: T) -> i32 {
        self.table
            .with_mut(handle, |list| {
                if list.len() >= self.cap {
                    return ERR_LIMIT;
                }
                list.push(item);
                ERR_OK
            })
            .unwrap_or(ERR_INVALID_HANDLE)
    }

    /// Frees list `handle`.
    #[must_use]
    pub fn free(&self, handle: i64) -> i32 {
        self.table.remove_status(handle)
    }

    /// Number of live list handles.
    #[must_use]
    pub fn live_count(&self) -> i64 {
        self.table.live_count()
    }
}

impl<T: Clone> ListTable<T> {
    /// Returns a clone of list `handle` (`0` means the empty list).
    ///
    /// # Errors
    /// Returns [`ERR_INVALID_HANDLE`] if `handle` is non-zero and not live.
    pub fn snapshot(&self, handle: i64) -> Result<Vec<T>, i32> {
        if handle == 0 {
            return Ok(Vec::new());
        }
        self.table.with(handle, Clone::clone).ok_or(ERR_INVALID_HANDLE)
    }
}
