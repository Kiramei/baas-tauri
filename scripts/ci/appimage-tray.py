"""Keep dynamically loaded tray dependencies on the AppImage build host's GLib ABI."""

import json
import subprocess
import sys
from pathlib import Path

MENU_LIBS = ("libdbusmenu-glib.so.4", "libdbusmenu-gtk3.so.4")


def config(overrides):
    # Both Ubuntu runners build natively. Follow SONAME symlinks before copying.
    triplet = subprocess.check_output(["gcc", "-print-multiarch"], text=True).strip()
    libdir = Path("/usr/lib") / triplet
    files = {
        f"/usr/lib/{name}": str((libdir / name).resolve(strict=True))
        for name in MENU_LIBS
    }
    linux = overrides.setdefault("bundle", {}).setdefault("linux", {})
    linux.setdefault("appimage", {}).setdefault("files", {}).update(files)
    return json.dumps(overrides)


def verify(root):
    libdir = (root / "usr/lib").resolve(strict=True)
    for name in MENU_LIBS:
        if not (libdir / name).resolve(strict=True).is_relative_to(libdir):
            raise SystemExit(f"{name} points outside the AppImage")
    # GTK's menu library must resolve its GLib companion inside the image.
    output = subprocess.check_output(
        ["ldd", "-r", str(libdir / MENU_LIBS[1])],
        stderr=subprocess.STDOUT,
        env={"LD_LIBRARY_PATH": str(libdir), "LC_ALL": "C", "PATH": "/usr/bin:/bin"},
        text=True,
    )
    if "undefined symbol:" in output or "not found" in output:
        raise SystemExit(f"Unresolved AppImage menu dependencies:\n{output}")
    if f"{MENU_LIBS[0]} => {libdir / MENU_LIBS[0]} " not in output:
        raise SystemExit(f"Unexpected libdbusmenu resolution:\n{output}")


if __name__ == "__main__":
    if sys.argv[1:2] == ["verify"]:
        verify(Path(sys.argv[2]))
    else:
        print(config(json.loads(sys.argv[1]) if len(sys.argv) > 1 else {}))
