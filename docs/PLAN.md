# Implementation plan

1. **M1 — Diagnostic foundation:** Cargo workspace, serial/TCP/recording/replay, raw SocketCAN backend, ELM/STN identity/capabilities, OBD-II framing, initial read-only UDS types, selected generic PID/DTC data, profile validation, simulator, CLI and local tests.
2. **M2 — TPMS radio:** hardware/dependency guide, rtl_433 JSON ingest, band/protocol setup, offline and live capture, movement/co-occurrence ranking, confidence and export.
3. **M3 — GUI:** native Ubuntu desktop app, adapter/vehicle setup and read-only connection wizard, logs, live graph and DTC views, TPMS radio workflow, simulation. Add BlueZ SPP/BLE and port-conflict diagnostics; use the connection worker and capture GUI smoke evidence.
4. **M4 — Enhanced diagnostics:** UDS session management, VIN/ECU matching, versioned OEM data and recipes for verified combinations, read-only HS-CAN/MS-CAN module diagnostics on compatible adapters (including Viaken), and legacy and raw CAN backend coverage where supported.
5. **M5 — Verified settings only:** data-gated safety, backup/diff/trace/read-back and simulator faults; verified door auto-lock and Toyota/Lexus TPMS set 1/2 where supported. Unsupported or unverified writes remain disabled. No flashing.
6. **M6 — Distribution:** compile on the oldest supported Ubuntu baseline; package .deb/AppImage and document setup, narrowly scoped udev rules and optional rtl_433. Prefer the distro dependency over bundling rtl_433 at first.
