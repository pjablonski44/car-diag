# Choose and connect an adapter on Ubuntu

The examples use the packaged `car-diag` command. From a source checkout, replace `car-diag` with `cargo run -p car-diag-cli --`.

## Choose an OBD-II dongle

- **USB (recommended for first use):** Pick an ELM327-compatible or STN adapter that exposes a Linux serial port. Viaken STN1170 USB is an intended example, not a hardware-certified model.
- **Bluetooth:** Choose Bluetooth Classic with Serial Port Profile (SPP), not a BLE-only model. Check the exact variant before buying.
- **Wi-Fi:** Look for an ELM-compatible dongle with a documented raw TCP endpoint.
- **DIY:** Use a documented vehicle-rated ELM/STN interface board with automotive power protection and proper bus transceivers. Match the USB-to-serial adapter's logic voltage on the bench first. Never connect a bare UART directly to the OBD-II connector.

Generic OBD-II success does not prove support for every ECU or bus. For a Viaken unit with HS-CAN/MS-CAN, check whether the exact model supports STN software switching. The CLI's `uds read` command supports [per-ECU bus selection](https://github.com/pjablonski44/car-diag/blob/main/docs/ADDING_VEHICLES.md#can-adapter-support) on compatible adapters. The ordinary connection test does not probe MS-CAN; do not treat an untested bus as a module failure.

## TPMS receiver and antenna

To listen for wheel sensors, buy an **RTL-SDR Blog V3 or V4**, or an equivalent receiver covering 315 and 433.92 MHz. The V4 needs a V4-capable librtlsdr; V3 is often simpler on older Ubuntu. Visit the [V4 driver guide](https://www.rtl-sdr.com/v4/) for supported packages.

Use a 315 or 433 MHz receive antenna or build a simple dipole: start with two approximately 24 cm elements for 315 MHz, or two 17 cm elements for 433.92 MHz. Match the fitted sensors' frequency. Secure the antenna and laptop away from airbags. Set up while parked and do not operate the equipment while driving. A compatible 125 kHz trigger can wake some spares; the SDR is receive-only. Install the Ubuntu packages with `sudo apt install rtl-sdr rtl-433`, then run `rtl_433 -V` to check the executable and `rtl_test -t` to check the receiver. If the device will not open, reconnect it, close other SDR apps, and check the Ubuntu or vendor USB udev rules. Do not run the app as root. For decoder selection and driver troubleshooting, see the [TPMS hardware guide](https://github.com/pjablonski44/car-diag/blob/main/docs/TPMS_HARDWARE.md).

## Connect and test

1. Park, plug in the adapter, and switch the ignition on with the engine off if the vehicle manual permits it. Close other diagnostic apps.
2. For **USB**, use **Scan ports** in the connection wizard. Prefer the stable path under /dev/serial/by-id when available. CLI equivalent (compare before and after plugging in): car-diag scan-ports, then car-diag --serial /dev/ttyUSB0 connect-test (substitute your path).
3. For **Bluetooth Classic**, pair the adapter in Ubuntu Bluetooth Settings. In **Manual**, enter its MAC address and documented RFCOMM channel. In **Auto**, expose an SPP serial TTY such as /dev/rfcomm0 using the vendor's Linux instructions, then scan. The app does not pair devices directly.
4. For **Wi-Fi**, join the dongle's network and enter the host and port from its manual. CLI equivalent: car-diag --tcp HOST:PORT connect-test. Use a trusted local connection and do not expose the port to the internet.
5. For **SocketCAN**, choose the Linux interface and enter the expected bitrate. Linux, not the app, configures the actual bitrate and brings up the interface; this may require administrator privileges. SocketCAN supports read-only 11-bit OBD and physical ISO-TP.
6. Run the read-only connection test. Check the adapter identity, voltage, vehicle protocol, and the list of responding ECUs. Select a matching installed vehicle profile to test named modules. An unconfirmed response does not establish a module fault.

## Troubleshoot

- **No USB serial port:** Replug the adapter and check lsusb. Try a data-capable cable and another port. If USB can see the device but no port appears, check the vendor's Ubuntu driver instructions.
- **Permission denied:** Run ls -l /dev/ttyUSB0 with your path. If the device belongs to dialout, run sudo usermod -aG dialout "$USER", then log out and back in. Do not run the app as root or make the device world-writable.
- **Port busy:** Close other diagnostic apps, then run fuser /dev/ttyUSB0 with your path. If the app or logs identify ModemManager or brltty, follow Ubuntu or adapter-vendor instructions for that device. Do not disable an accessibility or modem service you rely on. Unprivileged checks may not see every process.
- **No prompt or identity:** Check power, path, and Bluetooth pairing or Wi-Fi endpoint. The connection test tries common fallback baud rates; if needed, enter the baud rate from the adapter manual and retry.
- **Adapter replies but the vehicle does not:** Confirm ignition, plug seating, and protocol support. For compatible STN adapters, use the manual bus default or select a bus explicitly in OEM diagnostics. An ECU or request's declared bus overrides the default. The generic connection test does not try MS-CAN.

Try **Simulator mode** or `car-diag --sim connect-test` without hardware to see the diagnostic flow. This does not prove real hardware compatibility.
