# Safety

## Reversible coding (M5)

Coding is **simulator only**. The bundled ECU addresses, DIDs, value encodings and TPMS banks are synthetic, not vehicle instructions. A `verified` flag records provenance; it does not enable hardware in this release. `--dry-run` validates proposed values and any supplied state and evidence paths offline, even if an adapter option is supplied. It never opens a connection, reads the car, or writes files. Coding does not change the separate, nonreversible DTC clear workflow.

1. Verify simulated ignition is on, supply is at least 12.2 V, engine and vehicle speeds are zero, and the adapter supports 11-bit CAN, the target bus, and ISO-TP segmentation.
2. Read VIN and the complete target DID. Save a new private JSON backup with the exact ECU, bus, DID, raw bytes and timestamp. Do not reuse a backup or trace filename. These files can contain VINs and TPMS IDs; keep them private.
3. Explicitly authorize the change with `--confirm`. Before writing, the application checks that the preconditions, VIN and original bytes still match. An already-set value needs no write.
4. Open the extended diagnostic session (`0x10 03`), make a single `0x2E` write, and read the complete DID back. The trace uses the same JSON-lines format as diagnostic traces; it records adapter commands and replies, not a physical CAN capture. Coding commands still require a simulator state and do not accept CLI replay as a substitute.

Coding does not send downloads or transfers (`0x34`, `0x36`), routines (`0x31`, empty allowlist), security access (`0x27`), or programming-session requests. A security denial stops the operation. A response-pending NRC can be followed by an acknowledgement in the same adapter exchange; the application does not resend. An interruption, missing final response, or failed readback leaves the outcome uncertain. Keep the backup and trace, read the current value, and do not blindly repeat.

Restore is a separate confirmed operation with its own backup and trace. It requires matching VIN, ECU, bus, DID and procedure. If the current value cannot be decoded, restore saves its exact raw bytes and warns before confirmation. That backup is marked `restorable: false` with the reason and is kept only for inspection. Restore is not automatic rollback or a guarantee against interruption.

### Simulator walkthrough

From a source checkout replace `car-diag` with `cargo run -p car-diag-cli --`. Run `coding init` once per simulated vehicle. A supplied `--state` must already exist for reads, writes, and restores. Do not run concurrent updates against the same state.

```sh
car-diag coding list
car-diag coding write auto-lock --overlay lexus-lx570-2013 --value '20 km/h' --dry-run
car-diag --sim coding init --state vehicle.json
car-diag --sim --trace lock.trace coding write auto-lock --overlay lexus-lx570-2013 \
  --value '20 km/h' --state vehicle.json --backup before-lock.json --confirm
car-diag --sim coding read auto-lock --overlay lexus-lx570-2013 --state vehicle.json
car-diag --sim --trace restore.trace coding restore before-lock.json \
  --state vehicle.json --backup before-restore.json --confirm
```

The two TPMS banks are independent. Ranking confidence does not prove an ID belongs to a vehicle; use a simulated export in this workflow.

```sh
car-diag --sim tpms sniff --wheels 5 --export ranked.csv
car-diag --sim tpms ids read --set main --state vehicle.json
car-diag --sim --trace tpms.trace tpms ids write --set alternate --from ranked.csv \
  --state vehicle.json --backup before-tpms.json --confirm
```
