"""Select a profile once and verify each session build as a unit."""

import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import tempfile

from . import optics

# Cargo package names and their installed session executables.
PACKAGES = {
    "tessera": "tessera",
    "tessera-auth": "tessera-auth",
    "tessera-idle": "tessera-idle",
    "tessera-lock": "tessera-lock",
    "tessera-settings": "tessera-settings",
    "tessera-shell-client": "tessera-shell",
    "tessera-network-system": "tessera-networkd",
    "tessera-bluetooth-system": "tessera-bluetoothd",
    "tessera-mcp": "tessera-mcp",
    "tessera-nora": "tessera-nora",
}
BINARIES = tuple(PACKAGES.values())
GRAPHICS_CLIENTS = {"tessera", "tessera-shell", "tessera-lock", "tessera-settings"}


def profile_name(profile, local):
    profile = profile or os.getenv("TESSERA_DEV_PROFILE") or ("release-fast" if local else "release")
    if not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_-]*", profile):
        raise ValueError(f"invalid Cargo profile {profile!r}")
    return "dev" if profile == "debug" else profile


def target_dir():
    target = os.getenv("CARGO_TARGET_DIR") or os.getenv("CARGO_BUILD_TARGET_DIR")
    config = optics.cargo_config()
    if not target and config.is_file():
        target = optics.read_toml(config).get("build", {}).get("target-dir")
    return (optics.ROOT / (target or "target")).resolve()


def bin_dir(profile=None):
    """Resolve paths only. Offline replay and explicit measurements need no compiler."""
    return profile_dir(target_dir(), profile_name(profile, optics.local_checkout()))


def profile_dir(target, name):
    return target / ("debug" if name == "dev" else name)


def source_digest(root, inputs):
    # Include uncommitted work, even in an exported source tree without Git metadata.
    h = hashlib.sha256()
    for item in inputs:
        path = root / item
        if path.is_dir():
            files = []
            for folder, dirs, names in os.walk(path):
                # Portico has a nested Cargo workspace in crates/.
                dirs[:] = [d for d in dirs if d not in {"target", "__pycache__"}]
                files.extend(Path(folder) / name for name in names)
        else:
            files = [path]
        for file in sorted(files):
            if file.is_file():
                h.update(os.fsencode(file.relative_to(root)) + b"\0")
                h.update(bytes.fromhex(optics.digest(file)))
    return h.hexdigest()


def inputs(profile, local):
    root = optics.ROOT
    native = {}
    if local:
        for project, checkout in local.items():
            native[project] = {"checkout": str(checkout), "sources": source_digest(
                checkout, ["Cargo.toml", "crates", "include", "libs", "tools", "meson.build",
                           "meson_options.txt"])}
    else:
        lock = optics.read_toml(root / "Cargo.lock")
        for project, url in optics.SOURCES.items():
            sources = {pkg["source"] for pkg in lock.get("package", [])
                       if pkg.get("source", "").startswith(f"git+{url}?")}
            if len(sources) != 1:
                raise ValueError(f"expected one locked {project.title()} Git revision in Cargo.lock")
            native[project] = {"source": sources.pop()}
    return {
        "worktree": str(root), "profile": profile, "graphics": native,
        "sources": source_digest(root, ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
                                        optics.cargo_config(), "crates"]),
    }


def session_dir(profile, no_build):
    local = optics.local_checkout()
    profile = profile_name(profile, local)
    target = target_dir()
    binaries = profile_dir(target, profile)
    mode = "dynamic Optics and Portico" if local else "static Optics and Portico from locked Git releases"
    print(f"Session profile {profile}, {mode}", file=sys.stderr)
    stamp = binaries / ".tessera-session.json"
    if not no_build:
        binaries.mkdir(parents=True, exist_ok=True)
    if not binaries.is_dir():
        raise ValueError(f"missing {binaries}, run the launcher with --build-only")
    # Serialize publication and validation for wrappers sharing a target directory.
    lock_path = binaries / ".tessera-session.lock"
    if no_build and not lock_path.is_file():
        raise ValueError("missing session build record, rebuild with --build-only")
    with lock_path.open("rb" if no_build else "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_SH if no_build else fcntl.LOCK_EX)
        if no_build:
            if not stamp.is_file():
                raise ValueError("missing session build record, rebuild with --build-only")
            try:
                record = json.loads(stamp.read_text())
            except ValueError as error:
                raise ValueError("invalid session build record, rebuild with --build-only") from error
            if not isinstance(record, dict) or record.get("inputs") != inputs(profile, local):
                raise ValueError("session sources or graphics dependencies changed, rebuild with --build-only")
        else:
            env = optics.build_env(local)
            before = inputs(profile, local)
            packages = [arg for package in PACKAGES for arg in ("-p", package)]
            optics.run("cargo", "build", "--locked", "--profile", profile, "--target-dir", target,
                       *packages, env=env)
            if before != inputs(profile, local):
                raise ValueError("sources changed during compilation, rerun the build")
        libraries = verify_binaries(binaries, local)
        hashes = {name: optics.digest(binaries / name) for name in BINARIES}
        hashes.update({str(lib): optics.digest(lib) for lib in sorted(libraries)})
        if no_build:
            if record.get("binaries") != hashes:
                raise ValueError("session binaries changed, rebuild with --build-only")
        else:
            with tempfile.TemporaryDirectory(dir=binaries) as temp:
                pending = Path(temp) / stamp.name
                pending.write_text(json.dumps({"inputs": before, "binaries": hashes}, indent=2))
                pending.replace(stamp)
    return binaries


def verify_binaries(binaries, local, *, require_stripped=False):
    libraries = set()
    pending = [binaries / name for name in BINARIES]
    flags = ["-d", "--wide"]
    if require_stripped:
        flags.append("-S")
    while pending:
        binary = pending.pop()
        if not binary.is_file() or (binary.parent == binaries and not os.access(binary, os.X_OK)):
            raise ValueError(f"missing {binary}, run the launcher with --build-only first")
        section = optics.run("readelf", *flags, binary, capture=True)
        if require_stripped and re.search(r"\s\.symtab\s", section):
            raise ValueError(f"{binary} retains a symbol table, expected a stripped release")
        # ADR-0359. Native linkage bypasses Cargo's crate boundary checks.
        if binary.name != "tessera-auth" and re.search(
                r"\(NEEDED\).*?\[(?:.*/)?libpolkit-(?:agent|gobject)-1\.so", section):
            raise ValueError(f"{binary} links Polkit outside tessera-auth")
        needed = re.findall(r"\(NEEDED\).*?\[((?:.*/)?lib(?:optics|portico)_[a-z0-9_]+\.so[^\]]*)\]", section)
        components = {Path(lib).name.split(".")[0] for lib in needed}
        if (not local and needed) or (local and binary.name in GRAPHICS_CLIENTS
                                     and not {"liboptics_gfx", "libportico_ui"} <= components):
            raise ValueError(f"wrong Optics or Portico linkage in {binary}, rebuild with --build-only")
        paths = re.findall(r"\((?:RUNPATH|RPATH)\).*?\[([^\]]*)\]", section)
        search = [Path(entry.replace("$ORIGIN", str(binary.parent))).resolve()
                  for path in paths for entry in path.split(os.pathsep) if entry]
        for library in needed:
            name = Path(library).name
            project, component = name.removeprefix("lib").split(".")[0].split("_", 1)
            expected = local[project] / "build/libs" / component / name
            found = next((path / library for path in search if (path / library).is_file()), None)
            if not found or found.resolve() != expected.resolve():
                raise ValueError(f"{binary} needs {expected}, rebuild with --build-only")
            if expected not in libraries:
                # Check transitive dependencies against the owning SDK too.
                libraries.add(expected)
                pending.append(expected)
    return libraries
