# Install Car Diag on Linux

Download the files for your version from the [Releases page](https://github.com/pjablonski44/car-diag/releases). Tagged builds target Ubuntu 24.04 LTS on x86-64. A release contains the binaries available at that tag: the command-line tool is installed as `car-diag` and the desktop app as `car-diag-gui`. A release without the GUI does not install a desktop shortcut or icon.

## Debian package (Ubuntu)

```sh
version=0.1.0
sudo apt install "./car-diag_${version}-1_amd64.deb"
car-diag --sim connect-test
```

Set `version` to the version you downloaded. APT installs dependencies and recommends `rtl-433` for optional TPMS radio capture. The package does not bundle `rtl_433`. Add `--no-install-recommends` to omit recommended packages. You can also pass the file to `sudo dpkg -i` if dependencies are already installed.

If the GUI is included, open **Car Diag** from your applications menu or run `car-diag-gui`. To uninstall, run `sudo apt remove car-diag`. Uninstall does not revoke group membership.

## AppImage or tarball

```sh
version=0.1.0
name="car-diag-${version}-linux-x86_64"
chmod +x "$name.AppImage"
./"$name.AppImage" --cli --sim connect-test

tar -xzf "$name.tar.gz"
./"$name/bin/car-diag" --sim connect-test
```

Run the AppImage without `--cli` to open the GUI when included. If FUSE is unavailable, start the AppImage with `APPIMAGE_EXTRACT_AND_RUN=1`. From the extracted tarball, launch `bin/car-diag-gui` directly when present. Desktop graphics and display services come from the host. Neither archive changes serial permissions or installs anything system-wide. For optional radio capture, install `rtl-433` separately.

Bundled data lives in `/usr/share/car-diag/` for the Debian package, `usr/share/car-diag/` inside the AppImage, and `share/car-diag/` under the unpacked tarball. Releases include the simulator profile plus any `profiles/` and `overlays/` data present at that tag. To select a profile by name, follow [Adding a vehicle profile](ADDING_VEHICLES.md) and copy the profile to the documented per-user directory. For releases that support OEM overlays, pass the overlay file path explicitly or use a built-in overlay name.

## Serial adapter permissions

The Debian package installs a udev rule that gives `dialout` group members read/write access (`0660`) to selected FTDI, CP210x, CH34x and PL2303 USB serial IDs. Some non-OBD peripherals use the same chips. On installation with `sudo`, the post-install script adds the invoking non-root user to `dialout`; it does not guess a user when run directly as root. For other formats or an unattended installation, use:

```sh
sudo adduser "$USER" dialout
```

Log out and back in to apply group membership. Unplug and reconnect the adapter if its permissions have not updated. The receiver for TPMS may require separate device access; see the [adapter setup guide](ADAPTER_SETUP.md) for connection and troubleshooting steps.

## Build locally

Use Rust stable, Python 3.11+, and `cargo-deb` 3.8.0 for Debian packages. Run these commands from the repository root:

```sh
cargo install cargo-deb --version 3.8.0 --locked
python3 packaging/build.py deb tar
```

For an AppImage, also install `squashfs-tools` and obtain linuxdeploy and an AppImage type-2 runtime for your architecture. The [release workflow](../.github/workflows/release.yml) lists the pinned releases, checksums and Ubuntu build dependencies.

```sh
python3 packaging/build.py appimage --linuxdeploy /path/to/linuxdeploy.AppImage --runtime /path/to/runtime-x86_64
```

Artifacts go to `target/dist/` by default. The tag workflow builds and publishes all three formats for stable tags such as `v0.1.0`.
