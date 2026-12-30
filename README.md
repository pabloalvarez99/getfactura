# getfactura

[![CI](https://github.com/pabloalvarez99/getfactura/actions/workflows/ci.yml/badge.svg)](https://github.com/pabloalvarez99/getfactura/actions/workflows/ci.yml)
[![MIT license](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

getfactura is a local Rust application for preparing and reviewing Chilean invoice drafts through a browser or an HTTP API.

Prototype. Normal mode handles drafts only. The application does not issue tax-valid invoices or connect to Chile’s tax authority (SII). A separate `--prueba` mode generates synthetic tax documents in its own SQLite database.

## Why it exists

Preparing a sale for invoicing takes customer details, line items, discounts, and tax calculations. getfactura keeps that work on one machine. The browser and API use the same calculation engine, and the CLI can back up and restore the drafts.

![Draft list in the getfactura web interface](docs/capturas/borradores.png)

## Design decisions

1. Use exact decimal arithmetic for money. The engine rounds to the currency scale, with ties away from zero. API clients must send and read monetary values as JSON strings.
2. Ship one Linux executable with bundled SQLite and embedded web assets. There is no database service to run. The operator is responsible for taking backups and keeping them off the machine if they need to survive disk loss.
3. Bind HTTP only to `127.0.0.1`. The browser and API clients must run on the same machine.
4. Label browser previews and printouts `BORRADOR, sin validez tributaria`. Marking a draft complete leaves the label in place, so the printout is usable for review only.
5. Test interrupted writes against the compiled application. The harness kills the process and simulates power loss by replaying recorded disk operations. The simulated cases require a Linux-specific harness and assume the disk honors sync calls.

## Core crate dependencies

```mermaid
flowchart TD
    api --> motor
    puente --> motor
    motor --> storage
    motor --> fiscal
    motor --> domain
    storage --> fiscal
    fiscal --> domain
```

## Build and run on Linux

Use Rust 1.95.0, pinned in [`rust-toolchain.toml`](rust-toolchain.toml), and a C compiler for bundled SQLite.

```sh
cargo build --locked --release -p getfactura
./target/release/getfactura
```

Open <http://127.0.0.1:7373>. Add `--abrir` to launch the browser through `xdg-open`. The default database is `$XDG_DATA_HOME/getfactura/getfactura.db`, falling back to `~/.local/share/getfactura/getfactura.db`.

## Tests

Build the debug binary first. Integration tests start it as a subprocess.

```sh
cargo build --locked -p getfactura
cargo test --locked --workspace
```

Fiscal tests require `python3`, `openssl`, `xmllint`, `xmlsec1`, and `pdftotext` and `pdfimages` from poppler-utils. They download the SII schemas when the local copies are missing. Linux disk-full tests require `unshare`, `mount`, and permission to create an unprivileged user namespace.

For repeated interruption and recovery tests against the release binary, run `bash herramientas/probar-cortes.sh`.

## Repository map

| Path | Contents |
| --- | --- |
| [`crates/api`](crates/api) | Linux executable, HTTP routes, CLI, and browser UI |
| [`crates/motor`](crates/motor) | Application operations shared by HTTP and native callers |
| [`crates/domain`](crates/domain) | Draft validation, decimal totals, and tax profiles |
| [`crates/storage`](crates/storage) | SQLite migrations, backups, and recovery |
| [`crates/fiscal`](crates/fiscal) | Synthetic tax document generation |
| [`crates/envio`](crates/envio), [`crates/sii-falso`](crates/sii-falso) | Loopback submission client and fake SII server |
| [`crates/puente`](crates/puente), [`apps`](apps) | C interface and Swift apps for macOS and iPhone |
| [`tests`](tests) | Integration tests against the executable |
| [`docs/contrato.md`](docs/contrato.md) | HTTP and data contract |

## Limitations

Chile (`CLP`) is the only implemented tax profile. Live issuance would require real certificates and authorized folios, plus integration with the SII certification environment. The submission client is limited to loopback, and `--prueba` uses synthetic credentials and folios.

## License

[MIT](LICENSE). Third-party notices are available through `getfactura --licencias`.
