"""Exercise AppImage verification without depending on the runner's GTK version."""

import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


@unittest.skipUnless(sys.platform == "linux" and shutil.which("gcc"), "Linux ELF test")
class TrayTest(unittest.TestCase):
    def setUp(self):
        self.module = runpy.run_path(str(Path(__file__).with_name("appimage-tray.py")))
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.libs = self.root / "usr/lib"
        self.libs.mkdir(parents=True)
        self.indicator, self.gtk, self.glib = self.module["TRAY_LIBS"]
        self.build(self.glib, "void menu(void) {}")
        self.build(self.gtk, "void menu(void); void gtk(void) {menu();}", self.glib)

    def build(self, name, source, *deps):
        subprocess.run(
            ["gcc", "-shared", "-fPIC", "-Wl,-soname," + name, "-o", name,
             "-x", "c", "-", "-L.", *["-l:" + dep for dep in deps]],
            cwd=self.libs, input=source, text=True, check=True,
        )

    def test_missing_indicator(self):
        with self.assertRaises(FileNotFoundError):
            self.module["verify"](self.root)

    def test_indicator_not_just_menu(self):
        self.build(self.indicator, "void gtk(void); void tray(void) {gtk();}", self.gtk)
        self.module["verify"](self.root)
        self.build(
            self.indicator,
            "void gtk(void); void g_once_init_leave_pointer(void);"
            "void tray(void) {gtk(); g_once_init_leave_pointer();}",
            self.gtk,
        )
        with self.assertRaisesRegex(SystemExit, "g_once_init_leave_pointer"):
            self.module["verify"](self.root)

    def test_external_menu_symlink(self):
        self.build(self.indicator, "void gtk(void); void tray(void) {gtk();}", self.gtk)
        menu = self.libs / self.glib
        moved = menu.rename(self.root / "outside.so")
        menu.symlink_to(moved)
        with self.assertRaisesRegex(SystemExit, "Invalid bundled"):
            self.module["verify"](self.root)

    def test_transitive_ayatana_link_cannot_escape(self):
        helper = "libayatana-test.so.1"
        self.build(helper, "void helper(void) {}")
        self.build(
            self.indicator,
            "void gtk(void); void helper(void); void tray(void) {gtk(); helper();}",
            self.gtk, helper,
        )
        self.module["verify"](self.root)
        link = self.libs / helper
        link.symlink_to(link.rename(self.root / helper))
        with self.assertRaisesRegex(SystemExit, "Host tray dependency"):
            self.module["verify"](self.root)
