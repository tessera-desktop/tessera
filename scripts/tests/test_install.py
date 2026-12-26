"""Distribution checks isolated from the host prefix and user services."""

import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from lib import build

ROOT = Path(__file__).resolve().parents[2]


class InstallTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.stage = self.root / "package root"
        self.home = self.root / "home"
        self.bin = self.root / "bin"
        self.bin.mkdir()

    def make(self, target, *options, success=True):
        result = subprocess.run(
            ["make", target, f"DESTDIR={self.stage}", f"BIN_DIR={self.bin}", *options],
            cwd=ROOT, capture_output=True, text=True,
            env={"PATH": os.defpath, "HOME": str(self.home)})
        self.assertEqual(result.returncode == 0, success, result.stderr)

    def test_protected_destinations(self):
        alias = self.root / "alias"
        alias.symlink_to(self.home / ".local")
        for path in ("", "/", "/tmp/..", self.home, self.home / ".local", alias / "share"):
            with self.subTest(path=path):
                self.make("check-destdir", f"DESTDIR={path}", success=False)

    # [INV-ARCH-183] All destinations must stay in the package tree.
    def test_escape_and_partial_failure(self):
        self.stage.mkdir()
        (self.stage / "usr").symlink_to(self.home)
        self.make("install-data", success=False)
        self.assertFalse(self.home.exists())
        (self.stage / "usr").unlink()
        self.make("install-data", "BINDIR=/../outside", success=False)
        self.assertFalse((self.root / "outside").exists())
        # An early failure must not be masked by a successful LICENSE copy.
        (self.stage / "usr/bin/tessera-session").mkdir(parents=True)
        self.make("install-data", success=False)
        self.assertFalse((self.stage / "usr/share/licenses").exists())

    def test_invalid_components_and_missing_binaries_fail_before_writes(self):
        for components in ("", "unknown", "all,unknown", "casting", "all,casting"):
            self.make("install-data", f"COMPONENTS={components}", success=False)
        self.make("install", success=False)
        self.assertFalse(self.stage.exists())

    def test_documented_components_and_session_binaries(self):
        # [INV-ARCH-182] Compare actual packages with the public install table.
        guide = (ROOT / "docs/how-to/build-and-run.md").read_text().replace("`", "")
        rows = re.findall(r"^\| ([^|\n]+) \| (/[^|\n]+) \| (core|agent) \|$", guide, re.M)
        self.assertEqual({src for src, _, _ in rows if src.startswith("data/")},
                         {str(p.relative_to(ROOT)) for p in (ROOT / "data").rglob("*") if p.is_file()})
        binaries = {Path(src).name: group for src, _, group in rows if src.startswith("target/release/")}
        self.assertEqual(set(binaries),
                         set(build.BINARIES))
        for binary in binaries:
            (self.bin / binary).write_text(binary)
        for component in ("core", "agent", "all", None):
            with self.subTest(component=component):
                self.stage = self.root / (component or "default")
                self.make("install", *([f"COMPONENTS={component}"] if component else []))
                groups = ("core", "agent") if component is None else (component,)
                expected = {dest for _, dest, group in rows if component == "all" or group in groups}
                actual = {"/" + str(p.relative_to(self.stage)) for p in self.stage.rglob("*") if p.is_file()}
                self.assertEqual(actual, expected)
                for dest in expected:
                    path = self.stage / dest[1:]
                    self.assertEqual(path.stat().st_mode & 0o777,
                                     0o755 if dest.startswith("/usr/bin/") else 0o644, dest)

    def test_template_preserves_literal_install_paths(self):
        self.make("install-data", "BINDIR=/opt/r&d/bin", "SYSTEMD_SYSTEM_UNIT_DIR=/opt/a|b")
        unit = (self.stage / "usr/lib/systemd/user/tessera.service").read_text()
        self.assertIn("ExecStart=/opt/r&d/bin/tessera\n", unit)
        self.assertIn("/opt/a|b/user@.service.d/", unit)

    def test_session_failure_survives_cleanup(self):
        self.make("install-data", "PREFIX=/opt/tessera")
        unit = self.stage / "opt/tessera/lib/systemd/user/tessera.service"
        self.assertIn("ExecStart=/opt/tessera/bin/tessera\n", unit.read_text())
        self.assertNotRegex(unit.read_text(), r"@[a-z]+@")
        wrapper = self.stage / "opt/tessera/bin/tessera-session"
        # Private PATH prevents contact with the user's service manager.
        result = subprocess.run([wrapper], env={"PATH": str(self.bin), "SHELL": ""}, capture_output=True)
        self.assertEqual(result.returncode, 1)
        for name in ("env", "sed"):
            (self.bin / name).symlink_to("/usr/bin/" + name)
        ctl = self.bin / "systemctl"
        ctl.write_text("""#!/bin/sh
echo "$*" >> "$LOG"
case "$*" in
  *is-active*) exit 3 ;;
  *--wait*) exit 17 ;;
esac
""")
        ctl.chmod(0o755)
        log = self.root / "calls"
        result = subprocess.run([wrapper], env={"PATH": str(self.bin), "SHELL": "", "LOG": str(log)})
        self.assertEqual(result.returncode, 17)
        calls = log.read_text().splitlines()
        self.assertIn("--user reset-failed tessera.service", calls)
        self.assertIn("tessera-shutdown.target", calls[-2])
        self.assertIn("unset-environment", calls[-1])
