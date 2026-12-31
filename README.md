# Spur Official Packages (`Spur-lang/spur-packages`)

[![License: MIT](https://img.shields.io/badge/license-MIT-green)](./LICENSE)

First-party package monorepo for the **[Spur](https://spur-lang.org)** programming language — 8 pure-Spur zero-`unsafe` packages plus 2 explicitly scoped FFI packages (`spur::sqlite`, `spur::audio`).

## Packages (10)

| Package | Namespace | Safety / Linking | Description |
| --- | --- | --- | --- |
| [`packages/spur-csv`](packages/spur-csv) | `spur::csv` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | RFC 4180 CSV parser, header-indexed document model, and writer. |
| [`packages/spur-sqlite`](packages/spur-sqlite) | `spur::sqlite` | Native FFI (`effects [alloc, fs, ffi]`) | Bundled SQLite with linear `must` `Connection`/`Transaction` types (`libspur_sqlite_ffi.a`). |
| [`packages/spur-toml`](packages/spur-toml) | `spur::toml` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | TOML 1.0 parser, document model, and serializer with line/column diagnostics. |
| [`packages/spur-compress`](packages/spur-compress) | `spur::compress` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | CRC32, Adler-32, DEFLATE (stored/fixed/dynamic Huffman), gzip, zlib, and LZ4. |
| [`packages/spur-archive`](packages/spur-archive) | `spur::archive` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | POSIX tar, tar.gz, and ZIP readers/writers (uses `spur::compress`). |
| [`packages/spur-http2`](packages/spur-http2) | `spur::http2` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | RFC 9113 HTTP/2 framing, RFC 7541 HPACK header compression, stream flow control. |
| [`packages/spur-ws`](packages/spur-ws) | `spur::ws` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | RFC 6455 WebSocket handshake, framing, masking, and fragmentation reassembly. |
| [`packages/spur-dns`](packages/spur-dns) | `spur::dns` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | DNS wire codec with pointer decompression & cycle detection (A/AAAA/CNAME/TXT/MX/SRV). |
| [`packages/spur-tls-pq`](packages/spur-tls-pq) | `spur::tls_pq` | Pure Spur (`effects [alloc]`, 0 `unsafe`) | Post-quantum TLS 1.3 records, HKDF, X25519MLKEM768, and ML-DSA/SLH-DSA verification. |
| [`packages/spur-audio`](packages/spur-audio) | `spur::audio` | Dynamic OS FFI (`effects [alloc, ffi, hw, io]`) | Oscillators, ADSR envelopes, WAV PCM/Float32 I/O, CoreAudio/ALSA/WinMM via `dynlib`. |

## Quick Start (`package.spur` + `spur pkg`)

Add pure-Spur and native-FFI packages to your `package.spur`:

```spur
package csv_ingest "0.1.0"
  entry app::main
  sources ["src"]
  use spur::csv "0.1.0"
  use spur::sqlite "0.1.0" effects [alloc, fs, ffi]
  native_lib spur::sqlite "native/{triple}/libspur_sqlite_ffi.a"
  allow_unsafe [spur::sqlite]
end
```

Install into the read-only global cache (`~/.cache/spur/pkg/<sha256>/`), audit `[unsafe_hashes]`, or fork locally to patch:

```bash
spur pkg update                    # resolve & write spur.lock
spur pkg install                   # frozen install from spur.lock (zero node_modules/)
spur check --audit --write-lock    # pin [unsafe_hashes] for spur::sqlite in spur.lock

# Need to debug or patch a package locally?
spur pkg fork spur::csv            # copies into ./forks/spur.csv + records override in package.spur
```

- **Pure packages (`spur::csv`, `spur::toml`, etc.)** compile under Spur's default `UnsafeForbid` policy with zero `allow_unsafe` entries and zero native archives.
- **Reachability-gated FFI:** `libspur_sqlite_ffi.a` is linked **only** when your program reaches an `extern` under `spur::sqlite::*` — unused native archives add zero bytes to your binary.

## Quick Example (`spur::csv` + `spur::sqlite`)

See the full runnable vertical slice in [`examples/csv_to_sqlite/`](examples/csv_to_sqlite/src/main.spur):

```spur
function insertCsv(csvText: String) returns Result<Int, spur::sqlite::SqlError> effects [alloc, ffi]
do
  let doc = unwrapOr(spur::csv::csvParseDocument(csvText, spur::csv::csvDefaultOptions()),
    spur::csv::CsvDocument(headers: listNew(), rows: listNew()))
  var conn = try spur::sqlite::openMemory()
  ignoreResult(spur::sqlite::execSimple(edit conn, "CREATE TABLE team (name TEXT, role TEXT)"))
  var params: List<spur::sqlite::SqlValue> = listNew()
  listPush(edit params, spur::sqlite::SqlValue::Text(value: unwrapOr(spur::csv::csvRowField(doc, 0, "name"), "")))
  listPush(edit params, spur::sqlite::SqlValue::Text(value: unwrapOr(spur::csv::csvRowField(doc, 0, "role"), "")))
  match spur::sqlite::begin(edit conn)
    case Ok(tx)
      var openTx = take tx
      ignoreResult(spur::sqlite::txExec(edit openTx, "INSERT INTO team VALUES (?1, ?2)", params))
      ignoreResult(spur::sqlite::commit(take openTx))    -- linear `must`: cannot drop uncommitted tx
    case Err(_)
  end
  try spur::sqlite::close(take conn)                     -- linear `must`: cannot leak connection
  return Ok(listLength(doc.rows))
end
```

## Local Tests

```bash
# Pure-Spur packages & dynamic-lib audio
spur fmt --check packages/spur-*/src/*.spur examples/csv_to_sqlite/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-csv/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-toml/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-compress/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib \
  packages/spur-compress/src/{crc32,deflate_tables,deflate,deflate_decode,gzip,zlib,lz4}.spur \
  packages/spur-archive/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-http2/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-ws/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-dns/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-tls-pq/src/*.spur
spur test --native --stdlib=/path/to/spur/stdlib packages/spur-audio/src/*.spur

# Native-FFI SQLite (build standalone libspur_sqlite_ffi.a + run native Spur tests)
(cd packages/spur-sqlite/ffi && cargo clippy --all-targets -- -D warnings && cargo test)
ARCHIVE="$(bash packages/spur-sqlite/ffi/build_archive.sh)"
spur build --stdlib=/path/to/spur/stdlib --link "$ARCHIVE" \
  --entry spur::sqlite::runAllSqliteTests -o /tmp/spur_sqlite_tests packages/spur-sqlite/src/*.spur
/tmp/spur_sqlite_tests
```

## 6-Repo Spur Ecosystem

| Repository | Scope |
| --- | --- |
| [**`Spur-lang/spur`**](https://github.com/Spur-lang/spur) | Self-hosted compiler (`spur` / `spur3`), `spur-pkg`, lean core stdlib, pure-Spur runtime, proofs |
| [**`Spur-lang/spur-packages`**](https://github.com/Spur-lang/spur-packages) | **This repo** — 10 official packages (`csv`, `sqlite`, `toml`, `compress`, `archive`, `http2`, `ws`, `dns`, `tls_pq`, `audio`) |
| [**`Spur-lang/spur-gfx`**](https://github.com/Spur-lang/spur-gfx) | 2D/3D GPU engine, live Metal 3 / Vulkan 1.3 / WebGPU bindings, zero-JSPI `spur-web` browser runtime |
| [**`Spur-lang/spur-ui`**](https://github.com/Spur-lang/spur-ui) | Cross-platform Web / Desktop / Mobile UI router and deterministic iOS/Android `spur-mobile` bundlers |
| [**`Spur-lang/spur-ai`**](https://github.com/Spur-lang/spur-ai) | Pure-Spur LLM SDK (`spur::ai`) and n-dimensional tensor compute & autograd (`spur::tensor`) |
| [**`Spur-lang/spur-bootstrap`**](https://github.com/Spur-lang/spur-bootstrap) | Frozen Stage-0 Rust seed compiler for reproducible cold bootstrap (accepts `.spur` & `.sal`) |

## License

[MIT](./LICENSE)
