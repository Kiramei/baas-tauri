"""Bundle the tray entry point and check the complete menu path at release time."""

import json
import subprocess
import sys
from pathlib import Path

INDICATOR = "libayatana-appindicator3.so.1"
TRAY_LIBS = (INDICATOR, "libdbusmenu-gtk3.so.4", "libdbusmenu-glib.so.4")


def config(overrides):
    triplet = subprocess.check_output(["gcc", "-print-multiarch"], text=True).strip()
    libdir = Path("/usr/lib") / triplet
    files = {
        f"/usr/lib/{name}": str((libdir / name).resolve(strict=True))
        for name in TRAY_LIBS
    }
    # Ayatana itself is dlopen'ed. Do not rely on linuxdeploy to walk
    # dependencies of a library it cannot discover from the main executable.
    deps = subprocess.check_output(
        ["ldd", str(libdir / INDICATOR)], env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"}, text=True
    )
    for line in deps.splitlines():
        name, sep, location = line.strip().partition(" => ")
        if sep and name.startswith("libayatana-"):
            path = Path(location.rsplit(" (", 1)[0])
            if not path.is_absolute():
                raise SystemExit(f"Unresolved build dependency: {line}")
            files[f"/usr/lib/{name}"] = str(path.resolve(strict=True))
    linux = overrides.setdefault("bundle", {}).setdefault("linux", {})
    linux.setdefault("appimage", {}).setdefault("files", {}).update(files)
    return json.dumps(overrides)


def verify(root):
    root = root.resolve(strict=True)
    libdir = (root / "usr/lib").resolve(strict=True)
    if not libdir.is_relative_to(root):
        raise SystemExit("AppImage library directory points outside the image")
    for name in TRAY_LIBS:
        path = (libdir / name).resolve(strict=True)
        if not path.is_relative_to(libdir) or not path.is_file():
            raise SystemExit(f"Invalid bundled library: {name}")

    # Start with the SONAME libappindicator-sys tries first. A host copy of
    # this library can require a newer GLib even when both menu libs resolve.
    result = subprocess.run(
        ["ldd", "-r", str(libdir / INDICATOR)],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env={"LD_LIBRARY_PATH": str(libdir), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
        text=True,
    )
    output = result.stdout
    if result.returncode or "undefined symbol:" in output or "not found" in output:
        raise SystemExit(f"Unresolved AppImage tray dependencies:\n{output}")
    for name in TRAY_LIBS[1:]:
        if f"{name} => {libdir / name} " not in output:
            raise SystemExit(f"Unexpected {name} resolution:\n{output}")
    for line in output.splitlines():
        name, _, location = line.strip().partition(" => ")
        if name.startswith("libayatana-"):
            path = Path(location.rsplit(" (", 1)[0])
            if path != libdir / name or not path.resolve(strict=True).is_relative_to(libdir):
                raise SystemExit(f"Host tray dependency: {line}")


if __name__ == "__main__":
    if sys.argv[1:2] == ["verify"]:
        verify(Path(sys.argv[2]))
    else:
        print(config(json.loads(sys.argv[1]) if len(sys.argv) > 1 else {}))
