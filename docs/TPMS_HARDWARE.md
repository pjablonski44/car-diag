# TPMS hardware and capture on Ubuntu

The TPMS radio path is receive-only. An OBD-II adapter cannot hear a wheel sensor's radio transmissions. You need a USB RTL-SDR and antenna for radio capture; an ELM327/STN adapter is optional for a simultaneous vehicle-speed log.

## Hardware

- **RTL-SDR Blog V3** (RTL2832U/R820T2) or **V4** (RTL2832U/R828D), or an equivalent tuner covering 315 and 433.92 MHz. The V4 requires a V4-capable `librtlsdr`; older Ubuntu packages may see the dongle without tuning correctly. Check the [V4 driver guide](https://www.rtl-sdr.com/v4/) for supported packages and instructions. The V3 is usually simpler on older Ubuntu installations.
- Use a 315 or 433 MHz receive antenna, or a telescopic dipole adjusted for the selected band (approximately 24 cm or 17 cm per side, respectively). Place it upright near a window, secured so it cannot interfere with driving or an airbag. Secure the laptop and receiver and start capture before driving; do not operate the laptop while driving.
- A spare or second set not rotating may rarely transmit. A **compatible 125 kHz LF TPMS trigger tool** may wake individual sensors so the SDR can confirm their IDs. The SDR cannot send that trigger. A radio hit alone does not establish wheel position or which slot should be written to an ECU.

## Ubuntu setup

```sh
sudo apt update
sudo apt install rtl-sdr rtl-433
rtl_test -t
rtl_433 -V
rtl_433 -R help
```

The package is named `rtl-433`; the executable is `rtl_433`. Availability and available decoders vary by release. Check [rtl_433 upstream](https://github.com/merbanan/rtl_433) for a supported build if your package is unavailable, lacks your decoder, or has older drivers. The CLI expects JSON-lines output and the `-M time:unix:usec`, `-M level`, `-M protocol` and `-T` options; record the `rtl_433 -V` version and decoder number when reporting a problem.

- If no device opens, check `lsusb`, reconnect the dongle, and close other SDR applications. Make sure your distro or the receiver vendor's USB udev rules grant your user access; do not run car-diag as root.
- If the kernel DVB driver claims the interface, see `rtl_test` output and `lsmod | rg 'dvb_usb_rtl28xxu|rtl2832'` (or use `grep -E` if ripgrep is not installed). Follow the distro or vendor's guidance for releasing the interface; do not disable a driver needed by other TV tuners. V4 tuning problems may require the V4-aware library even when USB access works.
- Decoder numbers are from `rtl_433 -R help`, not RF frequencies. Use the default decoder set first, or enter one or more IDs in the desktop **Decoder IDs** field (separated by spaces or commas). In the CLI, use one or more `--protocol NUMBER` flags. Both ignore system and user `rtl_433.conf` files so they cannot change the selected band or decoders.

## Band and capture

Use the original sales market and fitted sensors, not your location: **315 MHz** is common for North American/Japanese vehicles and **433.92 MHz** in Europe. Imported cars and aftermarket kits may differ. Check service documentation or the label on a sensor, and try the other frequency in a separate capture if uncertain. Examples:

```sh
car-diag-cli tpms sniff --market japan --duration-seconds 3600 --raw-log capture.jsonl
car-diag-cli tpms sniff --band 433.92 --wheels 4 --raw-log capture.jsonl --export suggested.csv
```

A verified installed [vehicle profile](ADDING_VEHICLES.md) with both a model-level VIN prefix and a `tpms_market` may select a band via `tpms sniff --vin VIN`. It does not infer the market from the VIN's manufacturer/country code. Use `--vehicle PROFILE` to disambiguate matching installed profiles, or explicitly pick `--market`/`--band`. No real vehicle market mappings ship in this milestone.

Start an aligned read-only OBD speed log in a separate terminal on the same machine, and pass its path to `tpms sniff --speed-log speed.csv` or to replay. Set up before driving and use enough samples to cover the capture; the sample interval excludes adapter latency.

```sh
car-diag-cli --serial /dev/ttyUSB0 live 0D --samples 7800 --interval-ms 500 --speed-log speed.csv
car-diag-cli tpms replay capture.jsonl --speed-log speed.csv --wheels 4 --export suggested.csv
```

A saved rtl_433 log must contain Unix timestamps (seconds, optionally fractional) for alignment. Hexadecimal string IDs and decimal JSON numeric IDs are normalized into one numeric ID; Toyota string IDs, for example, are hexadecimal even without a prefix. The CSV contains uppercase hex (padded to at least eight digits), decimal IDs and confidence scores. Capture and export files are created without overwriting existing files. Logs contain nearby sensor IDs: avoid publishing identifying logs.

Rankings emphasize persistence across two-minute moving windows, co-occurrence, plausible and stable pressure/temperature, and a moving-versus-stopped detection contrast where both are observed. With fewer than three qualifying moving windows, ranking falls back to radio observations and caps confidence; when some windows qualify as moving, this fallback excludes known stopped windows. Frames per minute is a small, capped ranking signal so short bursts do not outweigh persistence. With OBD speed, it counts only frames in intervals where the speed sample at the start of the interval is above zero, divided by the total time in those intervals within the TPMS frame span. Without speed, it counts all frames and divides by elapsed capture time, including silent periods. Car Diag stores the elapsed time as a trailing JSON metadata line in saved captures with TPMS frames. Older and external captures without that line use the span of the timestamps recorded in the file; a zero-length span gives no rate. Scores are heuristics, not probabilities. Sensor cadence, antenna placement, dense traffic, under/overinflation, a recently stopped car and nearby vehicles can affect the result. Treat the four/five suggestions as candidates and verify them at each wheel before any programming. Missing sensors are not filled with low-confidence guesses.

No radio hardware is needed for `car-diag-cli --sim tpms sniff --wheels 4`; it synthesizes a one-hour drive with traffic, parked sensors and an aligned speed log. Use `tpms replay` for existing capture logs without an SDR.
