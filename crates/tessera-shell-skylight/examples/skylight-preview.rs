//! Standalone interactive Wayland & offline PNG preview for the Skylight HUD
//! card, transient readings and modal battery warnings (ADR-0278, ADR-0349).

use std::process::ExitCode;

use tessera_shell_preview::{
    CliAction, Control, ControlEvent, ExtraFlagOutcome, HostState, KeyMods, Keysym, PreviewApp,
    PreviewKeyEvent, PreviewMeta, parse_cli, run_preview,
};
use tessera_shell_skylight::{BatteryAlert, BatteryAlertParams, OsdKind, OsdParams, Skylight};

const META: PreviewMeta = PreviewMeta {
    example: "skylight-preview",
    app_id: "dev.tessera.SkylightPreview",
    title: "Tessera Skylight Preview",
    summary: "Standalone interactive preview of the Skylight HUD, OSD and battery warnings",
    default_size: (520, 520),
    extra_help: "\
COMPONENT OPTIONS:
  --mode <MODE>          Initial view: card | volume | brightness | wifi | bt |
                         battery | power-connected | power-disconnected
                         | battery-alert (default: card)
  --level <0..100>       OSD percentage level (default: 68)
  --percent <0..100>     Battery alert percentage (default: 8)
  --critical             Use critical wording and color for battery alerts
  --charging             Start with battery charging (default: on)
  --discharging          Start with battery discharging
  --privacy              Enable active microphone capture indicator

COMPONENT SHORTCUTS:
  Space                  Toggle Skylight HUD card
  1..6                   Trigger Volume / Brightness / Wi-Fi / BT / Battery / Power OSD
  7                      Show the low-battery alert
  C                      Toggle severity while alert is open, charging otherwise
  Enter / Escape         Dismiss the alert
  R                      Reopen the last scene
  P                      Toggle microphone capture privacy state",
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Card,
    BatteryAlert,
    Osd(OsdKind),
}

#[derive(Debug, Clone)]
struct SkylightPreview {
    mode: Mode,
    level: u8,
    alert: BatteryAlertParams,
    charging: bool,
    privacy: bool,
}

impl Default for SkylightPreview {
    fn default() -> Self {
        Self {
            mode: Mode::Card,
            level: 68,
            alert: BatteryAlertParams {
                percent: 8,
                critical: false,
            },
            charging: true,
            privacy: false,
        }
    }
}

fn reading(value: &str) -> Option<OsdKind> {
    Some(match value {
        "volume" => OsdKind::Volume,
        "brightness" => OsdKind::Brightness,
        "wifi" => OsdKind::Wireless,
        "bt" => OsdKind::Bluetooth,
        "battery" => OsdKind::Battery,
        "power" => OsdKind::PowerConnected,
        _ => return None,
    })
}

fn alert_open(host: &HostState) -> bool {
    host.shell
        .component::<BatteryAlert>()
        .is_some_and(BatteryAlert::is_active)
}

impl SkylightPreview {
    fn parse_flag(
        &mut self,
        flag: &str,
        rest: &mut dyn Iterator<Item = String>,
    ) -> ExtraFlagOutcome {
        match flag {
            "--mode" => {
                self.mode = match rest.next().as_deref() {
                    Some("card") => Mode::Card,
                    Some("battery-alert") => Mode::BatteryAlert,
                    Some("power-connected") => Mode::Osd(OsdKind::PowerConnected),
                    Some("power-disconnected") => Mode::Osd(OsdKind::PowerDisconnected),
                    Some(value) => match reading(value) {
                        Some(kind) => Mode::Osd(kind),
                        None => {
                            return ExtraFlagOutcome::Error(format!("unknown --mode '{value}'"));
                        }
                    },
                    None => return ExtraFlagOutcome::Error("--mode requires a value".into()),
                };
                ExtraFlagOutcome::Handled
            }
            "--level" | "--percent" => {
                let Some(value @ 0..=100) = rest.next().and_then(|v| v.parse::<u8>().ok()) else {
                    return ExtraFlagOutcome::Error(format!(
                        "{flag} requires an integer in 0..=100"
                    ));
                };
                if flag == "--level" {
                    self.level = value;
                } else {
                    self.alert.percent = value;
                }
                ExtraFlagOutcome::Handled
            }
            "--critical" => {
                self.alert.critical = true;
                ExtraFlagOutcome::Handled
            }
            "--charging" => {
                self.charging = true;
                ExtraFlagOutcome::Handled
            }
            "--discharging" => {
                self.charging = false;
                ExtraFlagOutcome::Handled
            }
            "--privacy" => {
                self.privacy = true;
                ExtraFlagOutcome::Handled
            }
            _ => ExtraFlagOutcome::Unhandled,
        }
    }

    fn show_alert(&mut self, host: &mut HostState) {
        self.mode = Mode::BatteryAlert;
        host.shell
            .with_component_mut::<BatteryAlert, _>(|alert| alert.start(self.alert));
        host.dirty = true;
    }

    fn trigger_osd(&mut self, kind: OsdKind, host: &mut HostState) {
        self.mode = Mode::Osd(kind);
        let level = self.level;
        let params = match kind {
            OsdKind::Volume => OsdParams {
                kind,
                title: format!("Volume · {level}%"),
                detail: Some("Studio Headphones".into()),
                level: Some(level),
                critical: false,
            },
            OsdKind::Brightness => OsdParams {
                kind,
                title: format!("Brightness · {level}%"),
                detail: None,
                level: Some(level),
                critical: false,
            },
            OsdKind::Wireless => OsdParams {
                kind,
                title: "Wi-Fi · Studio-5G".into(),
                detail: Some("Connected".into()),
                level: None,
                critical: false,
            },
            OsdKind::Bluetooth => OsdParams {
                kind,
                title: "Bluetooth · On".into(),
                detail: Some("2 devices connected".into()),
                level: None,
                critical: false,
            },
            OsdKind::Battery => OsdParams {
                kind,
                title: format!("Battery · {level}%"),
                detail: Some("42 min remaining".into()),
                level: Some(level),
                critical: level <= 10,
            },
            OsdKind::PowerConnected => OsdParams {
                kind,
                title: "Power Connected".into(),
                detail: Some(format!("Charging · {level}%")),
                level: Some(level),
                critical: false,
            },
            OsdKind::PowerDisconnected => OsdParams {
                kind,
                title: "On Battery".into(),
                detail: Some(format!("{level}% remaining")),
                level: Some(level),
                critical: false,
            },
            OsdKind::Output => OsdParams {
                kind,
                title: "Display Output".into(),
                detail: Some("eDP-1".into()),
                level: None,
                critical: false,
            },
        };
        host.shell
            .with_component_mut::<Skylight, _>(|s| s.show_osd(params));
        host.dirty = true;
    }
}

impl PreviewApp for SkylightPreview {
    fn meta(&self) -> PreviewMeta {
        META
    }

    fn mount(&mut self, host: &mut HostState) {
        if let Some(battery) = host.status.battery.as_mut() {
            battery.charging = self.charging;
        }
        host.status.microphone_active = self.privacy;
        host.sync_status();
        host.shell.add(Box::new(Skylight::new()));
        host.shell.add(Box::new(BatteryAlert::new()));
        self.reopen(host);
    }

    fn reopen(&mut self, host: &mut HostState) {
        match self.mode {
            Mode::Card => {
                host.shell.with_component_mut::<Skylight, _>(Skylight::open);
            }
            Mode::Osd(kind) => self.trigger_osd(kind, host),
            Mode::BatteryAlert => self.show_alert(host),
        }
    }

    fn controls(&self, host: &HostState) -> Vec<Control> {
        if alert_open(host) {
            return vec![
                Control::Section("Battery Alert"),
                Control::Toggle {
                    id: "critical",
                    label: "Critical Severity",
                    active: self.alert.critical,
                },
                Control::Stepper {
                    id: "percent",
                    label: "Battery",
                    value: self.alert.percent.into(),
                    min: 0,
                    max: 100,
                    step: 1,
                    unit: "%",
                },
                Control::Action {
                    id: "dismiss",
                    label: "Dismiss Alert",
                    accent: false,
                },
            ];
        }
        let card_open = host
            .shell
            .component::<Skylight>()
            .is_some_and(Skylight::card_open);
        let charging = host.status.battery.as_ref().is_some_and(|b| b.charging);
        let selected_osd = match self.mode {
            Mode::Card | Mode::BatteryAlert => "card",
            Mode::Osd(OsdKind::Volume) => "volume",
            Mode::Osd(OsdKind::Brightness) => "brightness",
            Mode::Osd(OsdKind::Wireless) => "wifi",
            Mode::Osd(OsdKind::Bluetooth) => "bt",
            Mode::Osd(OsdKind::Battery) => "battery",
            Mode::Osd(OsdKind::PowerConnected | OsdKind::PowerDisconnected | OsdKind::Output) => {
                "power"
            }
        };
        vec![
            Control::Section("Skylight HUD"),
            Control::Action {
                id: "toggle_card",
                label: if card_open {
                    "Close HUD Card"
                } else {
                    "Open HUD Card"
                },
                accent: !card_open,
            },
            Control::Choice {
                id: "osd",
                label: "Trigger Reading",
                options: &[
                    ("volume", "Vol"),
                    ("brightness", "Bright"),
                    ("wifi", "Wi-Fi"),
                    ("bt", "BT"),
                    ("battery", "Batt"),
                    ("power", "Power"),
                ],
                selected: selected_osd,
            },
            Control::Stepper {
                id: "level",
                label: "OSD Level",
                value: i32::from(self.level),
                min: 0,
                max: 100,
                step: 10,
                unit: "%",
            },
            Control::Action {
                id: "alert",
                label: "Show Battery Alert",
                accent: false,
            },
            Control::Section("System Status"),
            Control::Toggle {
                id: "charging",
                label: "Battery Charging",
                active: charging,
            },
            Control::Toggle {
                id: "privacy",
                label: "Mic Capture Active",
                active: host.status.microphone_active,
            },
        ]
    }

    fn apply_control(&mut self, event: ControlEvent, host: &mut HostState) {
        match event {
            ControlEvent::Action("toggle_card") => {
                self.mode = Mode::Card;
                host.shell
                    .with_component_mut::<Skylight, _>(Skylight::toggle);
            }
            ControlEvent::Action("alert") => self.show_alert(host),
            ControlEvent::Action("dismiss") => {
                host.shell
                    .with_component_mut::<BatteryAlert, _>(BatteryAlert::cancel);
            }
            ControlEvent::Toggle("critical", critical) => {
                self.alert.critical = critical;
                self.show_alert(host);
            }
            ControlEvent::Stepper("percent", percent) => {
                self.alert.percent = percent.clamp(0, 100) as u8;
                self.show_alert(host);
            }
            ControlEvent::Choice("osd", val) => {
                if let Some(kind) = reading(val) {
                    self.trigger_osd(kind, host);
                }
            }
            ControlEvent::Stepper("level", val) => {
                self.level = val.clamp(0, 100) as u8;
                if let Mode::Osd(kind) = self.mode {
                    self.trigger_osd(kind, host);
                }
            }
            ControlEvent::Toggle("charging", charging) => {
                self.charging = charging;
                if let Some(b) = host.status.battery.as_mut() {
                    b.charging = charging;
                }
                host.sync_status();
            }
            ControlEvent::Toggle("privacy", active) => {
                self.privacy = active;
                host.status.microphone_active = active;
                host.sync_status();
            }
            _ => {}
        }
    }

    fn drain_actions(&mut self, host: &mut HostState) {
        if host
            .shell
            .component_mut::<Skylight>()
            .is_some_and(Skylight::take_open_dial)
        {
            eprintln!("skylight-preview: requested OpenDial");
        }
    }

    fn handle_key(&mut self, event: &PreviewKeyEvent, mods: KeyMods, host: &mut HostState) -> bool {
        if mods.has(KeyMods::CTRL) || mods.has(KeyMods::ALT) {
            return false;
        }
        // Let the production modal handle dismissal and consume unrelated
        // keys. Only the severity control can edit a live alert.
        let control = if alert_open(host) {
            match event.keysym {
                Keysym::c | Keysym::C => ControlEvent::Toggle("critical", !self.alert.critical),
                _ => return false,
            }
        } else {
            match event.keysym {
                Keysym::space => ControlEvent::Action("toggle_card"),
                Keysym::_1 => ControlEvent::Choice("osd", "volume"),
                Keysym::_2 => ControlEvent::Choice("osd", "brightness"),
                Keysym::_3 => ControlEvent::Choice("osd", "wifi"),
                Keysym::_4 => ControlEvent::Choice("osd", "bt"),
                Keysym::_5 => ControlEvent::Choice("osd", "battery"),
                Keysym::_6 => ControlEvent::Choice("osd", "power"),
                Keysym::_7 => ControlEvent::Action("alert"),
                Keysym::c | Keysym::C => ControlEvent::Toggle("charging", !self.charging),
                Keysym::p | Keysym::P => ControlEvent::Toggle("privacy", !self.privacy),
                Keysym::r | Keysym::R => {
                    self.reopen(host);
                    return true;
                }
                _ => return false,
            }
        };
        self.apply_control(control, host);
        host.dirty = true;
        true
    }
}

fn main() -> ExitCode {
    let mut app = SkylightPreview::default();
    match parse_cli(META, std::env::args().skip(1), |flag, rest| {
        app.parse_flag(flag, rest)
    }) {
        CliAction::Run(common) => run_preview(app, common),
        CliAction::ExitSuccess => ExitCode::SUCCESS,
        CliAction::ExitFailure(msg) => {
            eprintln!("skylight-preview: {msg}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mode_and_level_flags() {
        let mut app = SkylightPreview::default();
        let action = parse_cli(
            META,
            [
                "--mode",
                "volume",
                "--level",
                "85",
                "--discharging",
                "--privacy",
            ]
            .into_iter()
            .map(String::from),
            |f, r| app.parse_flag(f, r),
        );
        assert!(matches!(action, CliAction::Run(_)));
        assert_eq!(app.mode, Mode::Osd(OsdKind::Volume));
        assert_eq!(app.level, 85);
        assert!(!app.charging);
        assert!(app.privacy);
    }

    #[test]
    fn headless_mount_renders_card_and_osd() {
        for mode in [Mode::Card, Mode::Osd(OsdKind::Volume)] {
            let mut app = SkylightPreview {
                mode,
                ..Default::default()
            };
            let mut host = HostState::new(true, 1.0).unwrap();
            host.reduced_motion = true;
            host.sync_design();
            app.mount(&mut host);
            let input = tessera_shell::Input::new((560.0, 420.0), 0.016);
            host.shell.prepare_frame(&input);
            assert!(host.shell.requires_composition());
        }
    }
    #[test]
    fn alert_flags_are_independent_of_reading_level_and_argument_order() {
        let mut app = SkylightPreview::default();
        let action = parse_cli(
            META,
            [
                "--critical",
                "--percent",
                "4",
                "--mode",
                "battery-alert",
                "--level",
                "80",
            ]
            .into_iter()
            .map(String::from),
            |f, r| app.parse_flag(f, r),
        );
        assert!(matches!(action, CliAction::Run(_)));
        assert_eq!(app.mode, Mode::BatteryAlert);
        assert_eq!(
            app.alert,
            BatteryAlertParams {
                percent: 4,
                critical: true
            }
        );
        assert_eq!(app.level, 80);
        for invalid in ["101", "-1", "invalid"] {
            let result = parse_cli(
                META,
                ["--percent", invalid].into_iter().map(String::from),
                |f, r| app.parse_flag(f, r),
            );
            assert!(matches!(result, CliAction::ExitFailure(_)));
        }
    }

    #[test]
    fn modal_owns_keys_until_dismissal_and_reopens_with_the_selected_severity() {
        let mut app = SkylightPreview::default();
        let mut host = HostState::new(true, 1.).unwrap();
        let input = tessera_shell::Input::new((520., 520.), 0.016);
        let key = |keysym| PreviewKeyEvent {
            keysym,
            utf8: None,
            raw_code: 0,
            time: 0,
        };
        app.mount(&mut host);
        assert!(app.handle_key(&key(Keysym::_7), KeyMods::NONE, &mut host));
        host.shell.prepare_frame(&input);
        assert!(host.shell.requires_composition() && host.shell.captures_keyboard());
        assert!(!host.shell.component::<Skylight>().unwrap().card_open());
        assert!(app.handle_key(&key(Keysym::c), KeyMods::NONE, &mut host));
        assert!(app.alert.critical && app.charging);
        app.apply_control(ControlEvent::Stepper("percent", 3), &mut host);
        assert!(!app.handle_key(&key(Keysym::_5), KeyMods::NONE, &mut host));
        assert!(!app.handle_key(&key(Keysym::Escape), KeyMods::NONE, &mut host));
        host.shell.key_char(tessera_primitives::input::KeyChar {
            keysym: Keysym::Escape.raw(),
            ch: None,
            mods: KeyMods::NONE,
        });
        host.shell.prepare_frame(&input);
        assert!(!host.shell.captures_keyboard());
        assert!(app.handle_key(&key(Keysym::r), KeyMods::NONE, &mut host));
        assert!(alert_open(&host));
        assert_eq!(
            app.alert,
            BatteryAlertParams {
                percent: 3,
                critical: true
            }
        );
        app.apply_control(ControlEvent::Action("dismiss"), &mut host);
        host.shell.prepare_frame(&input);
        assert!(app.handle_key(&key(Keysym::_5), KeyMods::NONE, &mut host));
        assert_eq!(app.mode, Mode::Osd(OsdKind::Battery));
        app.reopen(&mut host);
        assert!(!alert_open(&host));
        assert!(host.shell.component::<Skylight>().unwrap().is_osd_active());
        assert!(app.handle_key(&key(Keysym::c), KeyMods::NONE, &mut host));
        assert!(!app.charging && app.alert.critical);
    }
}
