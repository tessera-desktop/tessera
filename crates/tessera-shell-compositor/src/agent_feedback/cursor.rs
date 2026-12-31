//! Observer-only cursor projection. An action temporarily replaces the
//! application shape without changing what the agent seat requested.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use portico_ui::{Color, Frame, LayoutOpts, Rect};
use tessera_assets::cursors::EmbeddedDir;
use tessera_design::{
    Design,
    materials::{chrome_place, surface_layout},
};
use tessera_primitives::{
    Point,
    cursor_shape::{DEFAULT_SHAPE, xdg_names},
};
use tessera_shell::component::{Localizer, Message, SCREEN_CORNER_INSET, ellipsize};

use super::{
    CLICK_PULSE_FOR, InteractionDomainId, VisualActivity, centered_rect, render_click_ripple,
    render_shape,
};

const CURSOR_SIZE: f32 = 24.0;
const TAG_WIDTH_LIMIT: f32 = 112.0;
const TAG_OFFSET: (f32, f32) = (10.0, 9.0);
const TAG_HEIGHT: f32 = 19.0;
const ACTION_SPRITES: [&str; 5] = [
    "click",
    "scroll-up",
    "scroll-down",
    "scroll-left",
    "scroll-right",
];

/// Both the action name and artwork come from the trusted compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Click(u32),
    Drag,
    Keyboard,
    Up,
    Down,
    Left,
    Right,
}

impl Action {
    pub(super) fn scroll(dx: f32, dy: f32) -> Self {
        if dy.abs() >= dx.abs() {
            if dy < 0.0 { Self::Up } else { Self::Down }
        } else if dx < 0.0 {
            Self::Left
        } else {
            Self::Right
        }
    }

    pub(super) fn sprite(self) -> &'static str {
        match self {
            Self::Click(_) => "click",
            Self::Drag => "grabbing",
            Self::Keyboard => "text",
            Self::Up => "scroll-up",
            Self::Down => "scroll-down",
            Self::Left => "scroll-left",
            Self::Right => "scroll-right",
        }
    }

    pub(super) fn label(self) -> Message {
        match self {
            Self::Click(0x111) => Message::AgentRightClick,
            Self::Click(0x112) => Message::AgentMiddleClick,
            Self::Click(_) => Message::AgentClick,
            Self::Drag => Message::AgentTagDrag,
            Self::Keyboard => Message::AgentKeyboard,
            Self::Up => Message::AgentScrollUp,
            Self::Down => Message::AgentScrollDown,
            Self::Left => Message::AgentScrollLeft,
            Self::Right => Message::AgentScrollRight,
        }
    }

    fn tag(self) -> Message {
        match self {
            Self::Click(0x111) => Message::AgentTagRightClick,
            Self::Click(0x112) => Message::AgentTagMiddleClick,
            Self::Click(_) => Message::AgentTagClick,
            Self::Drag => Message::AgentTagDrag,
            Self::Keyboard => Message::AgentTagKeyboard,
            Self::Up => Message::AgentTagScrollUp,
            Self::Down => Message::AgentTagScrollDown,
            Self::Left => Message::AgentTagScrollLeft,
            Self::Right => Message::AgentTagScrollRight,
        }
    }
}

pub(super) struct AgentCursorSet {
    sprites: HashMap<&'static str, optics_gfx::Image>,
}

fn sprite_names() -> impl Iterator<Item = &'static str> {
    (DEFAULT_SHAPE..=36)
        .map(|shape| xdg_names(shape)[0])
        .chain(ACTION_SPRITES)
}

impl AgentCursorSet {
    pub(super) fn upload(device: &optics_gfx::Device, theme: &EmbeddedDir) -> Self {
        let sprites = sprite_names()
            .filter_map(|name| {
                let raster = theme.cursor(name)?.rasterize(96).ok()?;
                let image = optics_gfx::Image::from_bytes(
                    device,
                    raster.width(),
                    raster.height(),
                    optics_gfx::Format::Bgra8Unorm,
                    raster.as_bgra(),
                )
                .ok()?;
                Some((name, image))
            })
            .collect();
        Self { sprites }
    }

    fn get(&self, shape: Option<u32>, action: Option<Action>) -> Option<&optics_gfx::Image> {
        action
            .and_then(|op| self.sprites.get(op.sprite()))
            .or_else(|| {
                xdg_names(shape.unwrap_or(DEFAULT_SHAPE))
                    .iter()
                    .find_map(|name| self.sprites.get(name))
            })
            .or_else(|| self.sprites.get("default"))
    }
}

/// The press shrinks about the hotspot and settles before the ripple ends.
fn click_size(age: Duration) -> f32 {
    let t = (age.as_secs_f32() / 0.125).min(2.0);
    let progress = tessera_shell::widgets::motion::smoothstep(1.0 - (t - 1.0).abs());
    CURSOR_SIZE * (1.0 - 0.16 * progress)
}

pub(super) fn render_agent_glyph(
    f: &mut Frame,
    domain: InteractionDomainId,
    activity: &VisualActivity,
    pos: Point,
    display: (f32, f32),
    alpha: u8,
    now: Instant,
    design: &Design,
    cursor_set: Option<&AgentCursorSet>,
    i18n: &Localizer,
    painted: &mut Vec<Rect>,
) {
    let action = activity.action(now);
    let mut size = CURSOR_SIZE;
    if let Some(pulse) = activity.click_pulse
        && now.saturating_duration_since(pulse.at) < CLICK_PULSE_FOR
    {
        if matches!(action, Some(Action::Click(_))) {
            size = click_size(now.saturating_duration_since(pulse.at));
        }
        painted.push(centered_rect(pulse.position, 48.0));
        render_click_ripple(f, domain, pulse.position, pulse.at, now, alpha, design);
    }

    // All built-in AI sprites use a centered hotspot, including the
    // transient actions. Physical XDG cursors keep their own hotspots.
    let id = format!("tessera-agent-glyph-{}", domain.0);
    painted.push(centered_rect(pos, CURSOR_SIZE));
    if let Some(image) = cursor_set.and_then(|set| set.get(activity.cursor_shape, action)) {
        let rect = centered_rect(pos, size);
        f.place(
            &id,
            &chrome_place(rect, LayoutOpts::default()),
            |f| unsafe {
                f.image_tinted(
                    image.as_raw(),
                    rect.w,
                    rect.h,
                    tessera_design::colors::image_opacity(alpha),
                );
            },
        );
    } else {
        // Headless previews and failed uploads still mark a clear landing area.
        render_shape(
            f,
            &id,
            centered_rect(pos, size * 0.7),
            Color::TRANSPARENT,
            design.colors.agent_cursor.with_alpha(alpha),
            2.0,
            5.0,
        );
    }
    painted.push(render_tag(
        f,
        domain,
        Some(pos),
        action,
        display,
        alpha,
        design,
        i18n,
    ));
}

fn tag_rect(position: Option<Point>, width: f32, height: f32, display: (f32, f32)) -> Rect {
    let w = width.min(display.0).min(TAG_WIDTH_LIMIT);
    let h = height.min(display.1);
    let (x, y) = if let Some(pos) = position {
        let place = |p: f32, offset: f32, length: f32, limit: f32| {
            if p + offset + length <= limit {
                p + offset
            } else {
                p - offset - length
            }
        };
        (
            place(pos.x as f32, TAG_OFFSET.0, w, display.0),
            place(pos.y as f32, TAG_OFFSET.1, h, display.1),
        )
    } else {
        ((display.0 - w) * 0.5, SCREEN_CORNER_INSET)
    };
    Rect {
        x: x.clamp(0., display.0 - w),
        y: y.clamp(0., display.1 - h),
        w,
        h,
    }
}

pub(super) fn render_tag(
    f: &mut Frame,
    domain: InteractionDomainId,
    pos: Option<Point>,
    action: Option<Action>,
    display: (f32, f32),
    alpha: u8,
    design: &Design,
    i18n: &Localizer,
) -> Rect {
    let size = design.typography.footnote;
    let label = action.map_or_else(
        || "AI".to_owned(),
        |op| format!("AI | {}", i18n.text(op.tag())),
    );
    let width = (f.measure_text(&label, size).width + 12.0).ceil().max(23.0);
    let height = if action.is_some() { TAG_HEIGHT } else { 16.0 };
    let rect = tag_rect(pos, width, height, display);
    let label = ellipsize(f, &label, size, (rect.w - 8.0).max(0.0));
    let colors = &design.colors;
    f.place(
        &format!("tessera-agent-action-{}", domain.0),
        &chrome_place(
            rect,
            LayoutOpts {
                bg: colors.agent_tag_surface.with_alpha(alpha),
                border: colors.agent_tag_border.with_alpha(alpha),
                border_width: 1.0,
                corner_radii: portico_ui::CornerRadii::uniform(5.0),
                padding: portico_ui::Insets::ZERO,
                ..surface_layout()
            },
        ),
        |f| {
            f.push_style(portico_ui::Style::new().with_fg(colors.agent_tag_text.with_alpha(alpha)));
            f.centered(rect.w, rect.h, |f| {
                f.label_with(
                    &label,
                    &portico_ui::LabelOpts {
                        size,
                        weight: 600.0,
                        ..Default::default()
                    },
                );
            });
            f.pop_style();
        },
    );
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use tessera_assets::cursors;

    const OPERATIONS: [Action; 9] = [
        Action::Click(0x110),
        Action::Click(0x111),
        Action::Click(0x112),
        Action::Drag,
        Action::Keyboard,
        Action::Up,
        Action::Down,
        Action::Left,
        Action::Right,
    ];

    #[test]
    fn all_protocol_shapes_and_action_sprites_have_a_centered_source() {
        let zh = Localizer::new("zh-CN");
        assert_eq!(
            OPERATIONS.map(|op| zh.text(op.tag())),
            [
                "单击", "右键", "中键", "拖动", "输入", "上滚", "下滚", "左滚", "右滚"
            ]
        );
        assert_eq!(
            OPERATIONS.map(Action::sprite),
            [
                "click",
                "click",
                "click",
                "grabbing",
                "text",
                "scroll-up",
                "scroll-down",
                "scroll-left",
                "scroll-right"
            ]
        );
        for theme in [&cursors::AI_LIGHT, &cursors::AI_DARK] {
            for name in sprite_names() {
                let doc = theme
                    .cursor(name)
                    .unwrap_or_else(|| panic!("missing AI sprite {name}"));
                assert_eq!(doc.normalized_hotspot(), (0.5, 0.5), "{name}");
            }
        }
    }

    #[test]
    fn uploads_all_shapes_and_actions_for_both_schemes() {
        let Ok(device) = optics_gfx::Device::new(true, &[], &[], 0) else {
            eprintln!("skipping agent cursor upload test because Vulkan is unavailable");
            return;
        };
        let feedback = super::super::AgentFeedback::new(&device);
        let Some(sets) = &feedback.cursor_sets else {
            panic!("missing cursor sets")
        };
        for set in sets {
            assert_eq!(set.sprites.len(), 36 + ACTION_SPRITES.len());
            for shape in DEFAULT_SHAPE..=36 {
                assert!(std::ptr::eq(
                    set.get(Some(shape), None).unwrap(),
                    &set.sprites[xdg_names(shape)[0]]
                ));
            }
            for op in OPERATIONS {
                assert!(std::ptr::eq(
                    set.get(Some(4), Some(op)).unwrap(),
                    &set.sprites[op.sprite()]
                ));
            }
            assert!(std::ptr::eq(
                set.get(Some(u32::MAX), None).unwrap(),
                &set.sprites["default"]
            ));
        }
        drop(feedback);
    }

    #[test]
    fn press_contracts_and_returns_to_full_size_about_the_same_point() {
        let pos = Point { x: 97, y: 59 };
        let at_press = click_size(Duration::ZERO);
        let contracted = click_size(Duration::from_millis(125));
        assert!(contracted < at_press);
        assert_eq!(at_press, CURSOR_SIZE);
        assert_eq!(click_size(CLICK_PULSE_FOR), CURSOR_SIZE);
        let rect = centered_rect(pos, contracted);
        assert_eq!((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5), (97., 59.));
    }

    #[test]
    fn tag_flips_on_both_axes_and_clamps_on_tiny_outputs() {
        for (w, h) in [(23., 16.), (56., 19.), (112., 19.)] {
            for (x, y) in [(0, 0), (299, 0), (0, 199), (299, 199)] {
                let rect = tag_rect(Some(Point { x, y }), w, h, (300., 200.));
                assert!(rect.x >= 0. && rect.y >= 0.);
                assert!(rect.x + rect.w <= 300. && rect.y + rect.h <= 200.);
                assert_eq!(rect.x > x as f32, x == 0);
                assert_eq!(rect.y > y as f32, y == 0);
            }
            let tiny = tag_rect(Some(Point { x: 1, y: 1 }), w, h, (4., 4.));
            assert_eq!((tiny.x, tiny.y, tiny.w, tiny.h), (0., 0., 4., 4.));
        }
    }
}
