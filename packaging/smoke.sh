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
    deb_cli=/usr/bin/car-diag
else
    echo "Testing an extracted Debian package (use --install to install it)"
    dpkg-deb --extract "$1" "$work/deb"
    deb_cli="$work/deb/usr/bin/car-diag"
fi
tar -xzf "$2" -C "$work/tar"

shopt -s nullglob
tar_cli=("$work"/tar/car-diag-*/bin/car-diag)
if [[ "${REQUIRE_CLI:-0}" == 0 && ! -e "$deb_cli" ]] && (( ${#tar_cli[@]} == 0 )); then
    echo "No CLI was packaged; skipping CLI smoke tests"
    exit 0
fi
if (( ${#tar_cli[@]} != 1 )) || [[ ! -x "$deb_cli" || ! -x "${tar_cli[0]}" ]]; then
    echo "Expected exactly one executable CLI in each package" >&2
    exit 1
fi

echo "Smoke-testing CLI from the Debian package"
"$deb_cli" --sim connect-test
echo "Smoke-testing CLI from the release tarball"
"${tar_cli[0]}" --sim connect-test
if (( $# == 3 )); then
    echo "Smoke-testing CLI from the AppImage"
    APPIMAGE_EXTRACT_AND_RUN=1 "$3" --cli --sim connect-test
fi
