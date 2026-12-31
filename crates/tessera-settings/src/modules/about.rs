use crate::app::device::Device;
use crate::kit::{metrics, weight};
use crate::module::{
    ApplyPolicy, Kit, ModuleCategory, ModuleEvents, ModuleId, ModuleMetadata, SettingsModule,
};
use portico_ui::{Align, CornerRadii, Frame, Insets, LayoutOpts};
use tessera_desktop::settings::SettingsSnapshot;
use tessera_i18n::Message;

pub(crate) struct AboutModule(pub Device);

impl SettingsModule for AboutModule {
    fn metadata(&self) -> ModuleMetadata {
        ModuleMetadata {
            id: ModuleId::new("about"),
            title: Message::AboutDevice,
            summary: Message::AboutDescription,
            icon: tessera_design::icons::Glyph::Info,
            category: ModuleCategory::System,
            keywords: &[
                "hardware", "system", "computer", "device", "model", "cpu", "memory", "kernel",
                "设备", "硬件", "系统", "内存",
            ],
            apply_policy: ApplyPolicy::Local,
        }
    }
    fn update_settings(&mut self, _: &SettingsSnapshot) {}
    fn render(&mut self, f: &mut Frame, kit: &Kit, _out: &mut ModuleEvents) {
        let d = &self.0;
        let i = kit.i18n();
        let value = |v| available(v, i.text(Message::Unavailable));
        let hardware = [
            (Message::Processor, value(&d.cpu)),
            (Message::Memory, value(&d.memory)),
        ];
        let wide = kit.group(f, "device", None, None, |g| {
            let width = g.inner_width();
            let wide = width >= kit.scaled(480.);
            g.custom(|f, k| {
                let m = metrics();
                let gap = if wide {
                    m.space_lg + m.space_sm
                } else {
                    m.space_md
                };
                let art = if wide { width * 0.44 } else { width };
                let caption = if wide { width - art - gap } else { width };
                let layout = if wide { f.row() } else { f.column() };
                layout.width(width).gap(gap).cross(Align::Center).show(|f| {
                    f.column()
                        .with_opts(&LayoutOpts {
                            width: art,
                            bg: k.palette.control,
                            corner_radii: CornerRadii::uniform(m.card_radius - m.space_xs),
                            padding: Insets::xy(0., m.space_sm),
                            cross: Align::Center,
                            ..Default::default()
                        })
                        .show(|f| {
                            k.device_art(f, d.family, art, art.min(if wide { 184. } else { 156. }));
                            k.prose(
                                f,
                                i.text(Message::DeviceDragHint),
                                k.caption_size(),
                                k.palette.text_secondary,
                                art - 2. * m.space_sm,
                            );
                        });
                    device_summary(f, k, d, caption, if wide { &hardware } else { &[] });
                });
            });
            wide
        });
        if !wide {
            kit.group(
                f,
                "hardware",
                Some(i.text(Message::SettingsCategoryHardware)),
                None,
                |g| {
                    for (label, text) in hardware {
                        g.value(i.text(label), None, text);
                    }
                },
            );
        }
        kit.group(
            f,
            "system",
            Some(i.text(Message::SettingsCategorySystem)),
            None,
            |g| {
                g.value(i.text(Message::OperatingSystem), None, value(&d.os));
                g.value(i.text(Message::KernelVersion), None, value(&d.kernel));
            },
        );
    }
}

fn available<'a>(text: &'a str, fallback: &'a str) -> &'a str {
    if text.is_empty() { fallback } else { text }
}

fn device_summary(f: &mut Frame, k: &Kit, d: &Device, caption: f32, hardware: &[(Message, &str)]) {
    let i = k.i18n();
    let m = metrics();
    let align = if !hardware.is_empty() {
        Align::Start
    } else {
        Align::Center
    };
    f.column()
        .width(caption)
        .cross(align)
        .gap(m.space_lg)
        .show(|f| {
            f.column()
                .width(caption)
                .cross(align)
                .gap(m.space_xs)
                .show(|f| {
                    if !d.vendor.is_empty() {
                        k.prose(
                            f,
                            &d.vendor,
                            k.caption_size(),
                            k.palette.text_secondary,
                            caption,
                        );
                    }
                    let title = if d.model.is_empty() {
                        i.text(Message::UnknownDevice)
                    } else {
                        &d.model
                    };
                    f.text(title)
                        .size(k.title_size())
                        .weight(weight::SEMIBOLD)
                        .color(k.palette.text)
                        .align(align)
                        .wrap(true)
                        .max_width(caption)
                        .show();
                });
            for &(label, text) in hardware {
                f.column().width(caption).gap(m.space_xs).show(|f| {
                    k.prose(
                        f,
                        i.text(label),
                        k.caption_size(),
                        k.palette.text_secondary,
                        caption,
                    );
                    k.prose(f, text, k.body_size(), k.palette.text, caption);
                });
            }
        });
}
