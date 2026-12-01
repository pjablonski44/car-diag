# car-diag
Native Linux OBD-II, vehicle diagnostics and TPMS project for Ubuntu. The current foundation includes a CLI, simulator and receive-only TPMS sniffer; the desktop interface and enhanced vehicle data are planned.

This project is an experiment in coding with AI bots: Devin sessions collaborated on the design and implementation. Simulator tests do not establish compatibility with real vehicles or adapters.

## Quick start

```sh
cargo build --release
target/release/car-diag-cli --sim connect-test
target/release/car-diag-cli --sim dtc read
target/release/car-diag-cli --sim live 0C 0D 24 --samples 4
target/release/car-diag-cli --sim tpms sniff
```

The compiled CLI does not need a Rust, Python or Java runtime. For a real connection, run `scan-ports`, then `--serial /dev/ttyUSB0 connect-test` or `--tcp HOST:PORT connect-test`. USB adapters sometimes require Ubuntu `dialout` group membership; try a stable `/dev/serial/by-id/` path where available. Bluetooth Classic works through an existing Bluetooth serial device; automatic discovery and pairing are not implemented yet.

`--trace FILE` records completed adapter exchanges to a new file; inspect for sensitive vehicle data before sharing it. Use `--replay FILE` with the same diagnostic command to replay it offline (for simulator connection traces, also pass `connect-test --vehicle simulator`).

Emissions DTC clear requires explicit confirmation, verified stationary/engine-off conditions and a backup path: `--sim dtc clear --confirm --backup before-clear.txt`. Real clearing cannot restore emissions readiness, freeze frames or diagnostic history from this evidence file.

Use `tpms sniff` with a supported RTL-SDR and `rtl_433`, or `tpms replay` with a saved JSON-lines capture. The [TPMS hardware guide](docs/TPMS_HARDWARE.md) covers frequencies, OBD speed correlation and exporting suggested IDs. The radio path does not program the ECU.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

See [requirements](docs/REQUIREMENTS.md), [architecture](docs/DESIGN.md), [plan](docs/PLAN.md), and [adding vehicles](docs/ADDING_VEHICLES.md).

Renovate opens Cargo and GitHub Actions update PRs and merges eligible updates after CI passes. Major updates and minor updates to 0.x Rust libraries stay manual. This repository follows the same policy as the infrastructure repository; both can be managed from the [Renovate dashboard](https://developer.mend.io/github/pjablonski44).
