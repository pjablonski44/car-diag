# Choose and connect an adapter on Ubuntu

## Choose a dongle

| Connection | What to look for |
| --- | --- |
| USB (recommended for first use) | An ELM327-compatible or STN adapter that exposes a Linux serial port. The Viaken STN1170 USB is the intended class of adapter; hardware compatibility has not been verified by this project. |
| Bluetooth | A Bluetooth Classic model with Serial Port Profile (SPP), such as an STN1170 variant that documents SPP. A Bluetooth LE-only dongle is not a serial port and is not supported by the current CLI. |
| Wi-Fi | An ELM-compatible dongle that exposes a raw TCP command interface. Check its manual for the network, host and port; not every Wi-Fi adapter uses the same address. |
| DIY | Start with a documented, vehicle-rated ELM/STN interface board that includes the appropriate bus transceivers and automotive power protection. Use the board vendor's matching USB-to-serial interface and verify its logic voltage on a bench setup first. A bare USB–UART board or generic CAN dongle is not an ELM/STN adapter; never wire a UART directly to an OBD connector. |

Generic OBD-II success does not prove support for every ECU or bus. For a Viaken unit with HS-CAN/MS-CAN, check whether the exact model supports STN software switching. The CLI's `uds read` command supports [per-ECU bus selection](ADDING_VEHICLES.md#can-adapter-support) on compatible adapters; the ordinary connection test does not probe MS-CAN. Do not treat an untested bus as a module failure. To **receive TPMS radio**, use a separate [RTL-SDR and antenna](TPMS_HARDWARE.md), not an OBD dongle.

## Connect and test

1. Park safely, plug the adapter into the OBD port and switch the ignition on with the engine off if the vehicle manual permits it. Close any other diagnostics apps that might own the connection.
2. Choose the transport:
   - **USB:** Run `car-diag-cli scan-ports` before and after connecting. Use the new port, preferably a stable path from `ls -l /dev/serial/by-id/` when available. Run `car-diag-cli --serial /dev/ttyUSB0 connect-test`, replacing the example path.
   - **Bluetooth Classic:** Pair the dongle in Ubuntu Bluetooth settings using the vendor's pairing instructions. Follow the adapter's Linux instructions to expose an SPP serial device. Pairing alone may not create a serial device. Once a TTY such as `/dev/rfcomm0` exists, run `car-diag-cli --serial /dev/rfcomm0 connect-test`. If the adapter only works through a vendor app or provides no usable TTY, use USB instead. Automatic pairing and direct BLE access are not implemented in the CLI.
   - **Wi-Fi:** Join the adapter's network, then run `car-diag-cli --tcp HOST:PORT connect-test` with the values from the manual. Use a trusted local connection; do not expose the dongle's port to the internet.
3. Read the output in order. The CLI initializes the adapter (including a serial baud fallback where applicable), reports identity and supply voltage if available, and checks for a vehicle protocol and ECU reply. The connection test sends no vehicle writes.

## If setup fails

| Symptom | Next step |
| --- | --- |
| No USB serial port appears | Reconnect and check `lsusb`; try a data-capable USB cable and another port. If USB sees the device but no serial port appears, consult the adapter vendor's Ubuntu driver instructions. |
| Serial permission denied | Check the device owner and group with `ls -l /dev/ttyUSB0` (substitute your path). If the device is owned by group `dialout`, add your user with `sudo usermod -aG dialout "$USER"`, then log out and back in. Do not run car-diag as root or make the device world-writable. |
| Serial device busy or adapter replies are intermittent | Close other apps and use `fuser /dev/ttyUSB0` with your path to check for another process. If your system logs point to ModemManager or brltty, follow Ubuntu or vendor instructions for that specific device; do not disable a service you rely on. |
| No adapter prompt or identity | Check power, the selected port or TCP endpoint, and that Bluetooth is still connected. If the manual specifies a serial rate, try `--baud RATE`. |
| Adapter replies but the vehicle does not | Confirm ignition and adapter seating, check the vehicle manual, and verify the adapter supports the protocol. A valid adapter identity alone does not confirm ECU communication. |

Try `car-diag-cli --sim connect-test` without hardware to see the normal diagnostic stages. This checks the simulated workflow, not the real adapter.
