fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut native = cc::Build::new();
    for file in ["native/agent.c", "native/session.c"] {
        println!("cargo:rerun-if-changed={file}");
        native.file(file);
    }
    for package in ["polkit-agent-1", "gio-unix-2.0", "libsystemd"] {
        let library = pkg_config::probe_library(package)?;
        native.includes(library.include_paths);
    }
    native.std("gnu11").compile("tessera_auth");
    Ok(())
}
