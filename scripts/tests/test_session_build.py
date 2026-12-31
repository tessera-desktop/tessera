"""Session launcher tests. No network, real user session or native toolchain required."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from lib import build, optics, session

SCRIPTS = Path(__file__).resolve().parents[1]


VERSION = "1.2.3"
REV = "a" * 40
PORTICO_REV = "c" * 40
OPTICS = optics.SOURCES["optics"]
PORTICO = optics.SOURCES["portico"]
SOURCE = f"git+{OPTICS}?rev={REV}#{REV}"
PORTICO_SOURCE = f"git+{PORTICO}?rev={PORTICO_REV}#{PORTICO_REV}"
RELEASE = {"optics": {"version": VERSION, "revision": REV},
           "portico": {"version": "2.0.0", "revision": PORTICO_REV}}


class LogindSessionTests(unittest.TestCase):
    @patch.dict(os.environ, {"TESSERA_DEV_LOGIND_SESSION": "7"})
    @patch("subprocess.check_output")
    def test_service_only_uses_the_callers_active_local_vt(self, login):
        info = dict(Id="7", User=str(os.getuid()), Class="user", Type="tty",
                    Remote="no", LockedHint="no", Active="yes", VTNr="2", TTY="tty2", Seat="seat0")
        for key, value in dict(Id="8", User="-1", Active="no", LockedHint="yes",
                               Remote="yes", TTY="tty3", Seat="", Type="wayland").items():
            with self.subTest(key=key):
                login.return_value = "\n".join(f"{k}={v}" for k, v in dict(info, **{key: value}).items())
                with self.assertRaises(ValueError):
                    session.vt_name()
        login.return_value = "\n".join(f"{k}={v}" for k, v in info.items())
        self.assertEqual(session.vt_name(), "tty2")
        self.assertEqual(os.environ["XDG_SESSION_ID"], "7")
        self.assertEqual(os.environ["XDG_VTNR"], "2")
        self.assertEqual(os.environ["LIBSEAT_BACKEND"], "logind")


class SessionBuildTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "checkout"
        self.config = self.root / ".cargo/config.toml"
        self.config.parent.mkdir(parents=True)
        self.local = self.root.parent / "optics"
        self.portico = self.root.parent / "portico-local"
        self.trees = {"optics": self.local, "portico": self.portico}
        for tree in self.trees.values():
            tree.mkdir()
            (tree / "meson.build").touch()
        self.lib = self.local / "build/libs/gfx/liboptics_gfx.so.1.2.3"
        self.lib.parent.mkdir(parents=True)
        self.lib.touch()
        self.ui = self.portico / "build/libs/ui/libportico_ui.so.2.0.0"
        self.text = self.local / "build/libs/text/liboptics_text.so.1.2.3"
        for lib in (self.ui, self.text):
            lib.parent.mkdir(parents=True)
            lib.touch()
        self.search = f"{self.lib.parent}:{self.ui.parent}:{self.text.parent}"
        self.enterContext(patch.object(optics, "ROOT", self.root))
        self.enterContext(patch.dict(os.environ, {"XDG_CACHE_HOME": tmp.name}, clear=True))
        self.env = dict(os.environ)
        (self.root / "Cargo.toml").write_text(
            f'[workspace.dependencies]\noptics-build = {{git="{OPTICS}",rev="{REV}"}}\n'
            f'portico-ui = {{git="{PORTICO}",rev="{PORTICO_REV}"}}\n'
        )
        (self.root / "Cargo.lock").write_text(
            f'[[package]]\nsource = "{SOURCE}"\n[[package]]\nsource = "{PORTICO_SOURCE}"\n')
        self.portico_source = PORTICO_SOURCE
        self.calls = []
        self.source = SOURCE
        self.dynamic = False
        self.enterContext(patch.object(optics, "run", self.command))

    def test_launchers_reject_mismatched_worktrees(self):
        (self.root / ".git").touch()
        with patch.object(optics, "run", return_value="local"), self.assertRaisesRegex(ValueError, "local branch"):
            optics.local_checkout()
        self.config.write_text(f'[patch."{OPTICS}"]\n')
        with patch.object(optics, "run", return_value="main"), self.assertRaisesRegex(ValueError, "local branch"):
            optics.local_checkout()

    def command(self, *args, env=None, capture=False):
        self.calls.append((args, env))
        if args[:2] == ("cargo", "metadata"):
            return json.dumps({"packages": [{
                "name": "optics-build", "version": VERSION, "source": self.source,
                "manifest_path": str(self.local / "crates/optics-build/Cargo.toml"),
            }, {
                "name": "portico-ui", "version": "2.0.0", "source": self.portico_source,
                "manifest_path": str(self.portico / "crates/portico-ui/Cargo.toml"),
            }]})
        if args[0] == "git" and "rev-parse" in args:
            return RELEASE[args[2].name]["revision"]
        if args[:2] == ("meson", "install"):
            build_dir = args[args.index("-C") + 1]
            project = build_dir.parent.name
            setup = next(cmd for cmd, _ in self.calls if cmd[:3] == ("meson", "setup", build_dir))
            prefix = setup[setup.index("--prefix") + 1]
            staged = args[-1] / prefix.relative_to("/")
            for name in optics.COMPONENTS[project]:
                pc = staged / f"lib/pkgconfig/{project}-{name}.pc"
                pc.parent.mkdir(parents=True, exist_ok=True)
                pc.write_text(f"Version: {RELEASE[project]['version']}\n")
                (staged / f"lib/lib{project}_{name}.a").write_bytes(b"!<arch>\nfixture")
                (staged / f"lib/lib{project}_{name}.so").write_bytes(b"library")
                header = staged / f"include/{project}/{name}.h"
                header.parent.mkdir(parents=True, exist_ok=True)
                header.write_text("/* fixture */")
            if project == "optics":
                shader_abi = staged / "include/optics/gfx/shader_abi.h"
                shader_abi.parent.mkdir(parents=True)
                shader_abi.touch()
        if args[0] == "pkg-config":
            return str(Path(env["PKG_CONFIG_PATH"].split(os.pathsep)[0]).parents[1])
        if args[0] == "readelf":
            if args[-1] == self.ui:
                return f"(NEEDED) [{self.text.name}]\n(RUNPATH) [{self.text.parent}]"
            if self.dynamic and args[-1].name in build.GRAPHICS_CLIENTS:
                return (f"(NEEDED) [{self.lib.name}]\n(NEEDED) [{self.ui.name}]\n"
                        f"(RPATH) [{self.search}]")
            return ""

    def binaries(self, profile):
        directory = self.root / "target" / profile
        directory.mkdir(parents=True)
        for name in build.BINARIES:
            (directory / name).touch(mode=0o755)
        return directory

    def enable_patch(self):
        self.config.write_text(
            f"[patch.'{OPTICS}'] # developer checkout\n"
            'optics-build = { path = "../optics/crates/optics-build" }\n'
            f"[patch.'{PORTICO}']\n"
            'portico-ui = { path = "../portico-local/crates/portico-ui" }\n'
        )
        self.source = None
        self.portico_source = None
        self.dynamic = True

    def test_release_checks_every_shipped_binary_for_symbols(self):
        binaries = self.binaries("release")
        build.verify_binaries(binaries, None, require_stripped=True)
        inspected = {cmd[-1].name for cmd, _ in self.calls if cmd[0] == "readelf" and "-S" in cmd}
        self.assertEqual(inspected, set(build.BINARIES))
        with patch.object(optics, "run", return_value="  [30] .symtab   SYMTAB"):
            with self.assertRaisesRegex(ValueError, "retains a symbol table"):
                build.verify_binaries(binaries, None, require_stripped=True)
            build.verify_binaries(binaries, None)  # Debug and release-fast keep symbols.

    def test_only_auth_agent_may_link_polkit(self):
        binaries = self.binaries("release")
        self.assertIn("tessera-auth", build.BINARIES)
        for target in ("tessera-auth", "tessera", "tessera-shell"):
            def native_deps(*args, **kwargs):
                return "(NEEDED) [libpolkit-agent-1.so.0]" if args[-1].name == target else ""

            with self.subTest(target=target), patch.object(optics, "run", side_effect=native_deps):
                if target == "tessera-auth":
                    build.verify_binaries(binaries, None)
                else:
                    with self.assertRaisesRegex(ValueError, "links Polkit outside tessera-auth"):
                        build.verify_binaries(binaries, None)

    def test_canonical_ignores_sibling_and_shell_overrides(self):
        os.environ.update(OPTICS_BUILD_DIR="stale", OPTICS_DYNAMIC="1", OPTICS_SOURCE_DIR="stale",
                          PORTICO_BUILD_DIR="stale", PORTICO_SOURCE_DIR="stale")
        sibling_pc = self.local / "build/meson-uninstalled"
        sibling_pc.mkdir()
        (sibling_pc / "optics-gfx-uninstalled.pc").touch()
        os.environ["PKG_CONFIG_PATH"] = f"{sibling_pc}:/other/pc"
        self.config.write_text('[alias]\nx = "check"\n')
        expected = self.binaries("release")
        self.assertEqual(build.session_dir("", False), expected)
        cargo = [(cmd, env) for cmd, env in self.calls if cmd[0] == "cargo"]
        self.assertTrue(all("--locked" in cmd for cmd, _ in cargo))
        cmd, env = cargo[-1]
        self.assertIn("release", cmd)
        self.assertIn("tessera-shell-client", cmd)
        self.assertEqual(env["OPTICS_STATIC"], "1")
        self.assertEqual(Path(env["OPTICS_PREBUILT_DIR"]) / "lib/pkgconfig",
                         Path(env["PKG_CONFIG_PATH"].split(":")[0]))
        self.assertIn(REV, env["OPTICS_PREBUILT_DIR"])
        self.assertIn(PORTICO_REV, env["PORTICO_PREBUILT_DIR"])
        self.assertEqual(env["OPTICS_PREBUILT_DIR"], env["PORTICO_PREBUILT_DIR"])
        self.assertFalse(any(key.endswith("_USE_INSTALLED") for key in env))
        self.assertNotIn(str(sibling_pc), env["PKG_CONFIG_PATH"])
        self.assertTrue(env["PKG_CONFIG_PATH"].endswith(":/other/pc"))
        for key in ("OPTICS_BUILD_DIR", "OPTICS_DYNAMIC", "OPTICS_SOURCE_DIR",
                    "PORTICO_BUILD_DIR", "PORTICO_SOURCE_DIR"):
            self.assertNotIn(key, env)
        fetched = [cmd[-2:] for cmd, _ in self.calls if "fetch" in cmd]
        self.assertEqual(fetched, [(OPTICS + ".git", REV), (PORTICO + ".git", PORTICO_REV)])

    def test_pkg_config_search_order_includes_host_and_target_overrides(self):
        stale = self.portico / "old-sdk"
        stale.mkdir()
        (stale / "portico-ui-uninstalled.pc").touch()
        keys = ("PKG_CONFIG_PATH", "HOST_PKG_CONFIG_PATH", "TARGET_PKG_CONFIG_PATH",
                "PKG_CONFIG_PATH_x86_64-unknown-linux-gnu", "PKG_CONFIG_PATH_x86_64_unknown_linux_gnu")
        for key in keys:
            os.environ[key] = f"{stale}:/other/{key}"
        release = optics.build_env(None)
        pc = Path(release["OPTICS_PREBUILT_DIR"]) / "lib/pkgconfig"
        self.enable_patch()
        local = optics.build_env(self.trees)
        for key in keys:
            self.assertEqual(release[key], f"{pc}:/other/{key}")
            self.assertEqual(local[key], f"{self.portico}/build/meson-uninstalled:"
                                         f"{self.local}/build/meson-uninstalled:/other/{key}")

    def test_local_uses_locked_graph_and_builds_dynamic(self):
        self.enable_patch()
        os.environ.update(PKG_CONFIG_ALL_STATIC="1", PKG_CONFIG_DISABLE_UNINSTALLED="1",
                          OPTICS_SOURCE_DIR="stale", OPTICS_PREBUILT_DIR="stale")
        expected = self.binaries("release-fast")
        self.assertEqual(build.session_dir("", False), expected)
        self.assertFalse(any(cmd[0] == "git" for cmd, _ in self.calls))
        cmd, env = next(call for call in self.calls if call[0][:2] == ("cargo", "build"))
        metadata = next(cmd for cmd, _ in self.calls if cmd[:2] == ("cargo", "metadata"))
        self.assertIn("--locked", metadata)
        self.assertIn("--locked", cmd)
        self.assertEqual(env["OPTICS_BUILD_DIR"], str(self.local / "build"))
        self.assertEqual(env["OPTICS_DYNAMIC"], "1")
        self.assertNotIn("OPTICS_SOURCE_DIR", env)
        self.assertNotIn("OPTICS_PREBUILT_DIR", env)
        self.assertNotIn("PKG_CONFIG_ALL_STATIC", env)
        self.assertNotIn("PKG_CONFIG_DISABLE_UNINSTALLED", env)
        self.assertEqual(env["PORTICO_BUILD_DIR"], str(self.portico / "build"))
        self.assertEqual(env["PKG_CONFIG_PATH"].split(":"),
                         [str(self.portico / "build/meson-uninstalled"),
                          str(self.local / "build/meson-uninstalled")])
        gfx, ui = [cmd for cmd, _ in self.calls if cmd[:2] == ("meson", "compile")]
        self.assertIn("optics_gfx:shared_library", gfx)
        self.assertIn("optics_text:shared_library", gfx)
        for name in ("window", "app", "render", "ui"):
            self.assertIn(f"portico_{name}:shared_library", ui)
        setup = next(cmd for cmd, _ in self.calls if cmd[:3] == ("meson", "setup", self.portico / "build"))
        self.assertIn("-Drender=enabled", setup)
        self.assertIn(f"-Dpkg_config_path={self.local}/build/meson-uninstalled", setup)

    def test_private_library_search_path_is_scoped_to_commands(self):
        os.environ["LD_LIBRARY_PATH"] = "/third-party"
        session_env = optics.build_env(None)
        env = optics.build_env(None, for_command=True)
        lib = Path(env["PKG_CONFIG_PATH"].split(":")[0]).parent
        self.assertEqual(env["LD_LIBRARY_PATH"], f"{lib}:/third-party")
        self.enable_patch()
        env = optics.build_env(self.trees, for_command=True)
        self.assertIn(str(self.portico / "build/libs/app"), env["LD_LIBRARY_PATH"].split(":"))
        self.assertEqual(session_env["LD_LIBRARY_PATH"], "/third-party")
        self.assertEqual(os.environ["LD_LIBRARY_PATH"], "/third-party")

    def test_pacing_trace_options_reach_commands_only(self):
        trace = {"PORTICO_TRACE_PACE": "1", "PORTICO_TRACE_PACE_FILE": "/trace", "PORTICO_TRACE_PACE_FD": "7"}
        os.environ.update(trace)
        for local in (None, self.trees):
            if local:
                self.enable_patch()
            self.assertTrue(trace.keys().isdisjoint(optics.build_env(local)))
            command = optics.build_env(local, for_command=True)
            self.assertEqual({key: command[key] for key in trace}, trace)

    def test_profile_override_does_not_change_source(self):
        expected = self.binaries("debug")
        self.assertEqual(build.session_dir("debug", False), expected)
        cmd, env = next(call for call in self.calls if call[0][:2] == ("cargo", "build"))
        self.assertIn("dev", cmd)
        self.assertIn("--locked", cmd)
        self.assertEqual(env["OPTICS_STATIC"], "1")

    def test_warm_cache_works_offline_and_incomplete_cache_is_repaired(self):
        prefix = optics.install_release(RELEASE, self.env)
        self.calls.clear()
        offline = dict(self.env, CARGO_NET_OFFLINE="true")
        self.assertEqual(optics.install_release(RELEASE, offline), prefix)
        self.assertEqual(self.calls, [])
        (prefix / "lib/libportico_ui.a").unlink()
        with self.assertRaisesRegex(ValueError, "OFFLINE"):
            optics.install_release(RELEASE, offline)
        self.assertEqual(optics.install_release(RELEASE, self.env), prefix)
        self.assertTrue(optics.installed(prefix, RELEASE))

    def test_cache_detects_corruption_and_manifest_substitution(self):
        prefix = optics.install_release(RELEASE, self.env)
        offline = dict(self.env, CARGO_NET_OFFLINE="true")
        for path in ("lib/liboptics_gfx.a", "include/portico/ui.h", "include/optics/gfx/shader_abi.h", optics.MANIFEST):
            with self.subTest(path=path):
                (prefix / path).write_bytes(b"corrupt")
                with self.assertRaisesRegex(ValueError, "OFFLINE"):
                    optics.install_release(RELEASE, offline)
                optics.install_release(RELEASE, self.env)
                self.assertTrue(optics.cached(prefix, RELEASE))
        other = dict(RELEASE, portico=dict(RELEASE["portico"], revision="b" * 40))
        self.assertFalse(optics.cached(prefix, other))

    def test_invalid_install_is_never_published(self):
        def corrupt_staging(*args, **kwargs):
            result = self.command(*args, **kwargs)
            if args[:2] == ("meson", "install") and args[-3].parent.name == "portico":
                next(args[-1].rglob("libportico_ui.a")).write_bytes(b"")
            return result
        with patch.object(optics, "run", corrupt_staging):
            with self.assertRaisesRegex(ValueError, "incomplete Optics"):
                optics.install_release(RELEASE, self.env)
        self.assertFalse(list(self.root.parent.rglob(optics.MANIFEST)))

    def test_locked_source_must_match_the_manifest_commit(self):
        self.assertEqual(optics.resolve_graph(None), RELEASE)
        for source in (SOURCE[:-1] + "b", SOURCE.replace(REV, "b" * 40)):
            with self.subTest(source=source), self.assertRaisesRegex(ValueError, "locked Optics"):
                self.source = source
                optics.resolve_graph(None)
        self.source = SOURCE
        self.portico_source = PORTICO_SOURCE[:-1] + "b"
        with self.assertRaisesRegex(ValueError, "locked Portico"):
            optics.resolve_graph(None)

    def test_native_build_preserves_existing_source_tree(self):
        with self.assertRaises(FileExistsError):
            optics.compile_release(self.local, self.root, RELEASE, self.env)
        self.assertFalse(self.calls)

    def test_wrong_checkout_stops_before_meson(self):
        with self.assertRaisesRegex(ValueError, "Cargo.lock pins"):
            optics.install_release(dict(RELEASE, optics=dict(RELEASE["optics"], revision="b" * 40)), self.env)
        self.assertFalse(any(cmd[0] == "meson" for cmd, _ in self.calls))

    def test_transitive_build_helpers_must_share_the_patched_checkout(self):
        self.enable_patch()
        graph = json.loads(self.command("cargo", "metadata"))
        helper = {"name": "portico-build", "version": "0.0.1", "source": None,
                  "manifest_path": str(self.portico / "crates/portico-build/Cargo.toml")}
        graph["packages"].append(helper)
        with patch.object(optics, "run", return_value=json.dumps(graph)):
            optics.resolve_graph(self.trees)
        graph["packages"].append(helper)
        with patch.object(optics, "run", return_value=json.dumps(graph)), self.assertRaisesRegex(
                ValueError, "duplicate Portico"):
            optics.resolve_graph(self.trees)
        graph["packages"].pop()
        helper["manifest_path"] = str(self.local / "crates/portico-build/Cargo.toml")
        with patch.object(optics, "run", return_value=json.dumps(graph)), self.assertRaisesRegex(
                ValueError, "did not resolve"):
            optics.resolve_graph(self.trees)

    def test_unused_patch_or_unexpected_path_dependency_fails(self):
        self.source = None
        with self.assertRaisesRegex(ValueError, "locked Optics"):
            build.session_dir("", False)
        self.enable_patch()
        self.source = SOURCE
        with self.assertRaisesRegex(ValueError, "did not resolve"):
            build.session_dir("", False)

    def test_no_build_checks_existing_binaries_without_preparing_dependencies(self):
        expected = self.binaries("release")
        build.session_dir("", False)
        self.calls.clear()
        self.assertEqual(build.session_dir("", True), expected)
        self.dynamic = True
        with self.assertRaisesRegex(ValueError, "--build-only"):
            build.session_dir("", True)
        self.assertTrue(all(cmd[0] == "readelf" for cmd, _ in self.calls))

    def test_only_explicit_setup_refreshes_local_resolution(self):
        self.enable_patch()
        optics.resolve_graph(self.trees, refresh=True)
        self.assertNotIn("--locked", self.calls[-1][0])
        self.source = SOURCE
        self.portico_source = PORTICO_SOURCE
        optics.resolve_graph(None, refresh=True)
        self.assertIn("--locked", self.calls[-1][0])

    def test_config_must_be_a_regular_file(self):
        self.config.symlink_to(self.root / "missing")
        with self.assertRaisesRegex(ValueError, "regular Cargo"):
            optics.cargo_config()

    def test_reject_shadowed_config_and_mismatched_native_source(self):
        self.enable_patch()
        shadow = self.config.with_suffix("")
        shadow.touch()
        with self.assertRaisesRegex(ValueError, "both Cargo"):
            optics.local_checkout()
        shadow.unlink()
        with self.config.open("a") as file:
            file.write('[env]\nOPTICS_BUILD_DIR = {value="../other/build",relative=true}\n')
        with self.assertRaisesRegex(ValueError, "OPTICS_BUILD_DIR"):
            optics.local_checkout()
        self.assertEqual(self.calls, [])

    def test_local_config_cannot_redirect_selected_libraries(self):
        self.enable_patch()
        patch = self.config.read_text()
        for key, value in (
            ("OPTICS_PREBUILT_DIR", '"other"'),
            ("OPTICS_SOURCE_DIR", '{value="../optics",relative=true}'),
            ("OPTICS_GFX_BUILD_DIR", '"other"'),
            ("PORTICO_UI_SOURCE_DIR", '"other"'),
            ("PORTICO_BUILD_DIR", '{value="../optics/build",relative=true}'),
            ("PORTICO_UI_BUILD_DIR", '"other"'),
            ("PORTICO_PREBUILT_DIR", '"other"'),
            ("OPTICS_USE_INSTALLED", '"1"'),
        ):
            with self.subTest(key=key):
                self.config.write_text(patch + f"[env]\n{key} = {value}\n")
                with self.assertRaisesRegex(ValueError, key):
                    optics.local_checkout()
        self.assertEqual(self.calls, [])

    def test_partial_patch_is_not_a_release_build(self):
        self.config.write_text(f"[patch.'{OPTICS}']\noptics-gfx = {{path='x'}}\n")
        with self.assertRaisesRegex(ValueError, "incomplete Optics patch"):
            build.session_dir("", False)
        self.assertEqual(self.calls, [])

    def test_both_projects_must_be_patched(self):
        self.enable_patch()
        self.config.write_text(self.config.read_text().split(f"[patch.'{PORTICO}']")[0])
        with self.assertRaisesRegex(ValueError, "incomplete Portico patch"):
            optics.local_checkout()
        self.assertEqual(self.calls, [])

    def test_partial_or_mixed_patch_cannot_rewrite_lock(self):
        self.enable_patch()
        with (self.root / "Cargo.toml").open("a") as file:
            file.write(f'portico-ui-sys = {{git="{PORTICO}",rev="{PORTICO_REV}"}}\n')
        for extra in ("", 'portico-ui-sys = {path="../other/crates/portico-ui-sys"}\n'):
            with self.config.open("a") as file:
                file.write(extra)
            with self.assertRaisesRegex(ValueError, "incomplete Portico patch"):
                build.session_dir(None, False)
        self.assertEqual(self.calls, [])

    def test_no_build_rejects_changed_shared_libraries_and_shadowed_rpath(self):
        self.enable_patch()
        self.binaries("release-fast")
        build.session_dir("", False)
        for lib in (self.lib, self.ui, self.text):
            lib.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "binaries changed"):
                build.session_dir("", True)
            lib.write_bytes(b"")
        shadow = self.lib.parent.with_name("gfx-old")
        shadow.mkdir()
        (shadow / self.lib.name).touch()
        self.search = f"{shadow}:{self.search}"
        with self.assertRaisesRegex(ValueError, "needs .*liboptics_gfx"):
            build.session_dir("", True)

    def test_no_build_rejects_changed_local_headers(self):
        self.enable_patch()
        self.binaries("release-fast")
        build.session_dir("", False)
        (self.local / "include").mkdir()
        (self.local / "include/optics.h").touch()
        with self.assertRaisesRegex(ValueError, "sources or graphics dependencies"):
            build.session_dir("", True)

    def test_no_build_tracks_portico_sources_without_cargo_outputs(self):
        self.enable_patch()
        self.binaries("release-fast")
        build.session_dir("", False)
        crates = self.portico / "crates"
        (crates / "target").mkdir(parents=True)
        (crates / "target/example").touch()
        build.session_dir("", True)
        (crates / "Cargo.toml").touch()
        with self.assertRaisesRegex(ValueError, "sources or graphics dependencies"):
            build.session_dir("", True)

    def test_release_rejects_lone_dynamic_portico_dependency(self):
        binaries = self.binaries("release")
        with patch.object(optics, "run", return_value=f"(NEEDED) [{self.ui.name}]"):
            with self.assertRaisesRegex(ValueError, "Portico linkage"):
                build.verify_binaries(binaries, None)

    def test_no_build_checks_companions_in_custom_target_dir(self):
        expected = self.binaries("release")
        target = self.root / "build directory"
        expected.parent.rename(target)
        os.environ["CARGO_TARGET_DIR"] = target.name
        build.session_dir("", False)
        self.assertEqual(build.session_dir("", True), target / "release")
        (target / "release/tessera-shell").unlink()
        with self.assertRaisesRegex(ValueError, "missing .*tessera-shell"):
            build.session_dir("", True)

    def test_no_build_rejects_outdated_local_soname(self):
        self.enable_patch()
        self.binaries("release-fast")
        build.session_dir("", False)
        self.lib.unlink()
        with self.assertRaisesRegex(ValueError, "needs .*liboptics_gfx"):
            build.session_dir("", True)

    def test_no_build_rejects_unrecorded_outputs_and_changed_inputs(self):
        binaries = self.binaries("release")
        original = set(binaries.iterdir())
        with self.assertRaisesRegex(ValueError, "build record"):
            build.session_dir("", True)
        self.assertEqual(set(binaries.iterdir()), original)
        build.session_dir("", False)
        (binaries / "tessera-idle").write_bytes(b"replaced")
        with self.assertRaisesRegex(ValueError, "binaries changed"):
            build.session_dir("", True)
        (binaries / "tessera-idle").write_bytes(b"")
        (self.root / "crates").mkdir()
        (self.root / "crates/file.rs").write_text("changed")
        with self.assertRaisesRegex(ValueError, "sources or graphics dependencies"):
            build.session_dir("", True)
        (self.root / "crates/file.rs").unlink()
        lock = self.root / "Cargo.lock"
        lock.write_text(lock.read_text().replace(SOURCE, SOURCE[:-1] + "b"))
        with self.assertRaisesRegex(ValueError, "sources or graphics dependencies"):
            build.session_dir("", True)

    def test_paths_isolate_worktrees_instances_backends_and_targets(self):
        os.environ["XDG_RUNTIME_DIR"] = str(self.root)
        paths = session.paths("nested", None, build.bin_dir())
        other = []
        for backend, instance in [("nested", "two"), ("drm", "default")]:
            other.append(session.paths(backend, instance, build.bin_dir()))
        with patch.object(optics, "ROOT", self.local):
            other.append(session.paths("nested", None, build.bin_dir()))
        with patch.dict(os.environ, CARGO_TARGET_DIR="other"):
            other.append(session.paths("nested", None, build.bin_dir()))
        for key in paths:
            self.assertEqual(len({paths[key], *(entry[key] for entry in other)}), 5)
        for bad in ("..", "a/b", "."):
            with self.assertRaisesRegex(ValueError, "invalid instance"):
                session.paths("nested", bad, build.bin_dir())

    def test_cargo_config_target_dir_and_env_precedence(self):
        self.config.write_text('[build]\ntarget-dir = "outputs"\n')
        self.assertEqual(build.bin_dir(), self.root / "outputs/release")
        os.environ["CARGO_TARGET_DIR"] = "custom"
        self.assertEqual(build.bin_dir(), self.root / "custom/release")

    def test_capture_directory_honors_patch_and_profile_without_building(self):
        self.assertEqual(build.bin_dir(), self.root / "target/release")
        self.enable_patch()
        self.assertEqual(build.bin_dir(), self.root / "target/release-fast")
        os.environ.update(TESSERA_DEV_PROFILE="debug", CARGO_TARGET_DIR="custom")
        self.assertEqual(build.bin_dir(), self.root / "custom/debug")
        self.assertEqual(build.bin_dir("release"), self.root / "custom/release")
        self.assertEqual(self.calls, [])

    def test_nested_isolation_preview_and_argument_forwarding(self):
        binaries = self.binaries("release")
        os.environ.update(HOME=str(self.root), WAYLAND_DISPLAY="test",
                          XDG_RUNTIME_DIR=str(self.root))
        build.session_dir("", False)
        with patch("os.execvpe") as launch, patch("os.chdir"), patch("os.umask"):
            session.launch("nested", ["--no-build", "--", "--version"])
        program, command, env = launch.call_args.args
        self.assertEqual(command, [program, "--version"])
        self.assertEqual(env["TESSERA_BACKEND"], "nested")
        self.assertEqual(env["TESSERA_PREVIEW"], "dial")
        config = Path(env["XDG_CONFIG_HOME"]) / "tessera/config.toml"
        settings = optics.read_toml(config)["ipc"]["scope_executables"]
        self.assertEqual(settings["tessera-settings"], [str(binaries / "tessera-settings")])
        self.assertFalse((self.root / ".config/tessera/config.toml").exists())
        config.write_text("schema_version = 2\n")
        with patch.dict(os.environ, TESSERA_PREVIEW=""):
            env = session.environment("nested", binaries, session.paths("nested", None, binaries))
        self.assertNotIn("TESSERA_PREVIEW", env)
        self.assertEqual(config.read_text(), "schema_version = 2\n")

    def test_instance_lock_excludes_another_process_in_same_ipc_directory(self):
        def attempt(directory):
            return subprocess.run(
                [sys.executable, "-B", "-c",
                 "import sys, pathlib; from lib.session import instance_lock\n"
                 "with instance_lock(pathlib.Path(sys.argv[1])): pass", directory],
                cwd=SCRIPTS, capture_output=True, text=True, timeout=10)

        with session.instance_lock(self.root):
            duplicate = attempt(self.root)
            self.assertNotEqual(duplicate.returncode, 0)
            self.assertIn("already running", duplicate.stderr)
            self.assertEqual(attempt(self.root / "other").returncode, 0)
        self.assertEqual(attempt(self.root).returncode, 0)

    def test_drm_guards_and_environment(self):
        with patch("os.getuid", return_value=0), self.assertRaisesRegex(ValueError, "root"):
            session.check_session("drm")
        with patch("os.getuid", return_value=1000), patch("os.isatty", return_value=False):
            with self.assertRaisesRegex(ValueError, "spare Linux VT"):
                session.check_session("drm")
        os.environ.update(XDG_RUNTIME_DIR=str(self.root), WAYLAND_DISPLAY="test",
                          DISPLAY=":0", WAYLAND_SOCKET="3", HOME=str(self.root))
        dirs = session.paths("drm", "tty3", build.bin_dir())
        env = session.environment("drm", build.bin_dir(), dirs)
        self.assertEqual(env["TESSERA_BACKEND"], "drm")
        self.assertFalse(set(env) & {"WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"})

    def test_launchers_forward_options_and_propagate_failures(self):
        scripts = self.root / "scripts"
        scripts.mkdir()
        for backend in ("nested", "drm"):
            launcher = scripts / f"run-{backend}-session.sh"
            shutil.copy(SCRIPTS / launcher.name, launcher)
            helper = scripts / "dev.py"
            helper.write_text("import sys\nprint(' '.join(sys.argv[1:]))\n")
            result = subprocess.run(["sh", launcher, "--build-only", "--profile=debug"],
                                    capture_output=True, text=True, check=True)
            self.assertEqual(result.stdout.strip(), f"{backend} --build-only --profile=debug")
            helper.write_text("raise SystemExit(17)\n")
            result = subprocess.run(["sh", launcher, "--build-only"], capture_output=True)
            self.assertEqual(result.returncode, 17)

    def test_systemd_override_reuses_build_and_preserves_previous_on_failure(self):
        binaries = self.binaries("release")
        build.session_dir("", False)
        original = SCRIPTS
        scripts = self.root / "scripts"
        shutil.copytree(original / "lib", scripts / "lib")
        for name in ("dev.py", "use-systemd-session.sh"):
            shutil.copy(original / name, scripts)
        for name, body in (("systemctl", "exit 0"), ("readelf", "exit 0"), ("id", "echo 1000")):
            tool = scripts / name
            tool.write_text(f"#!/bin/sh\n{body}\n")
            tool.chmod(0o755)
        env = dict(os.environ, PATH=f"{scripts}:{Path(sys.executable).parent}:{os.defpath}",
                   XDG_CONFIG_HOME=str(self.root / "config"), XDG_RUNTIME_DIR=str(self.root / "run"))

        def invoke(*args, check=True):
            return subprocess.run(["sh", scripts / "use-systemd-session.sh", *args],
                                  env=env, capture_output=True, text=True, check=check)

        override = Path("systemd/user/tessera.service.d/99-tessera-dev.conf")
        runtime = self.root / "run" / override
        persistent = self.root / "config" / override
        invoke("--no-build")
        self.assertIn(f"ExecStart={binaries}/tessera", persistent.read_text())
        (binaries / "tessera-lock").write_bytes(b"stale")
        self.assertNotEqual(invoke("--no-build", "--runtime", check=False).returncode, 0)
        self.assertTrue(persistent.exists())
        self.assertFalse(runtime.exists())
        (binaries / "tessera-lock").write_bytes(b"")
        invoke("--no-build", "--runtime")
        self.assertFalse(persistent.exists())
        self.assertTrue(runtime.exists())
        invoke("--revert")
        self.assertFalse(runtime.exists())

    def test_hook_and_launcher_agree_on_patch_with_comments(self):
        self.enable_patch()
        scripts = self.root / "scripts"
        scripts.mkdir()
        original = SCRIPTS
        shutil.copytree(original / "lib", scripts / "lib")
        shutil.copy(original / "dev.py", scripts)
        subprocess.run(["git", "init", "-q", "-b", "local"], cwd=self.root, check=True)
        subprocess.run(["git", "add", "Cargo.lock"], cwd=self.root, check=True)
        hook = original.parent / ".githooks/pre-commit"
        result = subprocess.run(["sh", hook], cwd=self.root, capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("refusing to commit a locally patched Cargo.lock", result.stderr)
