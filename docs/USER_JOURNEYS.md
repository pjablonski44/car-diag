# Car Diag user journeys

The screenshots show Car Diag on Ubuntu. Unless noted, they show **Simulator mode** and do not demonstrate compatibility with a real vehicle or adapter.

## 1. Connect an adapter for the first time

**Goal:** Confirm that the adapter works and see which control modules respond.

**Who:** An Ubuntu user with a USB STN1170 adapter, or a Bluetooth Classic adapter with serial support.

1. Download the Ubuntu `.deb` from [Releases](https://github.com/pjablonski44/car-diag/releases). From that directory, run `sudo apt install ./car-diag_<version>-1_amd64.deb`, replacing `<version>` with the downloaded version. Launch **Car Diag**. If installation added your account to `dialout`, log out and back in before using it.
2. Park, follow your vehicle manual for ignition, and plug the adapter into the OBD-II port and USB. In **Connection**, leave **Simulator mode** off, choose **USB serial**, leave **Auto** selected, and click **Scan ports**. Prefer the stable path under `/dev/serial/by-id/` if available. Choose **Manual** to enter the device path, fixed baud rate and optional OBD protocol. For **Wi-Fi TCP**, join the dongle's network and enter its IP address and port from the adapter manual.

   ![Manual USB connection settings before an adapter is plugged in](images/journeys/connection-manual.png)
3. If Ubuntu denies access, check the port with `ls -l /dev/ttyUSB0` (substitute your path). If the port belongs to `dialout` and you are not a member, run `sudo usermod -aG dialout "$USER"` and log out and back in. For a busy port, close other diagnostic apps and try `fuser /dev/ttyUSB0`. If ModemManager or brltty is involved, follow the device-specific advice in [Adapter setup](ADAPTER_SETUP.md#troubleshoot). Do not run Car Diag as root or disable a service you rely on.
4. **Bluetooth alternative:** Pair a Bluetooth Classic SPP adapter in Ubuntu Bluetooth Settings. Choose **Bluetooth RFCOMM** → **Manual**, and enter the six-pair MAC address and the RFCOMM channel from the adapter manual. For **Auto**, follow the vendor's Linux instructions to expose an RFCOMM serial device such as `/dev/rfcomm0`, then scan. The app does not pair adapters or support BLE-only dongles.

   ![Manual Bluetooth Classic settings with MAC and RFCOMM channel fields](images/journeys/connection-bluetooth.png)
5. If you have a matching installed vehicle profile, select it in **Vehicle**, then return to **Connection** and click **Run connection test**. Check the adapter identity, supply voltage, protocol, and **Responded** lines. The test is read-only. Below, the simulated PCM (powertrain), TCM (transmission), and ABS all respond. On real hardware, a module that does not appear is not necessarily faulty: the test does not probe MS-CAN, and named probes depend on the profile.

The connection strip stays visible across tabs. **OBD ready** means standard OBD responded. **Adapter ready — OEM only** means the adapter initialized but standard OBD did not respond; use the OEM or connection-help link rather than assuming the adapter is disconnected.

![Read-only connection test showing simulated PCM, TCM, and ABS responses](images/journeys/connection.png)

For a Linux CAN interface instead of an ELM/STN adapter, choose **SocketCAN** and enter the interface name (for example, `can0`). The expected bitrate is informational: have an administrator configure and bring up the interface in Linux. This path supports read-only 11-bit OBD and physical ISO-TP.

![Manual SocketCAN settings with interface and informational bitrate](images/journeys/connection-socketcan.png)

For an STN adapter, **Manual** also offers a connection-wide HS-CAN/MS-CAN default for physical diagnostics. An ECU profile or explicit request bus overrides it. The generic emissions connection test still uses standard OBD and does not test MS-CAN modules automatically.

## 2. Investigate a check-engine light

**Goal:** Record emissions fault codes and verify a clear only after diagnosing the issue.

**Who:** An owner checking a warning light after a repair; practice the clear in the simulator first.

1. In **Vehicle**, choose a matching installed profile or use **Generic OBD-II** if none matches. Simulator mode picks its synthetic profile automatically. Run the connection test again after changing the profile. **Profile modules** groups expected targets by bus and labels observed replies; click a target to prefill its address in OEM without probing it. Use **Read VIN** to cross-check the vehicle; a VIN prefix alone does not verify a profile.

   ![Vehicle screen with the automatically selected synthetic profile and a VIN reply](images/journeys/vehicle.png)

2. In **DTCs**, click **Read DTCs**. Filter by ECU or select a code for details. In this run, the simulated ECU at `7E8` reported stored `P0171` and pending `P0133`. Select `P0171`, set frame `0` and PID `0C`, then click **Read freeze frame**. The snapshot shows engine speed when that ECU recorded the fault, not current RPM. Not every ECU or code has an attributable snapshot. A code is not proof that a particular part has failed. Enter a new report path and click **Export DTC report** to save the read results without clearing anything. The report does not replace the pre-clear evidence.

   ![Emissions fault table with the selected P0171 freeze frame before clearing](images/journeys/dtcs-read.png)

3. If clearing is appropriate, park with the engine off and ensure adequate voltage. Enter a new **Evidence file path** in an existing directory, tick **I confirm I want to erase emissions diagnostic history**, and click **Clear emissions DTCs**. This resets readiness. The evidence is a record, not a way to restore diagnostic history.

   ![DTC clear form with an evidence path and explicit confirmation checked](images/journeys/dtcs-confirm.png)

4. Check the acknowledgements and look for **Stored and pending readback verified**. Permanent codes are not cleared. If an ECU refuses or readback fails, keep the evidence and investigate rather than repeatedly clearing. Physical addressing and clear readback have only been exercised in simulation.

   ![Successful simulator clear with stored and pending readback verified and the permanent code still visible](images/journeys/dtcs-clear.png)

## 3. Diagnose rising fuel consumption

**Goal:** Compare measured lambda and fuel rate at similar operating points.

**Who:** A diesel owner who wants evidence before replacing a sensor.

1. In **Live PIDs**, expand **Select live PIDs**. Search by name, hexadecimal PID or unit, or start with the **Engine overview** or **Fuel trims** preset. Click **Read sample** to read the selection once, or enable continuous polling to update signals in turn. Read the source, sample age and last measured cadence beside each value. Choose **Value**, **Chart**, **Bar**, or **Gauge** for each PID. The optional combined chart overlays measurements that share a unit. An unsupported PID is not reported as zero.

   ![PID picker with available signals, presets, and selected signals](images/journeys/live-pids-picker.png)

2. Enter a new **PID log JSONL path** and click **Record to log**. When finished, click **Stop recording** and **Import log** on the same screen. Use **Play recording** or move the timeline slider to revisit readings without polling the vehicle. Turn off **Follow latest chart sample** to pan or zoom along the time axis. Click **Return to live PIDs** to exit analysis.

   ![An imported PID log showing the timeline slider and engine speed chart](images/journeys/live-pids.png)

   ![The imported PID log after moving the timeline cursor](images/journeys/live-pids-scrubbed.png)

3. With Simulator mode enabled and connected, open **OEM** and choose **Compare measured lambda and fuel rate** from the symptom recipes for the 2015 Volkswagen Golf TDI. Review the source and expected signals, then click **Run recipe**. In this demo, lambda stays outside the example range while fuel rate remains within its range. Compare repeat measurements at similar RPM and load and account for regeneration before drawing a conclusion. This unverified recipe uses synthetic mappings and ranges, not Volkswagen service limits.

   ![Selected lambda and fuel use recipe with expected ranges and simulator observations](images/journeys/oem-recipe.png)

## 4. Identify sensors after fitting new wheels

**Goal:** Produce a shortlist of TPMS IDs to cross-check at the wheels.

**Who:** An owner with a new wheel set and unknown sensor IDs.

1. Use an RTL-SDR receiver (for example, a Blog V3 or a V4 with a compatible driver) and a receive antenna tuned to the fitted sensors. Check the sensor part number or service information for **315 MHz** or **433.92 MHz** rather than guessing from the vehicle alone. Install `rtl-433` and check it from the **TPMS** tab. See the [TPMS hardware guide](TPMS_HARDWARE.md) for antennas, drivers, and decoders.
2. With Simulator mode off, select the band, optionally enter a new **Capture / replay JSONL path**, and click **Start capture** while parked. Secure the equipment, let the capture run during the drive, and stop it after parking. Do not operate the laptop while driving. To try the same ranking without hardware, enable **Simulator mode** and click **Run noisy-drive simulator**.
3. Review hex and decimal IDs, confidence, and the frame rate. Without speed data the rate uses capture minutes; replay can use a synchronized OBD speed CSV, and the noisy-drive simulator supplies synthetic speed. Confidence is a ranking heuristic, not a probability. In the example, a nearby sensor transmits more frequently than any suggested sensor, yet ranks lower. Verify IDs at each wheel before relying on them.

   ![Simulated TPMS ranking showing four suggestions, confidence, and frames per drive minute](images/journeys/tpms-ranking.png)

4. To analyze the recording later, enter the saved JSONL path and click **Replay saved capture** on the same screen. Select a **Sensor ID** below the ranking to inspect its pressure over time. Use **Play recording**, drag the cursor, or pan and zoom along the time axis. Supply the original speed CSV if you want to reproduce the speed-aware ranking.

   ![Replayed TPMS pressure timeline for a selected sensor](images/journeys/tpms-timeline.png)

5. Below the ranking, enter an unused path in **New export CSV path** and click **Export suggested IDs**. The CSV records hex IDs, decimal IDs, and confidence. This receive-only workflow does not transmit or register sensors.

   ![Simulator ranking with the suggested-IDs export controls visible](images/journeys/tpms-export.png)

## 5. Practice reversible coding in the simulator

**Goal:** Preview a change, preserve the original bytes, verify readback, and restore the original setting.

**Who:** A user rehearsing auto-lock or TPMS bank changes without touching a vehicle.

**Simulator only.** The **Coding** screen uses synthetic settings and cannot write to a real vehicle. Keep backups and traces private.

1. Enable **Simulator mode** and open **Coding**. Select `lexus-lx570-2013/auto-lock`, enter a new simulator state path, click **Initialize new state**, and then **Read current value**.
2. Choose **20 km/h**, enter unused backup and trace paths, and click **Preview change**. The preview opens no transport and writes no files. Check the last read value, proposed value, and backup path in the confirmation dialog before choosing **Write and verify**. Check the verified readback; expand **Last operation evidence and raw bytes** only if you need the byte-level record.

   ![Simulator coding confirmation showing the proposed auto-lock value and backup path](images/journeys/coding-preview.png)

3. Keep the same simulator state and use the original backup in **Restore from backup path**. Supply new backup and trace paths, click **Preview restore**, then **Restore backup**. Check that readback reports the original value.
4. To try TPMS IDs, run the synthetic drive in **TPMS**, then select the alternate-bank procedure under **Coding**. Choose **Use latest TPMS ranked suggestions** or enter an exported ranking CSV. Read the current bank, preview the proposed IDs, and use the same write and restore steps. The main bank is unchanged.

### CLI equivalent

The examples use the packaged `car-diag` CLI; from source, substitute `cargo run -p car-diag-cli --`. Use a new working directory so output files do not already exist.

1. Create a simulated vehicle state, then preview the auto-lock change. The preview checks supplied paths but does not create evidence or open a transport.

   ```sh
   car-diag --sim coding init --state vehicle.json
   car-diag --sim --trace lock.trace coding write auto-lock --overlay lexus-lx570-2013 \
     --value '20 km/h' --state vehicle.json --backup before-lock.json --dry-run
   ```

   ```text
   Created simulator state: vehicle.json
   Requested value: 20 km/h
   Dry run: no transport opened, no commands sent, and no files written.
   ```

2. Run the same change with explicit confirmation. The CLI saves the original raw bytes before writing. Read the setting in a separate invocation to check the saved state.

   ```sh
   car-diag --sim --trace lock.trace coding write auto-lock --overlay lexus-lx570-2013 \
     --value '20 km/h' --state vehicle.json --backup before-lock.json --confirm
   car-diag --sim coding read auto-lock --overlay lexus-lx570-2013 --state vehicle.json
   ```

   Selected simulator output (local paths shortened):

   ```text
   Backup saved to …/before-lock.json. Current: [A5, 81]; requested: [A5, 82].
   Value: 20 km/h
   Readback verified. Trace: …/lock.trace
   ```

   The separate read also printed `Value: 20 km/h`.

3. Restore the original backup against the **same state**, with new evidence paths.

   ```sh
   car-diag --sim --trace restore.trace coding restore before-lock.json \
     --state vehicle.json --backup before-restore.json --confirm
   ```

   ```text
   Backup saved to …/before-restore.json. Current: [A5, 82]; requested: [A5, 81].
   Value: 15 km/h
   Readback verified. Trace: …/restore.trace
   ```

4. To try the TPMS variant, generate a synthetic ranking CSV and apply the same preview, write, read, and restore sequence to the alternate bank. The main bank is not changed.

   ```sh
   car-diag --sim tpms sniff --wheels 5 --export ranked.csv
   car-diag --sim --trace tpms.trace tpms ids write --set alternate --from ranked.csv \
     --state vehicle.json --backup before-tpms.json --dry-run
   car-diag --sim --trace tpms.trace tpms ids write --set alternate --from ranked.csv \
     --state vehicle.json --backup before-tpms.json --confirm
   car-diag --sim tpms ids read --set alternate --state vehicle.json
   car-diag --sim --trace tpms-restore.trace coding restore before-tpms.json \
     --state vehicle.json --backup before-tpms-restore.json --confirm
   ```

   The separate read printed the five exported IDs:

   ```text
   00A1B201 (decimal 10596865)
   00A1B202 (decimal 10596866)
   00A1B205 (decimal 10596869)
   00A1B203 (decimal 10596867)
   00A1B204 (decimal 10596868)
   ```

   Restore returned `B1000001` through `B1000004` and reported `Readback verified.`. See [Coding safety](SAFETY.md) for how to handle a failed or interrupted operation.
