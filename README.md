# Spur Official Packages (`Spur-lang/spur-packages`)

Official first-party package monorepo for the [Spur](https://github.com/Spur-lang/spur) programming language.

## Packages

| Package | Namespace | Kind | Description |
| --- | --- | --- | --- |
| [`packages/spur-csv`](packages/spur-csv) | `spur.csv` | Pure Spur (`effects [alloc]`) | RFC 4180 CSV parser, document header lookup, and writer. Zero `unsafe`, zero native archives. |
| [`packages/spur-sqlite`](packages/spur-sqlite) | `spur.sqlite` | Native FFI (`effects [alloc, fs, ffi]`) | Bundled SQLite bindings with linear `must record Connection` and `must record Transaction` types, backed by standalone `libspur_sqlite_ffi.a`. |

## Examples

- [`examples/csv_to_sqlite`](examples/csv_to_sqlite): End-to-end vertical slice parsing RFC 4180 CSV rows with `spur::csv`, inserting them inside a linear `spur::sqlite::Transaction`, querying aggregates back, and asserting `spur::sqlite::openCount() == 0`.

## Using Packages in `package.spur`

```spur
package my_app "0.1.0"
  namespace "app"
  sources ["src/main.spur"]
  effects [alloc, fs, ffi]
  dependencies
    spur_csv "0.1.0" from "github:Spur-lang/spur-packages/packages/spur-csv"
    spur_sqlite "0.1.0" from "github:Spur-lang/spur-packages/packages/spur-sqlite"
  end
  unsafe allow ["spur.sqlite"]
end
```

Pure-Spur packages such as `spur-csv` work under Spur's default `UnsafeForbid` policy without any `[unsafe]` allowlist entry or native archive linking. Native-FFI packages such as `spur-sqlite` declare `effects [ffi]` on every C-ABI `extern function` and are linked only when reachable after lowering.

## Local Development & Verification

### Pure-Spur (`spur-csv`)

```bash
spur3 test --native --stdlib /path/to/spur/stdlib packages/spur-csv/src/*.spur
```

### Native-FFI (`spur-sqlite`)

1. Run Rust unit/integration tests and pedantic Clippy:

```bash
cd packages/spur-sqlite/ffi
cargo clippy --all-targets -- -D warnings
cargo test
```

2. Build the standalone static archive `libspur_sqlite_ffi.a` (zero coupling to `spur_runtime_*` or `spur_std_*`):

```bash
ARCHIVE="$(bash packages/spur-sqlite/ffi/build_archive.sh)"
echo "$ARCHIVE"
```

3. Typecheck and run the native Spur SQLite tests linked against `libspur_sqlite_ffi.a`:

```bash
spur3 check --stdlib /path/to/spur/stdlib packages/spur-sqlite/src/*.spur
spur3 build --stdlib /path/to/spur/stdlib --link "$ARCHIVE" \
  --entry spur::sqlite::runAllSqliteTests -o /tmp/spur_sqlite_tests \
  packages/spur-sqlite/src/*.spur
/tmp/spur_sqlite_tests
```

## License

MIT — see [LICENSE](LICENSE).
