# Adding a vehicle profile

The examples use the packaged `car-diag` command. From a source checkout, replace `car-diag` with `cargo run -p car-diag-cli --`.

New data is a JSON file, not a Rust change. Start from [the synthetic example](../crates/cd-db/src/simulator.json), but use only verified addresses and values for real vehicles.

1. Assign a unique lowercase ID made of letters, digits and hyphens, and set `version` to 1. Add a descriptive `name`, a specific `source` and `verified` (false until tested).
2. For each ECU, set a name and unique `request_id` and `response_id` in decimal, per bus. Set `bus` to `hs-can` (the default for existing profiles) or `ms-can`. The schema targets 11-bit CAN. Optional `vin_prefixes`, `engine_codes` and ECU `part_numbers` document applicability.
3. Optional legacy profile `dids` carry a decimal UDS DID, source and verification status, and a declarative `decoder` with byte offsets, widths, labels, units, scale and bias. Use the separate overlay format below for `uds read` and recipes. No executable code or write commands are supported in profiles.
4. Run `car-diag validate-vehicle profile.json`. For manual use, install it as `$XDG_DATA_HOME/car-diag/vehicles/<id>.json` (or `~/.local/share/car-diag/vehicles/<id>.json`) and run `car-diag --serial /dev/ttyUSB0 connect-test --vehicle <id>`. The profile probe uses only Mode 01 PID 00 on HS-CAN and skips MS-CAN targets. A negative result does not establish that a proprietary ECU is absent.
5. When proposing bundled data, include rights to redistribute it, exact model year/market/engine/ECU part and software versions, and anonymized raw sample/expected decoded values. Do not include VINs from a customer's car or OEM tool credentials.

The desktop Vehicle screen lists installed profiles and shows possible VIN-prefix matches after a read; it does not select a profile automatically. Optional `pid_descriptions` maps decimal Mode 01 PID numbers (JSON keys are strings, for example `{"13":"Vehicle-specific speed description"}`) to nonempty notes shown alongside the generic Live PIDs definition. Notes do not change the decoder or bypass the verification status of the profile.

For TPMS frequency selection, set the optional `tpms_market` to `europe`, `north-america`, or `japan` only if you can verify the vehicle's original market and sensor band. Mark the profile verified and supply an applicable VIN prefix longer than the three-character manufacturer code; do not assume the manufacturing country identifies the sales market. See the [TPMS hardware guide](TPMS_HARDWARE.md).

## OEM overlays and recipes

An overlay is a separate version-1 JSON file keyed by `vehicle.make`, `vehicle.model`, `vehicle.year` and `vehicle.engine`. Each entry in `ecus` identifies the bus and physical 11-bit request and response IDs; each ECU keys its DID definitions by the 16-bit `did`. The CLI does not infer OEM applicability from a VIN. Check the exact vehicle, market, engine, ECU part and firmware before choosing an overlay.

- Use [the bundled Toyota example](../crates/cd-db/overlays/toyota-land-cruiser-2013.json) as a template. The bundled Toyota/Lexus and Volkswagen addresses, DIDs, scaling and ranges are **synthetic and unverified**; the cited OEM portals provide service context, not those mappings. The CLI accepts them only with `--sim`.
- Record the specific `source` and `verified` flag both for the overlay and for every DID. Include a description, at least one diagnostic hint, and `fields` with labels, units, byte offsets and widths (1–4 bytes). The decoder computes `value = unsigned_big_endian * scale + bias`. Use true verification only for the exact target and confirmed raw-to-decoded values. On hardware, the CLI refuses unverified definitions.
- A recipe lists `watches` with an ECU ID and a `signal` (`kind` of `did` or `pid`, and decimal `id`). Use `field` (zero-based, default 0) to select a decoded field. Include `expected` as a minimum and maximum in the field's units, and `interpretation` text describing operating conditions and what a deviation may mean. Recipes print samples for comparison; they do not diagnose faults or change vehicle settings.
- Pass a JSON file path to `--overlay` to validate and load it for a DID read or recipe. If bundling a file, add it to the embed list in `cd-db/src/overlay.rs`. Run `cargo test -p cd-db` to check every bundled file and its unique vehicle key.

```sh
car-diag --sim uds read E120 --overlay lexus-lx570-2013 --ecu tpms
car-diag --sim recipe run transmission
car-diag --sim recipe run glow-plug
car-diag --sim recipe run lambda-fuel-use
```

For a known physical target without decoding metadata, use `uds read DID --request-id ID --response-id ID --bus hs-can` with hexadecimal identifiers. Only send to addresses and DIDs confirmed for your vehicle. The typed client offers DID reads, DTC reads by status, default/extended diagnostics and TesterPresent; the CLI reads in the current session without changing it. It does not add any UDS write or security-access service.

## CAN adapter support

UDS uses adapter-managed ISO-TP flow control and requires CAN receive filtering. The default is 11-bit CAN at 500 kbit/s on HS-CAN (`STP33` on STN, `ATTP6` on compatible ELM327 adapters). For fixed ELM protocol selection the client sends `ATM0` first: according to the [ELM327 datasheet](https://www.elmelectronics.com/wp-content/uploads/2017/01/ELM327DS.pdf), `ATSPn` saves a nonzero protocol, and a successful `ATTPn` can also save it if memory is enabled. For 125 kbit/s MS-CAN it requires an STN adapter with a wired MS-CAN interface and confirmed `STP53` support. Examples include MS-CAN-equipped Viaken STN1170 units and OBDLink EX or MX+ models. Check the exact hardware and firmware; unsupported presets report “bus unavailable on this adapter” rather than a missing ECU. Generic ELM327 clones are not supported for automatic MS-CAN switching, even if they have a manual switch.

For response-pending NRC `0x78`, the client accepts a final response from the target while the adapter transaction is still open. If the adapter closes the transaction before the final response, it reports the pending error without retransmitting. NRC `0x22` means conditions not correct; `0x31` means request out of range. See [Adapter setup](ADAPTER_SETUP.md) for serial, Bluetooth and connection troubleshooting.

## Add a simulator coding procedure (M5)

Add a `coding` array to a version 1 bundled overlay. Reference an existing ECU by its `ecu` ID; that entry supplies the bus and physical CAN addresses. Each procedure declares a unique `id`, a decimal `did`, the complete response `length` in bytes (1–64), its `source`, and `verified: false` for fixtures. Executable code, security settings and raw request templates are not accepted.

- For `layout.kind: "choice"`, set the zero-based byte `offset`, a nonzero bit `mask`, and a list of labelled `values` entries with `label` and `value`. Values are pre-shifted to their final bit positions and must fit the mask. Bits outside the mask are preserved.
- For `layout.kind: "tpms-ids"`, set the byte `offset`, `min_ids` and `slots` (four or five). Each slot holds one big-endian 32-bit ID. A trailing zero denotes an empty slot. Use a separate procedure and DID for each bank.
- Add corresponding synthetic behavior to `cd-sim` and test backup, readback and interrupted writes. The schema test loads every bundled overlay.

See the [Lexus fixture](../crates/cd-db/overlays/lexus-lx570-2013.json) and [coding safety rules](SAFETY.md). Marking data verified does not enable real-vehicle writes.
