#!/usr/bin/env python3
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
PACKAGING = ROOT / "packaging"
BINARY_NAMES = {
    "car-diag": "car-diag",
    "car-diag-cli": "car-diag",
    "car-diag-gui": "car-diag-gui",
}


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def build_binaries():
    output = run(
        "cargo", "build", "--locked", "--workspace", "--release", "--bins",
        "--message-format=json-render-diagnostics", cwd=ROOT, stdout=subprocess.PIPE, text=True,
    ).stdout
    binaries = {}
    for line in output.splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-artifact" and message.get("executable"):
            name = BINARY_NAMES.get(message["target"]["name"])
            if name:
                binaries[name] = Path(message["executable"])
    if not binaries:
        raise SystemExit("Cargo did not build a Car Diag binary")
    return binaries


def stage(payload, binaries):
    data = ROOT / "crates/cd-db"
    for name, binary in binaries.items():
        install(binary, payload / "bin" / name, executable=True)
    for directory in ("profiles", "overlays"):
        source = data / directory
        if source.is_dir():
            shutil.copytree(source, payload / "share/car-diag" / directory)
    # The built-in simulator profile predates the profiles directory.
    simulator = data / "src/simulator.json"
    packaged = payload / "share/car-diag/profiles/simulator.json"
    if simulator.is_file() and not packaged.exists():
        install(simulator, packaged)
    if "car-diag-gui" in binaries:
        install(PACKAGING / "car-diag.desktop", payload / "share/applications/car-diag.desktop")
        install(PACKAGING / "car-diag.svg", payload / "share/icons/hicolor/scalable/apps/car-diag.svg")


def install(source, destination, *, executable=False):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(0o755 if executable else 0o644)


def deb(work, payload, output, version):
    project = work / "debian-project"
    install(PACKAGING / "postinst", project / "scripts/postinst", executable=True)
    install(PACKAGING / "70-car-diag-obd.rules", payload / "lib/udev/rules.d/70-car-diag-obd.rules")
    if (ROOT / "docs/INSTALL.md").is_file():
        install(ROOT / "docs/INSTALL.md", payload / "share/doc/car-diag/INSTALL.md")

    assets = []
    for path in sorted(payload.rglob("*")):
        if path.is_file():
            destination = path.relative_to(payload)
            prefix = "" if destination.parts[0] == "lib" else "usr/"
            mode = "755" if destination.parts[0] == "bin" else "644"
            assets.append([os.path.relpath(path, project), prefix + destination.as_posix(), mode])

    (project / "Cargo.toml").write_text(
        f"""[package]
name = "car-diag"
version = "{version}"
edition = "2021"
description = "Vehicle diagnostics and TPMS tools for Linux"
repository = "https://github.com/pjablonski44/car-diag"
publish = false

[workspace]

[package.metadata.deb]
maintainer = "Car Diag Maintainers <pjablonski44@users.noreply.github.com>"
depends = "$auto, adduser"
recommends = "rtl-433"
section = "utils"
priority = "optional"
maintainer-scripts = "scripts"
assets = {json.dumps(assets, ensure_ascii=False)}
""",
        encoding="utf-8",
    )
    # Cargo metadata needs a target; --no-build packages the staged workspace binaries.
    (project / "src").mkdir()
    (project / "src/lib.rs").touch()
    run("cargo", "deb", "--no-build", "--no-strip", "--output", output, cwd=project)


def appimage(work, payload, output, linuxdeploy, runtime, binaries):
    appdir = work / "AppDir"
    shutil.copytree(payload, appdir / "usr")
    run(
        linuxdeploy, "--appdir", appdir, "--custom-apprun", PACKAGING / "AppRun",
        *[f"--deploy-deps-only={appdir / 'usr/bin' / name}" for name in binaries],
        env={**os.environ, "APPIMAGE_EXTRACT_AND_RUN": "1"},
    )
    (appdir / "AppRun").chmod(0o755)
    if "car-diag-gui" in binaries:
        icon = "usr/share/icons/hicolor/scalable/apps/car-diag.svg"
        for link, target in (
            ("car-diag.desktop", "usr/share/applications/car-diag.desktop"),
            ("car-diag.svg", icon),
            (".DirIcon", icon),
        ):
            path = appdir / link
            if not path.is_symlink() and not path.exists():
                path.symlink_to(target)
    # Build a type-2 image from the linuxdeploy AppDir. The CLI-only image
    # deliberately has no desktop metadata and needs no dummy desktop entry.
    squashfs = work / "payload.squashfs"
    run("mksquashfs", appdir, squashfs, "-noappend", "-all-root", "-processors", "2", "-quiet")
    with output.open("wb") as image:
        for path in (runtime, squashfs):
            with path.open("rb") as part:
                shutil.copyfileobj(part, image)
    output.chmod(0o755)


def main():
    parser = argparse.ArgumentParser(description="Build Linux release packages from workspace binaries")
    parser.add_argument("formats", nargs="*", metavar="FORMAT", help="deb, tar, or appimage")
    parser.add_argument("--output", type=Path, default=ROOT / "target/dist")
    parser.add_argument("--release-tag", help="Require a tag that matches the workspace version")
    parser.add_argument("--check-tag", action="store_true", help="Validate the release tag without building")
    parser.add_argument("--linuxdeploy", type=Path, help="linuxdeploy executable or AppImage")
    parser.add_argument("--runtime", type=Path, help="AppImage type-2 runtime for the host architecture")
    args = parser.parse_args()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version):
        parser.error("workspace version must be a stable version such as 0.1.0")
    expected_tag = f"v{version}"
    if args.release_tag is not None and args.release_tag != expected_tag:
        parser.error(f"release tag {args.release_tag!r} does not match workspace version {version!r} (expected {expected_tag!r})")
    if args.check_tag:
        if args.release_tag is None or args.formats:
            parser.error("--check-tag requires --release-tag and no formats")
        print(f"Release tag {expected_tag} matches the workspace version")
        return
    if not args.formats or set(args.formats) - {"deb", "tar", "appimage"}:
        parser.error("specify one or more package formats: deb, tar, appimage")
    arch = platform.machine()
    if "appimage" in args.formats and not (args.linuxdeploy and args.runtime):
        parser.error("appimage requires --linuxdeploy and --runtime")
    destination = args.output.resolve()
    destination.mkdir(parents=True, exist_ok=True)
    binaries = build_binaries()

    with tempfile.TemporaryDirectory(prefix="car-diag-package-", dir=destination) as temporary:
        work = Path(temporary)
        name = f"car-diag-{version}-linux-{arch}"
        payload = work / name
        stage(payload, binaries)
        if "tar" in args.formats:
            with tarfile.open(destination / f"{name}.tar.gz", "w:gz") as archive:
                archive.add(payload, arcname=name)
        if "appimage" in args.formats:
            appimage(work, payload, destination / f"{name}.AppImage", args.linuxdeploy.resolve(), args.runtime.resolve(), binaries)
        if "deb" in args.formats:
            deb_arch = run("dpkg", "--print-architecture", capture_output=True, text=True).stdout.strip()
            deb(work, payload, destination / f"car-diag_{version}-1_{deb_arch}.deb", version)


if __name__ == "__main__":
    main()
