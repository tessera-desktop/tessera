//! Dev-only standalone Wayland preview harness, offline Dark+Light PNG
//! exporter, realistic mock desktop host, and shared chrome test helpers
//! (ADR-0278, ADR-0349).
//!
//! This crate depends only on `tessera-shell` core and is mechanically
//! restricted to `[dev-dependencies]` across the workspace via
//! `cargo xtask check-boundaries`.

pub mod cli;
pub mod controls;
pub mod host;
pub mod png;
pub mod testing;
pub mod window;

use std::path::Path;
use std::process::ExitCode;

use tessera_primitives::input::Mods;
use tessera_wl_client::KeyEvent;

pub use cli::{CliAction, CommonArgs, ExtraFlagOutcome, PreviewMeta, parse_cli};
pub use controls::{Control, ControlEvent};
pub use host::{
    HostState, default_mock_catalog, default_mock_status, default_mock_windows, mock_entry,
};
pub use tessera_primitives::input::Mods as KeyMods;
pub use tessera_wl_client::{KeyEvent as PreviewKeyEvent, Keysym};

/// One self-contained component preview driven by [`run_preview`].
pub trait PreviewApp {
    /// Static metadata (`name`, `app_id`, `title`, default logical window size, extra help text).
    fn meta(&self) -> PreviewMeta;

    /// Mount the production chrome component(s) into `host.shell` and apply
    /// initial preview flags.
    fn mount(&mut self, host: &mut HostState);

    /// Live previews can upload images to the same device as the shell.
    /// CPU exports and tests keep using `mount`.
    fn mount_gpu(&mut self, host: &mut HostState, _device: &optics_gfx::Device) {
        self.mount(host);
    }

    /// Reopen / re-present the component when it has been dismissed or retracted.
    /// Invoked by clicking the empty preview stage, pressing `Space` while
    /// retracted, or clicking the "Reopen" button in the attached Inspector drawer.
    fn reopen(&mut self, _host: &mut HostState) {}

    /// Declarative controls displayed in the attached Inspector drawer,
    /// always synced from live state.
    fn controls(&self, _host: &HostState) -> Vec<Control> {
        Vec::new()
    }

    /// Handle an interaction emitted by one of [`Self::controls`].
    fn apply_control(&mut self, _event: ControlEvent, _host: &mut HostState) {}

    /// Optional per-frame hook called right before `host.shell.prepare_frame(input)`
    /// in both live interactive windows and headless `--png` exports (e.g. `Reel::prepare`).
    fn before_frame(&mut self, _host: &mut HostState, _input: &tessera_shell::Input) {}

    /// Draw stage content beneath the prepared shell in both live and PNG
    /// passes. The canvas uses physical pixels. Use `host.scale` for logical geometry.
    fn draw_underlay(
        &self,
        _host: &HostState,
        _canvas: &optics_gfx::CanvasCommands<'_>,
        _display: (f32, f32),
    ) {
    }

    /// Mount a fresh export host, optionally taking a snapshot of a live stage.
    fn mount_export(&mut self, host: &mut HostState, _live: Option<&HostState>) {
        self.mount(host);
    }

    /// Optional component-specific drain after `host.drain_common_actions()`.
    fn drain_actions(&mut self, _host: &mut HostState) {}

    /// Optional preview-specific key handler invoked before forwarding to `Shell`.
    /// Return `true` if handled.
    fn handle_key(&mut self, _event: &KeyEvent, _mods: Mods, _host: &mut HostState) -> bool {
        false
    }

    /// Seed only the offline export. Interactive frames use real seat input.
    fn export_input(&self, _frame: usize, _input: &mut tessera_shell::Input) {}

    /// Number of settle frames before capturing a headless `--png` export.
    fn export_settle_frames(&self) -> usize {
        4
    }

    /// Export a headless Dark+Light HiDPI comparison PNG.
    fn export_png(
        &mut self,
        path: &Path,
        size: (u32, u32),
        scale: f32,
        high_contrast: bool,
        live: Option<&HostState>,
    ) -> Result<(), String> {
        let size = (size.0 as f32, size.1 as f32);
        let settle = self.export_settle_frames();
        window::export_dark_light_pair_for(self, path, size, scale, high_contrast, settle, live)
    }
}

/// Standard entry point for a `<name>-preview` Cargo example (ADR-0278).
pub fn run_preview<A: PreviewApp + 'static>(mut app: A, common: CommonArgs) -> ExitCode {
    let stage_size = common.size.unwrap_or(app.meta().default_size);
    if let Some(path) = common.png.as_deref() {
        return match app.export_png(path, stage_size, common.scale, common.high_contrast, None) {
            Ok(()) => {
                println!("wrote {}", path.display());
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        };
    }

    let meta = app.meta();
    let open_inspector = common.open_inspector();

    if common.ready_fd.is_none() {
        eprintln!(
            "{} ({}) — F12: toggle Inspector drawer | Space/Click empty: reopen | Ctrl+T/H/M: theme/contrast/motion | Ctrl+P: export PNG | Ctrl+Q: quit",
            meta.title, meta.app_id
        );
    }

    let cfg = window::RunConfig {
        dark: common.dark,
        high_contrast: common.high_contrast,
        reduced_motion: common.reduced_motion,
        stage_size,
        ready_fd: common.ready_fd,
        open_inspector,
    };

    match window::run(app, cfg) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
