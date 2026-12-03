# CLI → GUI parity

Each row maps public CLI commands and arguments to the corresponding desktop control. Clap's help and version switches are application metadata, not diagnostic workflows.

| CLI command or argument | Desktop equivalent |
| --- | --- |
| `--sim`, `--serial`, `--tcp`, `--baud`, `--replay`, `--trace` | Simulator mode; Connection → Auto or Manual USB serial, Bluetooth RFCOMM (Auto scans paired serial devices; Manual takes MAC and channel), Wi-Fi host and port, manual OBD protocol and STN default bus, adapter JSONL replay and new trace. Coding has a separate write trace field. |
| Desktop-only SocketCAN | Connection → SocketCAN → Linux interface and informational expected bitrate. Read-only 11-bit OBD and physical ISO-TP; configure bitrate and bring the interface up outside the application. |
| `scan-ports` | Connection → Scan ports (the simulator is listed as a built-in mode). |
| `connect-test`, `connect-test --vehicle` | Vehicle → installed profile; Connection → Run connection test or explicit per-bus ECU probes. |
| `validate-vehicle`, `validate-vehicle path` | Vehicle → Vehicle profile JSON path → Validate profile. |
| `dtc`, `dtc read`, `dtc read --category` | DTCs → DTC category → Read DTCs. |
| `dtc export`, `dtc export --category`, `dtc export --output` | DTCs → read the selected category → enter a new report path → Export DTC report. |
| `dtc freeze-frame`, `dtc freeze-frame --frame`, `dtc freeze-frame --pid` | DTCs → Frame index and Snapshot PID → Read freeze frame. No prior DTC read is needed. If an addressed fault is selected, results are limited to its code and ECU. |
| `dtc clear`, `dtc clear --confirm`, `dtc clear --backup` | DTCs → Evidence file path, confirmation checkbox, Clear emissions DTCs. |
| `live`, `live pids`, `live --samples`, `live --interval-ms`, `live --speed-log` | Live PIDs → select and poll multiple PIDs, or use Batch sampling and speed CSV for arbitrary hexadecimal PIDs, count, interval and optional speed CSV. Per-PID displays and PID JSONL recording/import are desktop features. |
| `uds`, `uds read`, `uds read did`, `uds read --overlay`, `uds read --ecu`, `uds read --request-id`, `uds read --response-id`, `uds read --bus` | OEM → Read overlay DID or Read direct DID. An explicit ECU or request bus takes precedence over the connection-wide STN default. |
| `recipe`, `recipe run`, `recipe run name`, `recipe run --overlay`, `recipe run --samples`, `recipe run --interval-ms` | OEM → choose overlay and recipe, count, interval, Run recipe. |
| `uds read --can-bitrate`, `recipe run --can-bitrate` | Connection → Manual → choose an ELM CAN protocol at 250 or 500 kbit/s. OEM reads use that HS-CAN bitrate. |
| `coding`, `coding list` | Coding → Procedure selector. |
| `coding init`, `coding init --state` | Coding → Simulator state path → Initialize new state. |
| `coding read`, `coding read procedure`, `coding read --overlay`, `coding read --state` | Coding → Procedure, optional state, Read current value. |
| `coding write`, `coding write procedure`, `coding write --overlay`, `coding write --value`, `coding write --state`, `coding write --backup`, `coding write --dry-run`, `coding write --confirm` | Coding → procedure, new value, state, backup, Preview change, Write and verify. |
| `coding restore`, `coding restore from`, `coding restore --state`, `coding restore --backup`, `coding restore --dry-run`, `coding restore --confirm` | Coding → Restore from backup path (prefilled after a write), state, new backup, Preview restore, Restore backup. |
| `tpms`, `tpms sniff`, `tpms sniff --band`, `tpms sniff --market`, `tpms sniff --vin`, `tpms sniff --vehicle`, `tpms sniff --duration-seconds`, `tpms sniff --protocol`, `tpms sniff --raw-log`, `tpms sniff --speed-log`, `tpms sniff --wheels`, `tpms sniff --export` | TPMS → capture band or market/VIN selection, duration, decoder IDs, capture and speed paths, wheels, Start capture or Run noisy-drive simulator, export. |
| `tpms replay`, `tpms replay log`, `tpms replay --speed-log`, `tpms replay --wheels`, `tpms replay --export` | TPMS → Capture / replay JSONL path, optional speed CSV, wheels, Replay saved capture, Export suggested IDs. The same ranking and pressure timeline work for new and imported captures. |
| `tpms ids`, `tpms ids read`, `tpms ids read --set`, `tpms ids read --overlay`, `tpms ids read --state` | Coding → select main or alternate TPMS procedure and state, then Read current value. |
| `tpms ids write`, `tpms ids write --set`, `tpms ids write --overlay`, `tpms ids write --from`, `tpms ids write --state`, `tpms ids write --backup`, `tpms ids write --dry-run`, `tpms ids write --confirm` | Coding → select TPMS bank, use the latest ranking or choose its CSV, enter state and evidence paths, preview and confirm. |
