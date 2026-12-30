#!/usr/bin/env bash
# Builds the standalone libspur_sqlite_ffi.a static archive and prints its path.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$script_dir"

target_dir="${CARGO_TARGET_DIR:-$script_dir/target}"
unset MACOSX_DEPLOYMENT_TARGET

if [[ -f "$script_dir/Cargo.lock" ]]; then
  cargo rustc --locked --release --lib --crate-type staticlib
else
  cargo rustc --release --lib --crate-type staticlib
fi

archive="$target_dir/release/libspur_sqlite_ffi.a"
if [[ ! -f "$archive" ]]; then
  echo "expected archive missing: $archive" >&2
  exit 1
fi
echo "$archive"
