//! Interactive Wayland and offline PNG preview for Ink (ADR-0366).

mod demo;

use std::process::ExitCode;

use optics_gfx::CanvasCommands;
use tessera_desktop::ink::{InkColor, InkMark};
use tessera_primitives::{Point, Rect};
use tessera_shell::Input;
use tessera_shell_ink::{Ink, InkAction, InkMode};
use tessera_shell_preview::{
    CliAction, Control, ControlEvent, ExtraFlagOutcome, HostState, KeyMods, Keysym, PreviewApp,
    PreviewKeyEvent, PreviewMeta, parse_cli, run_preview,
};

const META: PreviewMeta = PreviewMeta {
    example: "ink-preview",
    app_id: "dev.tessera.InkPreview",
    title: "Tessera Ink Preview",
    summary: "Standalone interactive preview of the Ink screen annotation overlay",
    default_size: (960, 640),
    extra_help: "\
COMPONENT OPTIONS:
  --demo                 Annotate a sample chart with all five tools
  --pinned               Start in Pinned passthrough mode instead of Editing
  --agent-note           Show a sample agent annotation without opening the toolbar

COMPONENT SHORTCUTS:
  1–5                    Select pen, highlighter, arrow, rectangle or text
  Alt+I                  Toggle Editing / Pinned mode
  Alt+C                  Clear strokes without destroying Ink
  Alt+R                  Reset the scene to fit the current window",
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Scene {
    #[default]
    Blank,
    Demo,
    AgentNote,
}

#[derive(Default)]
struct InkPreview {
    pinned: bool,
    scene: Scene,
    // Keep the chart and annotations in the same coordinate space after drawing.
    scene_size: Option<(f32, f32)>,
}

impl InkPreview {
    fn parse_flag(&mut self, flag: &str) -> ExtraFlagOutcome {
        match flag {
            "--agent-note" if self.scene != Scene::Demo => self.scene = Scene::AgentNote,
            "--demo" if self.scene != Scene::AgentNote => self.scene = Scene::Demo,
            "--demo" | "--agent-note" => {
                return ExtraFlagOutcome::Error("choose either --demo or --agent-note".into());
            }
            "--pinned" => self.pinned = true,
            _ => return ExtraFlagOutcome::Unhandled,
        }
        ExtraFlagOutcome::Handled
    }

    fn reset(&self, ink: &mut Ink, display: (f32, f32)) {
        ink.apply(InkAction::Destroy);
        let bounds = Rect::new(0, 0, display.0 as i32, display.1 as i32);
        let marks = match self.scene {
            Scene::Blank => Vec::new(),
            Scene::Demo => demo::marks(display),
            Scene::AgentNote => vec![InkMark::Text {
                at: Point {
                    x: 24.min(display.0 as i32 - 1),
                    y: 24.min(display.1 as i32 - 1),
                },
                color: InkColor::White,
                text: "Ready for review".into(),
            }],
        };
        if !marks.is_empty()
            && let Err(err) = ink.set_agent_marks(marks, bounds)
        {
            eprintln!("ink-preview: {err}");
        }
        if self.scene != Scene::AgentNote {
            ink.apply(InkAction::Toggle);
            if self.pinned {
                ink.apply(InkAction::Toggle);
            }
        }
    }
}

impl PreviewApp for InkPreview {
    fn meta(&self) -> PreviewMeta {
        META
    }

    fn mount(&mut self, host: &mut HostState) {
        self.scene_size = None;
        host.shell.add(Box::new(Ink::new()));
    }

    fn mount_export(&mut self, host: &mut HostState, live: Option<&HostState>) {
        if let Some(ink) = live.and_then(|h| h.shell.component::<Ink>()) {
            host.shell.add(Box::new(ink.snapshot()));
        } else {
            self.mount(host);
        }
    }

    fn before_frame(&mut self, host: &mut HostState, input: &Input) {
        if self.scene_size.is_none() {
            let display = input.display_size();
            host.shell
                .with_component_mut::<Ink, _>(|ink| self.reset(ink, display));
            self.scene_size = Some(display);
        }
    }

    fn draw_underlay(&self, host: &HostState, canvas: &CanvasCommands<'_>, display: (f32, f32)) {
        if self.scene == Scene::Demo {
            canvas.save();
            canvas.scale(host.scale, host.scale);
            demo::draw(canvas, self.scene_size.unwrap_or(display), host.dark);
            canvas.restore();
        }
        if let Some(ink) = host.shell.component::<Ink>() {
            ink.draw_strokes(canvas, host.scale);
        }
    }

    fn reopen(&mut self, host: &mut HostState) {
        if host
            .shell
            .component::<Ink>()
            .is_some_and(|i| i.mode() == InkMode::Destroyed)
        {
            host.shell
                .with_component_mut::<Ink, _>(|ink| ink.apply(InkAction::Toggle));
        }
    }

    fn controls(&self, host: &HostState) -> Vec<Control> {
        let selected = match host
            .shell
            .component::<Ink>()
            .map_or(InkMode::Destroyed, Ink::mode)
        {
            InkMode::Editing => "editing",
            InkMode::Pinned => "pinned",
            InkMode::Destroyed => "off",
        };
        vec![
            Control::Section("Ink Overlay"),
            Control::Choice {
                id: "mode",
                label: "Mode",
                options: &[("editing", "Edit"), ("pinned", "Pin"), ("off", "Off")],
                selected,
            },
            Control::Action {
                id: "clear",
                label: "Clear Strokes",
                accent: false,
            },
            Control::Action {
                id: "reset",
                label: "Reset Scene",
                accent: false,
            },
        ]
    }

    fn apply_control(&mut self, event: ControlEvent, host: &mut HostState) {
        match event {
            ControlEvent::Choice("mode", target) => {
                host.shell
                    .with_component_mut::<Ink, _>(|ink| match (target, ink.mode()) {
                        ("off", _) => ink.apply(InkAction::Destroy),
                        ("pinned", InkMode::Destroyed) => {
                            ink.apply(InkAction::Toggle);
                            ink.apply(InkAction::Toggle);
                        }
                        ("editing", InkMode::Destroyed | InkMode::Pinned)
                        | ("pinned", InkMode::Editing) => ink.apply(InkAction::Toggle),
                        _ => {}
                    });
            }
            ControlEvent::Action("clear") => {
                host.shell
                    .with_component_mut::<Ink, _>(|ink| ink.apply(InkAction::Clear));
            }
            ControlEvent::Action("reset") => self.scene_size = None,
            _ => {}
        }
    }

    fn handle_key(&mut self, event: &PreviewKeyEvent, mods: KeyMods, host: &mut HostState) -> bool {
        if !mods.has(KeyMods::ALT) {
            return false;
        }
        let raw = event.keysym.raw();
        if raw == Keysym::i.raw() || raw == Keysym::I.raw() {
            host.shell
                .with_component_mut::<Ink, _>(|ink| ink.apply(InkAction::Toggle));
        } else if raw == Keysym::c.raw() || raw == Keysym::C.raw() {
            self.apply_control(ControlEvent::Action("clear"), host);
        } else if raw == Keysym::r.raw() || raw == Keysym::R.raw() {
            self.apply_control(ControlEvent::Action("reset"), host);
        } else {
            return false;
        }
        host.dirty = true;
        true
    }
}

fn main() -> ExitCode {
    let mut app = InkPreview::default();
    match parse_cli(META, std::env::args().skip(1), |flag, _| {
        app.parse_flag(flag)
    }) {
        CliAction::Run(common) => run_preview(app, common),
        CliAction::ExitSuccess => ExitCode::SUCCESS,
        CliAction::ExitFailure(msg) => {
            eprintln!("ink-preview: {msg}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests;
