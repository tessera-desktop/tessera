"""Select the Cargo graphics dependencies and prepare matching native libraries."""

import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

try:
    import tomllib
except ModuleNotFoundError:
    sys.exit("Session launchers require Python 3.11 or newer (tomllib)")

ROOT = Path(__file__).resolve().parents[2]
# Build Optics before Portico. The pacing probe needs the full application stack.
COMPONENTS = {"optics": ("gfx", "text"), "portico": ("ui", "window", "render", "app")}
SOURCES = {project: f"https://github.com/formastack/{project}" for project in COMPONENTS}
MODULES = {f"{project}-{name}": project for project, names in COMPONENTS.items() for name in names}


def run(*cmd, env=None, capture=False):
    result = subprocess.run(cmd, cwd=ROOT, env=env, check=True, text=True,
                            stdout=subprocess.PIPE if capture else sys.stderr)
    return result.stdout.strip() if capture else None


def read_toml(path):
    with path.open("rb") as file:
        return tomllib.load(file)


def cargo_config():
    config = ROOT / ".cargo/config"
    for path in (config, config.with_suffix(".toml")):
        if path.is_symlink() or (path.exists() and not path.is_file()):
            raise ValueError("Expected a regular Cargo configuration file")
    if config.exists() and config.with_suffix(".toml").exists():
        raise ValueError("both Cargo config files exist; keep only one")
    if not config.exists():
        config = config.with_suffix(".toml")
    return config


def bindings():
    deps = read_toml(ROOT / "Cargo.toml")["workspace"]["dependencies"]
    return {project: {name: dep.get("rev") for name, dep in deps.items()
                      if isinstance(dep, dict) and dep.get("git") == source}
            for project, source in SOURCES.items()}


def local_checkout():
    config = cargo_config()
    config_data = read_toml(config) if config.exists() else {}
    patches = config_data.get("patch", {})
    selected = {}
    for project, source in SOURCES.items():
        for key in (source, source + ".git"):
            if key in patches:
                if project in selected:
                    raise ValueError(f"duplicate {project.title()} patch sources")
                selected[project] = patches[key]
    if (ROOT / ".git").exists():
        try:
            branch = run("git", "symbolic-ref", "--quiet", "--short", "HEAD", capture=True)
        except subprocess.CalledProcessError as error:
            if error.returncode != 1:
                raise
            branch = ""  # Detached CI checkout
        if (branch == "local") != bool(selected):
            raise ValueError("Only the local branch uses Optics and Portico patches. Check .cargo/local.toml.example.")
    env = config_data.get("env", {})
    if not selected:
        for key in env:
            if key.startswith(("OPTICS_", "PORTICO_")):
                raise ValueError(f"remove {key} from {config} to build the locked release")
        return None
    # Reject partial or mixed patches before unlocked metadata can rewrite Cargo.lock.
    local = {}
    for project, pins in bindings().items():
        patch = selected.get(project, {})
        error = f"incomplete {project.title()} patch in {config}, see .cargo/local.toml.example"
        if not pins or not isinstance(patch, dict):
            raise ValueError(error)
        for name in pins:
            entry = patch.get(name)
            path = entry.get("path") if isinstance(entry, dict) else None
            if not isinstance(path, str) or not path:
                raise ValueError(error)
            crate = (ROOT / path).resolve()
            checkout = local.setdefault(project, crate.parent.parent)
            if crate != checkout / "crates" / name:
                raise ValueError(error)
        key = f"{project.upper()}_BUILD_DIR"
        if key in env:
            value = env[key]
            if not isinstance(value, dict) or value.get("relative") is not True or (
                ROOT / value.get("value", "")
            ).resolve() != local[project] / "build":
                raise ValueError(f"{key} does not match the patched {project.title()} checkout")
    # Cargo applies [env] again when it starts build scripts.
    for key in env:
        if re.fullmatch(r"(OPTICS|PORTICO)_([A-Z]+_)?(PREBUILT_DIR|SOURCE_DIR|USE_INSTALLED)|"
                        r"(OPTICS|PORTICO)_[A-Z]+_BUILD_DIR", key):
            raise ValueError(f"remove {key} from {config} to use the patched graphics builds")
    return local


def resolve_graph(local, *, refresh=False):
    # Check what Cargo actually resolved, including inherited config and unused patches.
    flags = [] if local and refresh else ["--locked"]
    graph = json.loads(run("cargo", "metadata", "--format-version=1", *flags, capture=True))
    release = {}
    for project, pins in bindings().items():
        packages = [p for p in graph["packages"] if p["name"].startswith(project + "-")]
        # A checkout may add a transitive build helper before its next release.
        # Check every such crate against the same tree as the direct bindings.
        names = {p["name"] for p in packages}
        if not pins or len(names) != len(packages) or not pins.keys() <= names:
            raise ValueError(f"missing or duplicate {project.title()} bindings in the Cargo dependency graph")
        if local:
            for package in packages:
                expected = local[project] / "crates" / package["name"] / "Cargo.toml"
                if package["source"] or Path(package["manifest_path"]).resolve() != expected:
                    raise ValueError(f"{project.title()} patch did not resolve to {expected}")
            continue
        revisions = set(pins.values())
        versions = {p["version"] for p in packages}
        if len(revisions) != 1 or len(versions) != 1:
            raise ValueError(f"{project.title()} bindings must share one version and commit")
        revision = revisions.pop()
        version = versions.pop()
        expected = f"git+{SOURCES[project]}?rev={revision}#{revision}"
        if (not re.fullmatch(r"[0-9a-f]{40}", revision or "")
                or not re.fullmatch(r"\d+\.\d+\.\d+", version)
                or any(p["source"] != expected for p in packages)):
            raise ValueError(f"expected locked {project.title()} Git revision {revision}")
        release[project] = {"version": version, "revision": revision}
    return release


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


MANIFEST = ".tessera-graphics.json"


def installation_record(prefix, release):
    files = {}
    for path in sorted(prefix.rglob("*")):
        if path == prefix / MANIFEST:
            continue
        name = str(path.relative_to(prefix))
        if path.is_symlink():
            files[name] = {"link": str(path.readlink())}
        elif path.is_file():
            files[name] = digest(path)
    return {"version": 1, "projects": release, "architecture": os.uname().machine, "files": files}


def cached(prefix, release):
    try:
        record = json.loads((prefix / MANIFEST).read_text())
        return record == installation_record(prefix, release) and installed(prefix, release)
    except (OSError, ValueError):
        return False


def installed(prefix, release):
    for module, project in MODULES.items():
        version = release[project]["version"]
        pc = prefix / f"lib/pkgconfig/{module}.pc"
        if not pc.is_file() or f"Version: {version}" not in pc.read_text().splitlines():
            return False
        lib = prefix / "lib" / ("lib" + module.replace("-", "_"))
        archive = lib.with_suffix(".a")
        if not archive.is_file() or not lib.with_suffix(".so").is_file():
            return False
        with archive.open("rb") as stream:
            if stream.read(8) != b"!<arch>\n" or not stream.read(1):
                return False
        header = prefix / "include" / (module.replace("-", "/") + ".h")
        if not header.is_file() or not header.stat().st_size:
            return False
    return (prefix / "include/optics/gfx/shader_abi.h").is_file()


def setup(project, trees, env, *options):
    src = trees[project]
    if project == "portico":
        # Use the freshly built SDK even if a matching version is installed globally.
        pc = trees["optics"] / "build/meson-uninstalled"
        options += ("-Drender=enabled", f"-Dpkg_config_path={pc}")
    run("meson", "setup", src / "build", src, *options, "-Dexamples=false", "-Dtests=false", env=env)


def compile_release(root, prefix, release, env):
    """Build both Cargo revisions in dependency order for CI or a private prefix."""
    # Never reinitialize or check out over an existing source tree.
    root.mkdir(parents=True)
    trees = {project: root / project for project in SOURCES}
    for project, src in trees.items():
        revision = release[project]["revision"]
        run("git", "init", "--quiet", src, env=env)
        run("git", "-C", src, "fetch", "--depth=1", SOURCES[project] + ".git", revision, env=env)
        run("git", "-C", src, "checkout", "--detach", "FETCH_HEAD", env=env)
        actual = run("git", "-C", src, "rev-parse", "HEAD", capture=True, env=env)
        if actual != revision:
            raise ValueError(f"{project.title()} resolves to {actual}, Cargo.lock pins {revision}")
        setup(project, trees, env, "--prefix", prefix, "--libdir=lib", "--buildtype=release")
        run("meson", "compile", "-C", src / "build", env=env)


def install_release(release, env):
    cache = Path(env.get("XDG_CACHE_HOME") or Path.home() / ".cache").resolve()
    key = "-".join(release[project]["revision"] for project in SOURCES)
    base = cache / "tessera/graphics" / key / os.uname().machine
    base.mkdir(parents=True, exist_ok=True)
    prefix = base / "install"
    # Serialize cold builds across worktrees. Meson records the final prefix in
    # .pc files, so stage with DESTDIR and only publish a complete installation.
    with (base / "build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        if cached(prefix, release):
            return prefix
        if env.get("CARGO_NET_OFFLINE", "").lower() in ("1", "true"):
            raise ValueError("Graphics cache is missing or invalid and CARGO_NET_OFFLINE is set")
        print(f"Installing Optics and Portico in {prefix}", file=sys.stderr)
        with tempfile.TemporaryDirectory(dir=base) as tmp:
            src = Path(tmp) / "src"
            stage = Path(tmp) / "stage"
            compile_release(src, prefix, release, env)
            for project in SOURCES:
                run("meson", "install", "--no-rebuild", "-C", src / project / "build",
                    "--destdir", stage, env=env)
            staged = stage / prefix.relative_to("/")
            if not installed(staged, release):
                raise ValueError("incomplete Optics or Portico installation")
            record = installation_record(staged, release)
            (staged / MANIFEST).write_text(json.dumps(record, indent=2))
            if prefix.exists():
                prefix.rename(Path(tmp) / "incomplete")
            staged.rename(prefix)
    return prefix


def build_env(local, *, for_command=False):
    release = resolve_graph(local)
    env = os.environ.copy()
    # Do not let a previous shell's source, shader or link overrides mix the two modes.
    for key in list(env):
        if key.startswith(("OPTICS_", "PORTICO_")):
            del env[key]
    for key in ("PKG_CONFIG_ALL_STATIC", "PKG_CONFIG_ALL_DYNAMIC", "PKG_CONFIG_DISABLE_UNINSTALLED"):
        env.pop(key, None)
    # The pkg-config crate prefers host- and target-specific paths over the
    # generic variable. Preserve unrelated search paths in each of them.
    env.setdefault("PKG_CONFIG_PATH", "")
    search_keys = [key for key in env if key in {"PKG_CONFIG_PATH", "HOST_PKG_CONFIG_PATH",
                                                "TARGET_PKG_CONFIG_PATH"} or key.startswith("PKG_CONFIG_PATH_")]
    for key in search_keys:
        env[key] = os.pathsep.join(path for path in env[key].split(os.pathsep) if path
                                   and not any((Path(path) / f"{m}-uninstalled.pc").exists() for m in MODULES))

    def prepend_pc(path):
        for key in search_keys:
            env[key] = os.pathsep.join(filter(None, (str(path), env[key])))

    if local:
        runtime_libs = []
        for project, names in COMPONENTS.items():
            src = local[project]
            build = src / "build"
            # Two launchers can share the same Meson tree.
            with (src / "meson.build").open("rb") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX)
                if not (build / "build.ninja").exists():
                    setup(project, local, env, "--buildtype=debugoptimized")
                targets = [f"{project}_{name}:shared_library" for name in names]
                run("meson", "compile", "-C", build, *targets, env=env)
            env[f"{project.upper()}_BUILD_DIR"] = str(build)
            prepend_pc(build / "meson-uninstalled")
            runtime_libs.extend(build / "libs" / name for name in names)
        env["OPTICS_DYNAMIC"] = "1"
    else:
        prefix = install_release(release, env)
        runtime_libs = [prefix / "lib"]
        prepend_pc(prefix / "lib/pkgconfig")
        env.update(OPTICS_PREBUILT_DIR=str(prefix), PORTICO_PREBUILT_DIR=str(prefix), OPTICS_STATIC="1",
                   PKG_CONFIG_DISABLE_UNINSTALLED="1")
        for module in MODULES:
            if run("pkg-config", "--variable=prefix", module, env=env, capture=True) != str(prefix):
                raise ValueError(f"pkg-config did not select {module} from {prefix}")
    if for_command:
        # The Wayland pacing probe consumes these options at runtime.
        for key in ("PORTICO_TRACE_PACE", "PORTICO_TRACE_PACE_FILE", "PORTICO_TRACE_PACE_FD"):
            if key in os.environ:
                env[key] = os.environ[key]
        # Standalone Meson clients load transitive libraries (app -> UI -> text).
        # The private installation is intentionally outside the system loader cache.
        inherited = env.get("LD_LIBRARY_PATH")
        search = [str(path) for path in runtime_libs]
        if inherited:
            search.append(inherited)
        env["LD_LIBRARY_PATH"] = os.pathsep.join(search)
    return env
