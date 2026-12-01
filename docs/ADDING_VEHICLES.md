# Adding a vehicle profile

New data is a JSON file, not a Rust change. Start from [the synthetic example](../crates/cd-db/src/simulator.json), but use only verified addresses and values for real vehicles.

1. Assign a unique lowercase ID made of letters, digits and hyphens, and set `version` to 1. Add a descriptive `name`, a specific `source` and `verified` (false until tested).
2. For each ECU, set a name and unique `request_id` and `response_id` in decimal. The present schema targets 11-bit CAN. Optional `vin_prefixes`, `engine_codes` and ECU `part_numbers` document applicability; M1 does not auto-select from them.
3. Optional ECU `dids` carry a decimal UDS DID, source and verification status, and a declarative `decoder` with byte offsets, widths, labels, units, scale and bias (`value = unsigned_big_endian * scale + bias`). See [the generic data](../crates/cd-db/src/generic.json) for decoder shape. Its `id` field must be a byte; unique DID identity comes from the outer `did`. M1 validates enhanced data; automatic acquisition and applicability resolution are M4. No executable code or write commands are supported in profiles.
4. Run `car-diag-cli validate-vehicle profile.json`. For manual use, install it as `$XDG_DATA_HOME/car-diag/vehicles/<id>.json` (or `~/.local/share/car-diag/vehicles/<id>.json`) and run `car-diag-cli --serial /dev/ttyUSB0 connect-test --vehicle <id>`. The probe uses only Mode 01 PID 00; a negative result does not establish that a proprietary ECU is absent.
5. When proposing bundled data, include rights to redistribute it, exact model year/market/engine/ECU part and software versions, and anonymized raw sample/expected decoded values. Do not include VINs from a customer's car or OEM tool credentials.

The desktop Vehicle screen lists installed profiles and shows possible VIN-prefix matches after a read; it does not select a profile automatically. Optional `pid_descriptions` maps decimal Mode 01 PID numbers (JSON keys are strings, for example `{"13":"Vehicle-specific speed description"}`) to nonempty notes shown alongside the generic Live PIDs definition. Notes do not change the decoder or bypass the verification status of the profile.

For TPMS frequency selection, set the optional `tpms_market` to `europe`, `north-america`, or `japan` only if you can verify the vehicle's original market and sensor band. Mark the profile verified and supply an applicable VIN prefix longer than the three-character manufacturer code; do not assume the manufacturing country identifies the sales market. See the [TPMS hardware guide](TPMS_HARDWARE.md).
