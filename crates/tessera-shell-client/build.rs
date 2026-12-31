#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Link the Wayland client library and preserve local Portico and Optics rpaths.

#[path = "../../scripts/optics_link.rs"]
mod optics_link;

fn main() {
    // The scanner reads this XML from a sibling crate at macro expansion.
    // Cargo otherwise has no dependency edge from this client to the file.
    println!("cargo:rerun-if-changed=../tessera-wayland-protocols/protocols/tessera-shell-v1.xml");
    optics_link::link_session();
    pkg_config::Config::new()
        .atleast_version("1.20")
        .probe("wayland-client")
        .expect("tessera-shell-client requires wayland-client");
}
