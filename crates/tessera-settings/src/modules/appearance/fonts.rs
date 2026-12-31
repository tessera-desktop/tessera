//! Font descriptions can contain a style, a point size and fallback families.
//! Keep the original description until the user explicitly changes a component.
use crate::kit::{self, Group, metrics};
use portico_ui::patterns::{ComboBox, ComboBoxItem};
use tessera_design::icons::Glyph;
use tessera_i18n::Message;

fn split(description: &str) -> (&str, Option<&str>) {
    description
        .trim()
        .rsplit_once(char::is_whitespace)
        .filter(|(_, v)| v.parse::<f32>().is_ok_and(|v| v.is_finite() && v > 0.))
        .map_or((description, None), |(family, size)| {
            (family.trim_end(), Some(size))
        })
}

fn with_size(family: &str, size: Option<&str>) -> String {
    match size {
        Some(pt) => format!("{family} {pt}"),
        None => family.to_owned(),
    }
}

pub(super) fn row(
    group: &mut Group,
    title: Message,
    description: &mut String,
    families: &[String],
    locale: &tessera_i18n::Localizer,
) -> bool {
    let name = locale.text(title);
    let (family, size) = split(description);

    let width = group.choice_width(320.);
    let mut sizes = vec![
        "8", "9", "10", "11", "12", "13", "14", "16", "18", "20", "22", "24", "28", "32",
    ];
    let pt = size.unwrap_or("10");
    let mut index = sizes.iter().position(|v| *v == pt).unwrap_or_else(|| {
        let point = pt.parse::<f32>().unwrap_or(10.);
        let pos = sizes.partition_point(|v| v.parse::<f32>().is_ok_and(|n| n < point));
        sizes.insert(pos, pt);
        pos
    });
    let labels: Vec<_> = sizes.iter().map(|v| format!("{v} pt")).collect();
    let labels: Vec<_> = labels.iter().map(String::as_str).collect();
    let mut chosen = None;
    group.row(name, None, true, width, |f, k| {
        let gap = metrics().space_sm;
        let size_w = k.scaled(90.).min(width);
        let family_w = if width < size_w + gap + k.scaled(100.) {
            width
        } else {
            width - size_w - gap
        };
        f.row()
            .with_opts(&portico_ui::LayoutOpts {
                width,
                wrap: true,
                gap,
                row_gap: gap,
                ..Default::default()
            })
            .show(|f| {
                let selected = families.iter().position(|s| s == family);
                let items: Vec<_> = families
                    .iter()
                    .map(|s| {
                        let icon = k
                            .font_samples
                            .and_then(|samples| samples.get(s))
                            .copied()
                            .unwrap_or_default();
                        ComboBoxItem::new(s).icon(icon)
                    })
                    .collect();
                let combo = ComboBox::new("family")
                    .placeholder(family)
                    .width(family_w)
                    .popup_width(width)
                    .searchable(
                        name,
                        locale.text(Message::SearchFonts),
                        locale.text(Message::NoMatchingFonts),
                        Glyph::Search,
                    );
                if let Some(index) = kit::search_choice(f, k, combo, &items, selected) {
                    chosen = Some(with_size(&families[index], size));
                }
                if kit::choice(f, k, "font-size", &mut index, &labels, size_w, false) {
                    chosen = Some(with_size(family, Some(sizes[index])));
                }
            });
    });
    if let Some(value) = chosen {
        *description = value;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selecting_a_family_keeps_the_point_size() {
        assert_eq!(
            with_size(split("Noto Sans Bold 11.5").0, Some("12")),
            "Noto Sans Bold 12"
        );
        assert_eq!(
            with_size("Noto Sans", split("Sans Bold 11.5").1),
            "Noto Sans 11.5"
        );
        assert_eq!(with_size("Noto Sans", split("Sans").1), "Noto Sans");
    }
}
