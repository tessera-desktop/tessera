use super::AppearanceModule;
use crate::kit::{self, Kit, metrics, weight};
use portico_ui::{Align, Frame, LayoutOpts};
use tessera_i18n::Message;

impl AppearanceModule {
    pub(super) fn header(&mut self, f: &mut Frame, kit: &Kit, height: f32) {
        let i18n = kit.i18n();
        let m = metrics();
        let labels = [
            i18n.text(Message::PreviewPluggedIn),
            i18n.text(Message::PreviewOnBattery),
        ];
        let width = kit::segmented_width(f, kit, &labels);
        let mut power = usize::from(self.on_battery);
        kit.space(f, m.space_md);
        if !kit.compact || kit.power.has_battery {
            f.row().width(kit.width).cross(Align::Center).show(|f| {
                let title = i18n.text(Message::Appearance);
                let label = i18n.text(Message::WallpaperPreview);
                let title_width = kit.measure(f, title, kit.title_size()) + m.space_xl;
                let label_width = kit.measure(f, label, kit.caption_size()) + m.space_md;
                let available = kit.width - width;
                if !kit.power.has_battery || available >= title_width + label_width {
                    f.text(title)
                        .size(kit.title_size())
                        .weight(weight::SEMIBOLD)
                        .color(kit.palette().text)
                        .show();
                }
                if !kit.power.has_battery {
                    return;
                }
                f.flex(1.);
                f.spacer(0.);
                if available >= label_width {
                    f.text(label)
                        .size(kit.caption_size())
                        .color(kit.palette().text_secondary)
                        .show();
                    f.spacer(m.space_sm);
                }
                kit::segmented(
                    f,
                    kit,
                    "preview-power",
                    &mut power,
                    &labels,
                    width.min(kit.width),
                );
            });
            kit.space(f, m.space_md);
        }
        self.on_battery = power == 1;
        let h = (height * 0.31).min(kit.width * 0.52).min(272.);
        let (node, ()) = f
            .column()
            .with_opts(&LayoutOpts {
                width: kit.width,
                height: h,
                bg: kit.palette().card,
                corner_radii: portico_ui::CornerRadii::uniform(m.card_radius),
                ..Default::default()
            })
            .id_label("desktop-preview", i18n.text(Message::WallpaperPreview))
            .show(|_| {});
        self.node = node.id;
        kit.space(f, m.space_lg);
    }

    pub(super) fn select_theme(&mut self, id: Option<String>) {
        self.draft.accent_color = if id == self.authoritative.theme {
            self.authoritative.accent_color
        } else {
            None
        };
        self.selected_palette = None;
        self.draft.theme = id;
    }
}
