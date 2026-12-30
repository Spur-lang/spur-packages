//! Opaque byte-buffer handles and validated C-ABI slice readers.
//!
//! Text and blob outputs are placed in [`BUFS`] and read by Spur 8 bytes at a time via
//! [`spur_sqlite_buf_len`], [`spur_sqlite_buf_word`], and [`spur_sqlite_buf_drop`], keeping
//! this archive completely independent of Spur runtime internals.

use crate::handles::HandleTable;

/// Every live output buffer awaiting word-by-word transfer to Spur.
pub(crate) static BUFS: HandleTable<Vec<u8>> = HandleTable::new();

/// Stores `data` in [`BUFS`] and writes its handle to `slot`.
pub(crate) fn buf_put_bytes(slot: &mut i64, data: Vec<u8>) -> i32 {
    BUFS.insert_out(data, slot)
}

/// Stores UTF-8 `text` in [`BUFS`] and writes its handle to `slot`.
pub(crate) fn buf_put_str(slot: &mut i64, text: String) -> i32 {
    buf_put_bytes(slot, text.into_bytes())
}

/// Validates and borrows a C `(ptr, len)` byte slice.
///
/// # Safety
/// If `len > 0`, `ptr` must point to at least `len` readable initialized bytes for `'a`.
pub(crate) unsafe fn read_byte_slice<'a>(ptr: *const u8, len: i64) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if len < 0 || ptr.is_null() {
        return None;
    }
    let byte_len = usize::try_from(len).ok()?;
    // SAFETY: Caller guarantees `ptr` is valid for `byte_len` readable bytes; we checked
    // `len > 0` and `!ptr.is_null()`.
    Some(unsafe { std::slice::from_raw_parts(ptr, byte_len) })
}

/// Validates and copies a C `(ptr, len)` UTF-8 slice into an owned `String`.
///
/// # Safety
/// Same requirements as [`read_byte_slice`].
pub(crate) unsafe fn read_utf8_slice(ptr: *const u8, len: i64) -> Option<String> {
    let bytes = unsafe { read_byte_slice(ptr, len)? };
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

/// Validates a non-empty, NUL-free UTF-8 database path slice.
///
/// # Safety
/// Same requirements as [`read_byte_slice`].
pub(crate) unsafe fn read_path_slice(ptr: *const u8, len: i64) -> Option<String> {
    let text = unsafe { read_utf8_slice(ptr, len)? };
    if text.is_empty() || text.as_bytes().contains(&0) {
        return None;
    }
    Some(text)
}

/// Byte length of buffer `handle` (`0` if `handle` is unknown).
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_buf_len(handle: i64) -> i64 {
    BUFS.with(handle, |buf| i64::try_from(buf.len()).unwrap_or(i64::MAX)).unwrap_or(0)
}

/// Reads up to 8 bytes starting at byte `offset` of buffer `handle` as a little-endian `u64`
/// (zero-padded past the end; `0` if `handle` is unknown or `offset` is out of range).
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_buf_word(handle: i64, offset: i64) -> u64 {
    let Ok(start) = usize::try_from(offset) else { return 0 };
    BUFS.with(handle, |buf| {
        let Some(tail) = buf.get(start..) else { return 0 };
        let mut chunk = [0_u8; 8];
        let count = tail.len().min(8);
        chunk[..count].copy_from_slice(&tail[..count]);
        u64::from_le_bytes(chunk)
    })
    .unwrap_or(0)
}

/// Frees output buffer `handle`.
#[unsafe(no_mangle)]
pub extern "C" fn spur_sqlite_buf_drop(handle: i64) -> i32 {
    BUFS.remove_status(handle)
}
