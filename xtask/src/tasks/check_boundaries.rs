//! Enforce hard architectural dependency boundaries over `cargo metadata`
//! and per-crate lint policy invariants (ADR-0158, ADR-0159, ADR-0207,
//! ADR-0283, ADR-0297, ADR-0339, ADR-0349, ADR-0351, ADR-0353, INV-ARCH-49,
//! INV-ARCH-178).

mod interaction;

use crate::error::{Result, bail};
use crate::workspace::{self, Package};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The compositor package is an application, not a library. Only the root
/// external test suite may depend on it, to exercise the production binaries.
const APPLICATION: &str = "tessera";
const APPLICATION_CONSUMER: &str = "tessera-tests";

/// Test-only infrastructure package. Only `tessera-tests` may carry it as a
/// `normal` dependency; every other crate must keep it in `[dev-dependencies]`.
const TEST_SUPPORT: &str = "tessera-test-support";

/// Dev-only preview harness package (ADR-0278, ADR-0349). Must never appear
/// as a `normal` dependency in any workspace crate.
const SHELL_PREVIEW: &str = "tessera-shell-preview";

/// Pure core chrome host crate (ADR-0021, ADR-0349).
const SHELL_CORE: &str = "tessera-shell";

/// Supervised ordinary-chrome shell client process (ADR-0297).
const SHELL_CLIENT: &str = "tessera-shell-client";

/// Compositor-owned trusted/scene-dependent chrome crate (ADR-0349).
const SHELL_COMPOSITOR: &str = "tessera-shell-compositor";

/// Ink runs in the compositor and owns its standalone annotation preview.
const SHELL_INK: &str = "tessera-shell-ink";

/// Native-free AT-SPI accessibility crate (ADR-0166, ADR-0349).
const SHELL_A11Y: &str = "tessera-shell-a11y";

/// Out-of-process D-Bus system services and the D-Bus wire crate itself that
/// the compositor binary must never link (ADR-0207, ADR-0242, ADR-0339, ADR-0359).
const COMPOSITOR_FORBIDDEN_BUS_DEPS: &[&str] = &[
    "tessera-dbus",
    "tessera-mpris",
    "tessera-auth",
    "tessera-network-system",
    "tessera-bluetooth-system",
];

/// Compositor server, platform, and compositing crates forbidden inside the
/// supervised `tessera-shell-client` process (`[INV-ARCH-178]`, ADR-0297).
const SHELL_CLIENT_FORBIDDEN_DEPS: &[&str] = &[
    SHELL_COMPOSITOR,
    SHELL_INK,
    "tessera-wayland",
    "tessera-wayland-protocols",
    "tessera-platform",
    "tessera-composite",
    "tessera-material",
];

/// Platform, transport, storage, and graphics crates forbidden inside pure
/// domain packages (`tessera-desktop`, `tessera-authority`; ADR-0159).
const DOMAIN_FORBIDDEN_DEPS: &[&str] = &[
    "tessera-ipc",
    "tessera-dbus",
    "tessera-mpris",
    "tessera-wayland",
    "tessera-wayland-protocols",
    "tessera-wl-client",
    "tessera-platform",
    "tessera-composite",
    "tessera-material",
    "tessera-config",
    "tessera-launch-services",
    "tessera-shell",
    "optics-gfx",
    "optics-gfx-sys",
    "portico-ui",
    "portico-ui-sys",
    "wayland-client",
    "libc",
];

/// Transport, storage, platform, and graphics crates forbidden inside the pure
/// wire DTO package `tessera-protocol` (ADR-0158).
const PROTOCOL_FORBIDDEN_DEPS: &[&str] = &[
    "tessera-ipc",
    "tessera-dbus",
    "tessera-mpris",
    "tessera-wayland",
    "tessera-wayland-protocols",
    "tessera-wl-client",
    "tessera-platform",
    "tessera-composite",
    "tessera-material",
    "tessera-config",
    "tessera-shell",
    "optics-gfx",
    "optics-gfx-sys",
    "portico-ui",
    "portico-ui-sys",
    "wayland-client",
    "libc",
];

/// Wayland, platform, compositing, IPC, and config internals forbidden across
/// `tessera-shell` and every modular chrome component crate (ADR-0158, ADR-0349).
const CHROME_FORBIDDEN_PLATFORM_DEPS: &[&str] = &[
    "tessera-wayland",
    "tessera-wayland-protocols",
    "tessera-wl-client",
    "tessera-platform",
    "tessera-composite",
    "tessera-material",
    "tessera-ipc",
    "tessera-config",
];

/// Ordinary shell-client chrome crates that the `tessera` compositor binary
/// must never link (ADR-0297, ADR-0349).
const ORDINARY_CHROME_CRATES: &[&str] = &[
    "tessera-shell-dial",
    "tessera-shell-dock",
    "tessera-shell-echo",
    "tessera-shell-pivot",
    "tessera-shell-skylight",
    SHELL_A11Y,
];

/// Sibling chrome component crates that must stay decoupled from one another,
/// with the single explicit exception `tessera-shell-dial -> tessera-shell-echo`.
const CHROME_COMPONENT_CRATES: &[&str] = &[
    "tessera-shell-echo",
    "tessera-shell-dial",
    "tessera-shell-dock",
    "tessera-shell-pivot",
    "tessera-shell-skylight",
    SHELL_COMPOSITOR,
    SHELL_INK,
];

/// Dependencies forbidden in the pure `tessera-shell` core crate (ADR-0349).
const SHELL_CORE_FORBIDDEN_DEPS: &[&str] = &[
    "tessera-dbus",
    "tessera-mpris",
    "tessera-launch-services",
    "tessera-assets",
    "tessera-avatar",
    "zeroize",
    "calendrical_calculations",
    "base64",
    "percent-encoding",
];

fn violations(packages: &[Package]) -> BTreeSet<String> {
    let mut errors = BTreeSet::new();
    for package in packages {
        let name = package.name.as_str();
        // [INV-ARCH-195] The archived source is available at v0.0.136.
        if matches!(name, "tessera-cast" | "tessera-cast-capture") {
            errors.insert(format!("archived package in the workspace: {name}"));
        }
        for dep in &package.dependencies {
            let kind = dep.kind();
            let target = dep.name.as_str();
            if matches!(target, "tessera-cast" | "tessera-cast-capture") {
                errors.insert(format!("archived dependency: {name} -> {target}"));
            }

            if target == APPLICATION && name != APPLICATION_CONSUMER {
                errors.insert(format!("forbidden {kind} dependency: {name} -> {target}"));
            }
            if name == "tessera-i18n" {
                errors.insert(format!(
                    "tessera-i18n must stay dependency-free (ADR-0283): {kind} -> {target}"
                ));
            }
            if target == TEST_SUPPORT && kind == "normal" && name != APPLICATION_CONSUMER {
                errors.insert(format!(
                    "{TEST_SUPPORT} is test-only and forbidden as a normal dependency in {name} (ADR-0159)"
                ));
            }
            if target == SHELL_PREVIEW && kind == "normal" {
                errors.insert(format!(
                    "{SHELL_PREVIEW} is dev-only and forbidden as a normal dependency in {name} (ADR-0349)"
                ));
            }
            if kind == "normal" {
                if name == "tessera-primitives"
                    && (target.starts_with("tessera-") || target == APPLICATION)
                {
                    errors.insert(format!(
                        "tessera-primitives must remain a foundational leaf package (ADR-0159): forbidden dependency -> {target}"
                    ));
                }
                if matches!(name, "tessera-desktop" | "tessera-authority")
                    && DOMAIN_FORBIDDEN_DEPS.contains(&target)
                {
                    errors.insert(format!(
                        "domain package {name} must stay isolated from platform/transport/graphics (ADR-0159): forbidden dependency -> {target}"
                    ));
                }
                if name == "tessera-protocol" && PROTOCOL_FORBIDDEN_DEPS.contains(&target) {
                    errors.insert(format!(
                        "tessera-protocol must stay pure wire DTOs with zero transport/storage/GPU dependencies (ADR-0158): forbidden dependency -> {target}"
                    ));
                }
                if (name == SHELL_CORE || CHROME_COMPONENT_CRATES.contains(&name))
                    && CHROME_FORBIDDEN_PLATFORM_DEPS.contains(&target)
                {
                    errors.insert(format!(
                        "chrome crate {name} must stay behind the shell/platform firewall (ADR-0158, ADR-0349): forbidden dependency -> {target}"
                    ));
                }
                if name == SHELL_CORE
                    && (SHELL_CORE_FORBIDDEN_DEPS.contains(&target)
                        || target.starts_with("tessera-shell-"))
                {
                    errors.insert(format!(
                        "{SHELL_CORE} core must stay pure and component-agnostic (ADR-0349): forbidden dependency -> {target}"
                    ));
                }
                if name == APPLICATION && ORDINARY_CHROME_CRATES.contains(&target) {
                    errors.insert(format!(
                        "{APPLICATION} compositor must not depend on ordinary shell chrome crate {target} (ADR-0297, ADR-0349)"
                    ));
                }
                if name == APPLICATION && COMPOSITOR_FORBIDDEN_BUS_DEPS.contains(&target) {
                    errors.insert(format!(
                        "tessera must never depend on {target} (ADR-0207, ADR-0242, ADR-0339, ADR-0359)"
                    ));
                }
                if name == SHELL_CLIENT && SHELL_CLIENT_FORBIDDEN_DEPS.contains(&target) {
                    errors.insert(format!(
                        "{SHELL_CLIENT} must not depend on compositor/platform crate {target} (INV-ARCH-178, ADR-0297, ADR-0349)"
                    ));
                }
                if CHROME_COMPONENT_CRATES.contains(&name)
                    && CHROME_COMPONENT_CRATES.contains(&target)
                    && !(name == "tessera-shell-dial" && target == "tessera-shell-echo")
                {
                    errors.insert(format!(
                        "chrome component sibling crates must stay isolated (ADR-0349): {name} -> {target}"
                    ));
                }
                if name == SHELL_A11Y && (target == "portico-ui" || target == "optics-gfx") {
                    errors.insert(format!(
                        "{SHELL_A11Y} must stay native-free without Portico or Optics (ADR-0349): forbidden dependency -> {target}"
                    ));
                }
                match (name, target) {
                    ("tessera-avatar", "libc") => (),
                    ("tessera-avatar" | "tessera-wallpaper", _) if !dep.optional => {
                        errors.insert(format!(
                            "heavyweight dependency in minimal {name}: {target}"
                        ));
                    }
                    _ => (),
                }
            }
        }
    }
    errors
}

/// Verify that `tessera-shell` and every chrome component crate carries a local
/// `clippy.toml` enforcing `INV-ARCH-49` (disallowing raw `f32::exp`/`f64::exp`).
/// Clippy reads only the nearest `clippy.toml` without merging parent files.
fn motion_lint_violations(root: &Path) -> BTreeSet<String> {
    let mut errors = BTreeSet::new();
    for crate_name in std::iter::once(SHELL_CORE).chain(CHROME_COMPONENT_CRATES.iter().copied()) {
        let path = root.join("crates").join(crate_name).join("clippy.toml");
        match fs::read_to_string(&path) {
            Ok(content) => {
                for forbidden in ["f32::exp", "f64::exp"] {
                    if !content.contains(forbidden) {
                        errors.insert(format!(
                            "{} must disallow `{forbidden}` (INV-ARCH-49, ADR-0349)",
                            path.display()
                        ));
                    }
                }
            }
            Err(_) => {
                errors.insert(format!(
                    "missing {} enforcing INV-ARCH-49 motion lint for {crate_name} (ADR-0349)",
                    path.display()
                ));
            }
        }
    }
    errors
}

/// ADR-0356. Cargo resolves a root example across the default members and
/// writes all example executables into a shared directory.
fn check_previews(metadata: &workspace::Metadata, errors: &mut BTreeSet<String>) {
    let mut owners = std::collections::BTreeMap::new();
    for package in &metadata.packages {
        for target in &package.targets {
            let name = &target.name;
            if !name.ends_with("-preview") || !target.kind.iter().any(|kind| kind == "example") {
                continue;
            }
            let owner = &package.name;
            if let Some(other) = owners.insert(name, owner) {
                errors.insert(format!("duplicate preview {name} in {other} and {owner}"));
            }
            if !metadata.workspace_default_members.contains(&package.id) {
                errors.insert(format!(
                    "add {owner} to default-members for cargo run --example {name}"
                ));
            }
            if !target.test {
                errors.insert(format!("set test = true on {owner} example {name}"));
            }
        }
    }
}

pub fn run() -> Result<()> {
    let metadata = workspace::metadata()?;
    let packages = &metadata.packages;
    let mut errors = violations(packages);
    check_previews(&metadata, &mut errors);
    errors.extend(motion_lint_violations(&workspace::root()));
    interaction::check(packages, &mut errors)?;
    if !errors.is_empty() {
        bail!("{}", errors.into_iter().collect::<Vec<_>>().join("\n"));
    }
    println!(
        "Dependency and interaction boundaries: OK ({} packages)",
        packages.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Dependency;

    fn package(name: &str, edges: &[(&str, Option<&str>, bool)]) -> Package {
        Package {
            id: name.to_owned(),
            targets: vec![],
            name: name.to_owned(),
            manifest_path: "Cargo.toml".into(),
            dependencies: edges
                .iter()
                .map(|(dep, kind, optional)| Dependency {
                    name: (*dep).to_owned(),
                    kind: kind.map(str::to_owned),
                    optional: *optional,
                })
                .collect(),
        }
    }

    #[test]
    fn root_previews_need_unique_names_default_membership_and_tests() {
        let preview = |test| workspace::Target {
            name: "hud-preview".into(),
            kind: vec!["example".into()],
            test,
        };
        let mut a = package("a", &[]);
        a.targets.push(preview(true));
        let mut metadata = workspace::Metadata {
            packages: vec![a],
            workspace_default_members: vec!["a".into()],
        };
        let mut errors = BTreeSet::new();
        check_previews(&metadata, &mut errors);
        assert!(errors.is_empty());
        let mut b = package("b", &[]);
        b.targets.push(preview(false));
        metadata.packages.push(b);
        check_previews(&metadata, &mut errors);
        for hint in ["duplicate preview", "default-members", "test = true"] {
            assert!(
                errors.iter().any(|message| message.contains(hint)),
                "{errors:?}"
            );
        }
    }

    #[test]
    fn compositor_must_never_depend_on_dbus_or_system_bus_daemons() {
        let packages = [package(
            "tessera",
            &[
                ("tessera-dbus", None, false),
                ("tessera-auth", None, false),
                ("tessera-network-system", None, false),
                ("tessera-bluetooth-system", None, false),
            ],
        )];
        assert_eq!(violations(&packages).len(), 4);
    }

    #[test]
    fn domain_protocol_and_primitives_purity_is_enforced() {
        let bad = [
            package("tessera-primitives", &[("tessera-theme", None, false)]),
            package("tessera-desktop", &[("tessera-ipc", None, false)]),
            package("tessera-authority", &[("tessera-platform", None, false)]),
            package("tessera-protocol", &[("tessera-ipc", None, false)]),
            package("tessera-shell-dock", &[("tessera-wayland", None, false)]),
            package(
                "tessera-shell-client",
                &[("tessera-composite", None, false)],
            ),
            package("tessera-config", &[(TEST_SUPPORT, None, false)]),
        ];
        assert_eq!(violations(&bad).len(), 7);

        let ok = [
            package("tessera-config", &[(TEST_SUPPORT, Some("dev"), false)]),
            package(APPLICATION_CONSUMER, &[(TEST_SUPPORT, None, false)]),
        ];
        assert!(violations(&ok).is_empty());
    }

    #[test]
    fn i18n_must_remain_dependency_free() {
        let packages = [package("tessera-i18n", &[("serde", None, false)])];
        assert_eq!(violations(&packages).len(), 1);
    }

    #[test]
    fn minimal_consumers_cannot_silently_acquire_rendering() {
        let mut packages = [package("tessera-avatar", &[("log", None, false)])];
        assert_eq!(violations(&packages).len(), 1);
        packages[0].dependencies[0].optional = true;
        assert!(violations(&packages).is_empty());
    }

    #[test]
    fn archived_miracast_is_outside_the_workspace_and_dependency_graph() {
        for name in ["tessera-cast", "tessera-cast-capture"] {
            assert_eq!(violations(&[package(name, &[])]).len(), 1);
            let mut app = package("tessera", &[(name, None, false)]);
            app.dependencies[0].optional = true;
            assert_eq!(violations(&[app]).len(), 1);
        }
    }

    #[test]
    fn only_the_external_suite_may_depend_on_the_application() {
        let packages = [
            package("shell", &[(APPLICATION, None, false)]),
            package(APPLICATION_CONSUMER, &[(APPLICATION, None, false)]),
        ];
        assert_eq!(
            violations(&packages),
            ["forbidden normal dependency: shell -> tessera".into()].into()
        );
    }

    #[test]
    fn shell_preview_is_dev_only() {
        let bad = [package(
            "tessera-shell-dial",
            &[(SHELL_PREVIEW, None, false)],
        )];
        assert_eq!(violations(&bad).len(), 1);

        let ok = [package(
            "tessera-shell-dial",
            &[(SHELL_PREVIEW, Some("dev"), false)],
        )];
        assert!(violations(&ok).is_empty());
    }

    #[test]
    fn shell_core_forbids_domain_and_component_crates() {
        let bad = [package(
            SHELL_CORE,
            &[
                ("tessera-dbus", None, false),
                ("tessera-shell-dock", None, false),
            ],
        )];
        assert_eq!(violations(&bad).len(), 2);
    }

    #[test]
    fn compositor_and_shell_client_chrome_boundaries_are_enforced() {
        let bad = [
            package(APPLICATION, &[("tessera-shell-dial", None, false)]),
            package(SHELL_CLIENT, &[(SHELL_COMPOSITOR, None, false)]),
            package(SHELL_A11Y, &[("portico-ui", None, false)]),
        ];
        assert_eq!(violations(&bad).len(), 3);
    }

    #[test]
    fn ink_is_an_independent_compositor_component() {
        let ok = [
            package(APPLICATION, &[(SHELL_INK, None, false)]),
            package(
                SHELL_INK,
                &[
                    (SHELL_CORE, None, false),
                    (SHELL_PREVIEW, Some("dev"), false),
                ],
            ),
        ];
        assert!(violations(&ok).is_empty());
        for (source, target) in [
            (SHELL_CLIENT, SHELL_INK),
            (SHELL_COMPOSITOR, SHELL_INK),
            (SHELL_INK, SHELL_COMPOSITOR),
            (SHELL_INK, "tessera-wayland"),
        ] {
            let bad = [package(source, &[(target, None, false)])];
            assert_eq!(violations(&bad).len(), 1, "{source} -> {target}");
        }
    }

    #[test]
    fn chrome_sibling_isolation_allows_only_dial_to_echo() {
        let ok = [package(
            "tessera-shell-dial",
            &[("tessera-shell-echo", None, false)],
        )];
        assert!(violations(&ok).is_empty());

        let bad = [
            package(
                "tessera-shell-dock",
                &[("tessera-shell-pivot", None, false)],
            ),
            package(
                "tessera-shell-skylight",
                &[("tessera-shell-compositor", None, false)],
            ),
        ];
        assert_eq!(violations(&bad).len(), 2);
    }
}
