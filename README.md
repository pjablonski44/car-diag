# car-diag
Native Linux OBD-II, vehicle diagnostics and TPMS project for Ubuntu. The desktop app and CLI support OBD-II diagnostics, receive-only TPMS capture and simulation.

This project is an experiment in coding with AI bots: Devin sessions collaborated on the design and implementation. Simulator tests do not establish compatibility with real vehicles or adapters.

See the [vehicle profile list and roadmap](docs/supported-vehicles.md) for bundled simulator overlays and planned models.

## Quick start

For a prebuilt Debian package, AppImage, or tarball, see the [Linux installation guide](docs/INSTALL.md).

Follow the [illustrated user journeys](docs/USER_JOURNEYS.md) for adapter setup, fault diagnosis, TPMS capture, and simulator-only coding.

```sh
cargo build --release
target/release/car-diag-gui
target/release/car-diag-cli --sim connect-test
target/release/car-diag-cli --sim dtc read
target/release/car-diag-cli --sim live 0C 0D 24 --samples 4
target/release/car-diag-cli --sim tpms sniff
```

The compiled app and CLI do not need a Rust, Python or Java runtime. In the desktop app, enable **Simulator mode** and run the connection test or the noisy-drive simulator in **TPMS** to try the workflows without hardware. For a real connection, use the wizard or follow the [Ubuntu adapter setup guide](docs/ADAPTER_SETUP.md), available under **Help** and linked from `car-diag-cli --help`. Bluetooth Classic requires an existing RFCOMM serial device; direct pairing and BLE are not implemented.

In **TPMS**, check `rtl_433`, select the band and enter a new JSONL path if you want to save the capture. Stop capture before replaying or exporting suggested IDs. Desktop live ranking uses radio capture time; replay can use an optional synchronized OBD speed CSV. The synthetic drive includes its own speed samples.

`--trace FILE` records adapter exchanges to a new file; inspect for sensitive vehicle data before sharing it. Use `--replay FILE` with the same diagnostic command to replay a trace offline (for simulator connection traces, use `connect-test --vehicle simulator`). Traces containing a command timeout or a serial baud-rate retry cannot be replayed. If serial fallback succeeds, capture a new trace at the working rate: use the baud reported by `connect-test` as `--baud RATE`, and choose a new trace file.

Emissions DTC clear requires explicit confirmation, verified stationary/engine-off conditions and a backup path: `--sim dtc clear --confirm --backup before-clear.txt`. Physical addressing and clear readback have been exercised in simulation only; real ECUs may reject this procedure. The opt-in hardware test checks connectivity and does not issue a clear. The evidence file cannot restore emissions readiness, freeze frames or diagnostic history.

Use `tpms sniff` with a supported RTL-SDR and `rtl_433`, or `tpms replay` with a saved JSON-lines capture. The [TPMS hardware guide](docs/TPMS_HARDWARE.md) covers frequencies, OBD speed correlation and exporting suggested IDs. The radio path does not program the ECU.

## Development

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

See [requirements](docs/REQUIREMENTS.md), [architecture](docs/DESIGN.md), [plan](docs/PLAN.md), [adding vehicles](docs/ADDING_VEHICLES.md), and [coding safety](docs/SAFETY.md).

Renovate opens Cargo and GitHub Actions update PRs and merges eligible updates after CI passes. Major updates and minor updates to 0.x Rust libraries stay manual. This repository follows the same policy as the infrastructure repository; both can be managed from the [Renovate dashboard](https://developer.mend.io/github/pjablonski44).
