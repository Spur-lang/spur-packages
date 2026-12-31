# Spur Official Packages (`Spur-lang/spur-packages`)

Official first-party package monorepo for the [Spur](https://github.com/Spur-lang/spur) programming language.

## Packages

| Package | Namespace | Kind | Description |
| --- | --- | --- | --- |
| [`packages/spur-csv`](packages/spur-csv) | `spur.csv` | Pure Spur (`effects [alloc]`) | RFC 4180 CSV parser, document header lookup, and writer. Zero `unsafe`, zero native archives. |
| [`packages/spur-sqlite`](packages/spur-sqlite) | `spur.sqlite` | Native FFI (`effects [alloc, fs, ffi]`) | Bundled SQLite bindings with linear `must record Connection` and `must record Transaction` types, backed by standalone `libspur_sqlite_ffi.a`. |
| [`packages/spur-toml`](packages/spur-toml) | `spur.toml` | Pure Spur (`effects [alloc]`) | TOML 1.0 parser, document model, and serializer with exact line/column diagnostics. |
| [`packages/spur-compress`](packages/spur-compress) | `spur.compress` | Pure Spur (`effects [alloc]`) | CRC32, Adler-32, DEFLATE (stored, fixed, dynamic Huffman), gzip, zlib, and LZ4 codecs. |
| [`packages/spur-archive`](packages/spur-archive) | `spur.archive` | Pure Spur (`effects [alloc]`) | POSIX tar, tar.gz, and ZIP archive readers and writers (depends on `spur::compress`). |
| [`packages/spur-http2`](packages/spur-http2) | `spur.http2` | Pure Spur (`effects [alloc]`) | RFC 9113 HTTP/2 framing, RFC 7541 HPACK header compression, and stream flow-control state machine. |
| [`packages/spur-ws`](packages/spur-ws) | `spur.ws` | Pure Spur (`effects [alloc]`) | RFC 6455 WebSocket HTTP/1.1 upgrade handshake, framing, RNG masking, and fragmentation reassembly. |
| [`packages/spur-dns`](packages/spur-dns) | `spur.dns` | Pure Spur (`effects [alloc]`) | DNS wire-format query/response packet codec with pointer decompression and cycle detection (A, AAAA, CNAME, TXT, MX, SRV). |
| [`packages/spur-tls-pq`](packages/spur-tls-pq) | `spur.tls_pq` | Pure Spur (`effects [alloc]`) | Post-quantum TLS 1.3 record framing, HKDF key schedule, X25519MLKEM768 handshake, and ML-DSA/SLH-DSA peer-chain verification. |
| [`packages/spur-audio`](packages/spur-audio) | `spur.audio` | Dynamic OS FFI (`effects [alloc, ffi, hw, io]`) | Oscillators, ADSR envelopes, WAV PCM/Float32 I/O, and dynamic OS audio output (CoreAudio/ALSA/WinMM via `stdlib::platform::dynlib`). |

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

Pure-Spur packages (`spur-csv`, `spur-toml`, `spur-compress`, `spur-archive`, `spur-http2`, `spur-ws`, `spur-dns`, `spur-tls-pq`) work under Spur's default `UnsafeForbid` policy without any `unsafe allow` entry or native archive linking. Packages that invoke OS dynamic libraries (`spur-audio`) or bundled native archives (`spur-sqlite`) declare explicit effects and narrow `unsafe allow` scopes.

## Local Development & Verification

### Pure-Spur & Dynamic-Lib Packages

```bash
spur3 fmt --check packages/spur-*/src/*.spur examples/csv_to_sqlite/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-csv/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-toml/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-compress/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib \
  packages/spur-compress/src/{crc32,deflate_tables,deflate,deflate_decode,gzip,zlib,lz4}.spur \
  packages/spur-archive/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-http2/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-ws/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-dns/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-tls-pq/src/*.spur
spur3 test --native --stdlib=/path/to/spur/stdlib packages/spur-audio/src/*.spur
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
spur3 check --stdlib=/path/to/spur/stdlib packages/spur-sqlite/src/*.spur
spur3 build --stdlib=/path/to/spur/stdlib --link "$ARCHIVE" \
  --entry spur::sqlite::runAllSqliteTests -o /tmp/spur_sqlite_tests \
  packages/spur-sqlite/src/*.spur
/tmp/spur_sqlite_tests
```

## License

MIT — see [LICENSE](LICENSE).
