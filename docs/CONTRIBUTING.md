# Contributing to car-diag

## Crate boundaries

- `cd-transport` owns byte I/O, recording, and replay. `cd-adapter` owns adapter commands and prompt handling. `cd-protocol` owns protocol encoding and parsing.
- `cd-db` owns diagnostic definitions and vehicle profiles. Add model-specific data to a validated profile rather than hard-coding it in a client. See [Adding vehicles](ADDING_VEHICLES.md).
- `cd-diag` owns diagnostic workflows and safety policy. Keep confirmation, preconditions, evidence, and readback in the service, not duplicated across clients.
- `cd-sim` supplies simulated responses for local tests. The CLI and future GUI translate user input into service calls and translate events and errors into user-facing output.

## Design and testing

- Keep the implementation simple (KISS). Prefer small functions with clear responsibilities to abstractions without a caller.
- Share validation, decoding, and safety rules at the lowest layer that owns them (DRY). Keep parsing, ranking, and business decisions independent of device or filesystem I/O where practical.
- Reuse trait-based I/O seams such as `Transport` so workflows can exercise the same adapter code in production and tests. Add traits where there's a real boundary to substitute, not for every type.
- Add unit tests alongside module logic and use simulator-backed tests for orchestration, failure paths, and CLI behavior. Hardware tests remain opt-in; simulator results are not proof of real vehicle compatibility.
- Keep code, comments, documentation, and user-facing strings in English.

Run the same local checks as CI:

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```
