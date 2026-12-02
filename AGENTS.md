# Repository instructions

- Maintain CLI → GUI feature parity. Every CLI feature must have a GUI equivalent. Ship each new CLI command with its GUI counterpart and register it in the parity mapping and test.
- Write code, comments, documentation, and user-facing text in English.
- Keep coding writes safe, reversible, and simulator-only. Do not bypass confirmation, backup, or readback requirements.
- Keep diagnostic workflows and safety policy in `cd-diag`, not in the CLI or GUI. Use validated, data-driven vehicle profiles and overlays rather than hard-coded vehicle rules.

See [Contributing](docs/CONTRIBUTING.md) for crate boundaries and checks.
