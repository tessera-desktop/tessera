#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Link the native session dependencies and preserve local Portico and Optics rpaths.

#[path = "../../scripts/optics_link.rs"]
mod optics_link;

fn main() {
    optics_link::link_session();
    pkg_config::Config::new()
        .atleast_version("1.20")
        .probe("wayland-client")
        .expect("tessera-lock requires wayland-client");
    pkg_config::Config::new()
        .probe("pam")
        .expect("tessera-lock requires PAM");
}
