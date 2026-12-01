#!/usr/bin/env bash
set -euo pipefail

if (( $# < 2 || $# > 3 )); then
    echo "Usage: bash packaging/smoke.sh PACKAGE.deb ARCHIVE.tar.gz [APP.AppImage]" >&2
    exit 2
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/tar"
dpkg-deb --extract "$1" "$work/deb"
tar -xzf "$2" -C "$work/tar"

deb_cli="$work/deb/usr/bin/car-diag"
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
