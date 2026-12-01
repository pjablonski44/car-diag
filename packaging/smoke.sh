#!/usr/bin/env bash
set -euo pipefail

install=0
if [[ "${CI:-}" == true || "${1:-}" == --install ]]; then
    install=1
fi
if [[ "${1:-}" == --install ]]; then
    shift
fi
if (( $# < 2 || $# > 3 )); then
    echo "Usage: bash packaging/smoke.sh [--install] PACKAGE.deb ARCHIVE.tar.gz [APP.AppImage]" >&2
    exit 2
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
source_data=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../crates/cd-db" && pwd)
mkdir "$work/tar"
if (( install )); then
    if ! command -v sudo >/dev/null || ! sudo -n true 2>/dev/null; then
        echo "Installing the Debian package requires noninteractive sudo" >&2
        exit 1
    fi
    echo "Installing the Debian package"
    sudo -n apt-get install -y --reinstall "$(realpath -- "$1")"
    dpkg -s car-diag | grep -Fx 'Status: install ok installed'
    rule=70-car-diag-obd.rules
    if [[ ! -f "/lib/udev/rules.d/$rule" && ! -f "/usr/lib/udev/rules.d/$rule" ]]; then
        echo "Expected an installed udev rule: $rule" >&2
        exit 1
    fi
    echo "Verified installed udev rule: $rule"
    deb_root=/usr
else
    echo "Testing an extracted Debian package (use --install to install it)"
    dpkg-deb --extract "$1" "$work/deb"
    deb_root="$work/deb/usr"
fi
tar -xzf "$2" -C "$work/tar"

shopt -s nullglob
tar_root=("$work"/tar/car-diag-*)
if (( ${#tar_root[@]} != 1 )) || [[ ! -d "${tar_root[0]}" ]]; then
    echo "Expected exactly one Car Diag release directory in the tarball" >&2
    exit 1
fi

expected="$work/expected-data"
mkdir "$expected"
for directory in profiles overlays; do
    if [[ -d "$source_data/$directory" ]]; then
        cp -R -- "$source_data/$directory" "$expected/$directory"
    fi
done
if [[ -f "$source_data/src/simulator.json" && ! -f "$expected/profiles/simulator.json" ]]; then
    mkdir -p "$expected/profiles"
    cp -- "$source_data/src/simulator.json" "$expected/profiles/simulator.json"
fi

check_data() {
    local label=$1 root=$2 directory
    for directory in "$expected"/*; do
        diff -qr -- "$directory" "$root/share/car-diag/${directory##*/}"
    done
    echo "Verified bundled data in the $label"
}

check_data 'Debian package' "$deb_root"
check_data 'release tarball' "${tar_root[0]}"
if (( $# == 3 )); then
    appimage=$(realpath -- "$3")
    mkdir "$work/image"
    (cd "$work/image" && "$appimage" --appimage-extract 'usr/share/car-diag/*' >/dev/null)
    image_root="$work/image/squashfs-root/usr"
    check_data 'AppImage' "$image_root"
fi

deb_cli="$deb_root/bin/car-diag"
tar_cli="${tar_root[0]}/bin/car-diag"
if [[ "${REQUIRE_CLI:-0}" == 0 && ! -e "$deb_cli" && ! -e "$tar_cli" ]]; then
    echo "No CLI was packaged; skipping CLI smoke tests"
    exit 0
fi
if [[ ! -x "$deb_cli" || ! -x "$tar_cli" ]]; then
    echo "Expected an executable CLI in each package" >&2
    exit 1
fi

echo "Smoke-testing CLI from the Debian package"
"$deb_cli" --sim connect-test
echo "Smoke-testing CLI from the release tarball"
"$tar_cli" --sim connect-test
if [[ -f "$expected/profiles/simulator.json" ]]; then
    "$deb_cli" validate-vehicle "$deb_root/share/car-diag/profiles/simulator.json"
    "$tar_cli" validate-vehicle "${tar_root[0]}/share/car-diag/profiles/simulator.json"
fi
if (( $# == 3 )); then
    echo "Smoke-testing CLI from the AppImage"
    APPIMAGE_EXTRACT_AND_RUN=1 "$appimage" --cli --sim connect-test
    if [[ -f "$expected/profiles/simulator.json" ]]; then
        APPIMAGE_EXTRACT_AND_RUN=1 "$appimage" --cli validate-vehicle "$image_root/share/car-diag/profiles/simulator.json"
    fi
fi
