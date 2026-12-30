# Contributing

getfactura keeps its domain terms, user messages, comments and documents in Spanish. Keep the language of the file you edit. Issues and pull requests can be written in Spanish or English.

## Setup

- Rust 1.95.0, pinned in `rust-toolchain.toml`, and a C compiler (SQLite is built from source).
- Tests also need Python 3, `openssl`, `xmllint`, `xmlsec1`, and `pdftotext` and `pdfimages` (poppler-utils). The first run downloads the SII XML schemas, so it needs network access.
- Node.js, only for the web UI tests in `crates/api/ui/ejemplos/`.
- macOS 14 and Xcode, only for the apps in `apps/`.

## Checks

CI runs these on Linux:

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

Depending on what you touch, also run:

| Area | Command |
|---|---|
| Storage, backups, migrations | `herramientas/probar-cortes.sh` |
| Folios and test documents | `herramientas/probar-folios.sh` |
| Linux installer | `instalacion/probar.sh <release binary>` |
| Web UI | `GETFACTURA_BIN=$PWD/target/debug/getfactura node --test crates/api/ui/ejemplos/pantalla.test.mjs` |
| Mac and iPhone apps | `apps/mac/armar.sh`, `apps/iphone/motor.sh && apps/iphone/armar.sh` |
| Dependencies | `python3 herramientas/licencias.py`, then commit `crates/api/licencias.txt` |

## Rules

- Money and quantities are never floating point. Use `rust_decimal`, decimal strings in JSON and `getfactura_domain::redondear`.
- `unsafe` is allowed only in `crates/puente/src/lib.rs`, with a `// SAFETY:` comment.
- A published migration in `crates/storage/src/migraciones/` is never edited. Add a new one.
- The server listens on `127.0.0.1` only. The program does not connect to the SII.
- A draft or test document must never look like an issued invoice.
- Dependencies are pinned to exact versions and must have a permissive license.
- Some tests read the contracts in `docs/`. If you change a route, error code or JSON shape, update the contract in the same commit.

## Data

Use invented data only. Never commit real RUTs, names or addresses, certificates, private keys, CAF files, databases or backups. Example emails use a `.invalid` domain.

## Pull requests

Keep each one to a single purpose and say how you tested it. Security problems go through [SECURITY.md](SECURITY.md), not through a public issue.

Contributions are accepted under the [MIT license](LICENSE).
