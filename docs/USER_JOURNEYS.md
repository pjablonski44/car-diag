# Car Diag user journeys

The desktop screenshots show **Simulator mode** on Ubuntu. The command output was captured from the simulator too. Neither demonstrates compatibility with a real vehicle or adapter. The examples use the packaged `car-diag` CLI; from a source checkout, substitute `cargo run -p car-diag-cli --`.

## 1. Connect an adapter for the first time

**Goal:** Confirm that the adapter works and see which control modules respond.

**Who:** An Ubuntu user with a USB STN1170 adapter, or a Bluetooth Classic adapter with serial support.

1. Download the Ubuntu `.deb` from [Releases](https://github.com/pjablonski44/car-diag/releases). From that directory, run `sudo apt install ./car-diag_<version>-1_amd64.deb`, replacing `<version>` with the downloaded version. Launch **Car Diag**. If installation added your account to `dialout`, log out and back in before using it.
2. Park, follow your vehicle manual for ignition, and plug the adapter into the OBD-II port and USB. In **Connection**, leave **Simulator mode** off, choose **USB serial**, then click **Scan ports**. Select the detected device, preferably the stable path under `/dev/serial/by-id/` if available, or enter its path manually.
3. If Ubuntu denies access, check the port with `ls -l /dev/ttyUSB0` (substitute your path). If the port belongs to `dialout` and you are not a member, run `sudo usermod -aG dialout "$USER"` and log out and back in. For a busy port, close other diagnostic apps and try `fuser /dev/ttyUSB0`. If ModemManager or brltty is involved, follow the device-specific advice in [Adapter setup](ADAPTER_SETUP.md#troubleshoot). Do not run Car Diag as root or disable a service you rely on.
4. **Bluetooth alternative:** Pair a Bluetooth Classic SPP adapter in Ubuntu Bluetooth Settings. Use the vendor's Linux instructions to expose an RFCOMM serial device, then choose **Bluetooth RFCOMM** and scan or enter its path, for example `/dev/rfcomm0`. Pairing alone may not create a serial device. The app does not pair adapters or support BLE-only dongles; use USB if an RFCOMM device is unavailable.
5. If you have a matching installed vehicle profile, select it in **Vehicle**, then return to **Connection** and click **Run connection test**. Check the adapter identity, supply voltage, protocol, and **Responded** lines. The test is read-only. Below, the simulated PCM (powertrain), TCM (transmission), and ABS all respond. On real hardware, a module that does not appear is not necessarily faulty: the test does not probe MS-CAN, and named probes depend on the profile.

![Read-only connection test showing simulated PCM, TCM, and ABS responses](images/journeys/connection.png)

## 2. Investigate a check-engine light

**Goal:** Record emissions fault codes and verify a clear only after diagnosing the issue.

**Who:** An owner checking a warning light after a repair; practice the clear in the simulator first.

1. In **Vehicle**, choose a matching installed profile or use **Generic OBD-II** if none matches. Simulator mode picks its synthetic profile automatically. Run the connection test again after changing the profile. Use **Read VIN** to cross-check the vehicle; a VIN prefix alone does not verify a profile.

   ![Vehicle screen with the automatically selected synthetic profile and a VIN reply](images/journeys/vehicle.png)

2. In **DTCs**, click **Read DTCs**. Note the ECU and whether each result is stored, pending, or permanent. In this run, the simulated ECU at `7E8` reported stored `P0171` and pending `P0133`. A code helps narrow down a symptom; it is not proof that a particular part has failed.

   ![Stored, pending, and permanent emissions codes before clearing](images/journeys/dtcs-read.png)

3. If clearing is appropriate, park with the engine off and ensure adequate voltage. Enter a new **Evidence file path** in an existing directory, tick **I confirm I want to erase emissions diagnostic history**, and click **Clear emissions DTCs**. This resets readiness. The evidence is a record, not a way to restore diagnostic history.

   ![DTC clear form with an evidence path and explicit confirmation checked](images/journeys/dtcs-confirm.png)

4. Check the acknowledgements and look for **Stored and pending readback verified**. Permanent codes are not cleared. If an ECU refuses or readback fails, keep the evidence and investigate rather than repeatedly clearing. Physical addressing and clear readback have only been exercised in simulation.

   ![Successful simulator clear with stored and pending readback verified and the permanent code still visible](images/journeys/dtcs-clear.png)

## 3. Diagnose rising fuel consumption

**Goal:** Compare measured lambda and fuel rate at similar operating points.

**Who:** A diesel owner who wants evidence before replacing a sensor.

1. In **Live PIDs**, choose a parameter such as **Engine speed** and click **Read sample**, or enable **Refresh every second**. Read values by ECU and check the units and profile notes. The parked simulator fixture below reports 0 rpm; an unsupported PID is not reported as zero.

   ![Live engine speed of zero rpm and a synthetic profile note](images/journeys/live-pids.png)

2. Run the read-only, CLI-only recipe with synthetic data:

   ```sh
   car-diag --sim recipe run lambda-fuel-use
   ```

   Selected lines from the simulator:

   ```text
   Overlay vw-golf-2015: Volkswagen Golf TDI 2015 CRUA (unverified)
   Sample 1
   Diesel engine ECU DID E202: Measured lambda = 1.100 ratio (outside range; expected 1.2–4)
   Diesel engine ECU PID 5E: Engine fuel rate = 2.600 L/h (within range; expected 1–4)
   Diesel engine ECU PID 0C: Engine speed = 1125.000 rpm (within range; expected 900–2400)
   Sample 3
   Diesel engine ECU DID E202: Measured lambda = 1.100 ratio (outside range; expected 1.2–4)
   Diesel engine ECU PID 5E: Engine fuel rate = 2.900 L/h (within range; expected 1–4)
   Diesel engine ECU PID 0C: Engine speed = 1575.000 rpm (within range; expected 900–2400)
   ```

3. Read the hints before interpreting the result: lambda stayed outside the **demo** range, and fuel rate rose within its range, but RPM rose too. Compare repeat measurements at similar RPM and load and account for regeneration before drawing a conclusion. This unverified recipe uses synthetic mappings and ranges, not Volkswagen service limits.

## 4. Identify sensors after fitting new wheels

**Goal:** Produce a shortlist of TPMS IDs to cross-check at the wheels.

**Who:** An owner with a new wheel set and unknown sensor IDs.

1. Use an RTL-SDR receiver (for example, a Blog V3 or a V4 with a compatible driver) and a receive antenna tuned to the fitted sensors. Check the sensor part number or service information for **315 MHz** or **433.92 MHz** rather than guessing from the vehicle alone. Install `rtl-433` and check it from the **TPMS** tab. See the [TPMS hardware guide](TPMS_HARDWARE.md) for antennas, drivers, and decoders.
2. With Simulator mode off, select the band, optionally enter a new **Capture / replay JSONL path**, and click **Start capture** while parked. Secure the equipment, let the capture run during the drive, and stop it after parking. Do not operate the laptop while driving. To try the same ranking without hardware, enable **Simulator mode** and click **Run noisy-drive simulator**.
3. Review hex and decimal IDs, confidence, and the frame rate. Without speed data the rate uses capture minutes; replay can use a synchronized OBD speed CSV, and the noisy-drive simulator supplies synthetic speed. Confidence is a ranking heuristic, not a probability. In the example, a nearby sensor transmits more frequently than any suggested sensor, yet ranks lower. Verify IDs at each wheel before relying on them.

   ![Simulated TPMS ranking showing four suggestions, confidence, and frames per drive minute](images/journeys/tpms-ranking.png)

4. Below the ranking, enter an unused path in **New export CSV path** and click **Export suggested IDs**. The CSV records hex IDs, decimal IDs, and confidence. This receive-only workflow does not transmit or register sensors.

   ![Simulator ranking with the suggested-IDs export controls visible](images/journeys/tpms-export.png)

## 5. Practice reversible coding in the simulator

**Goal:** Preview a change, preserve the original bytes, verify readback, and restore the original setting.

**Who:** A user rehearsing auto-lock or TPMS bank changes without touching a vehicle.

**Simulator only.** These CLI commands use synthetic settings and do not support hardware. Run the examples in a new working directory so output files do not already exist. Keep backups and traces private.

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
