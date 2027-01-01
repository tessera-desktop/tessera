//! Compare the presented image after every update against an independent
//! full render. Reading the offscreen surface does not request another frame.
use super::*;
use tessera_composite::presentation::{SurfaceDamageFrame, SurfacePlacement};
use tessera_primitives::{Rect, SurfaceGeometry, WindowId};
use tessera_shell_compositor::{Reel, ReelPresentation};

const SIZE: (u32, u32) = (192, 120);

struct Popup {
    bounds: Rect,
    serial: u64,
}

impl SurfaceDamageFrame for Popup {
    fn id(&self) -> usize {
        1
    }
    fn generation(&self) -> u64 {
        self.serial
    }
    fn damage(&self) -> &[Rect] {
        &[]
    }
    fn damage_full(&self) -> bool {
        true
    }
    fn placement(&self) -> SurfacePlacement {
        SurfacePlacement::resolve(
            &SurfaceGeometry {
                position: self.bounds.origin,
                ..Default::default()
            },
            self.bounds.size.w,
            self.bounds.size.h,
        )
    }
}

struct Scene<'a> {
    reel: Option<&'a ReelPresentation>,
    popup: Option<&'a Popup>,
    scale: f32,
}

impl Scene<'_> {
    fn render(
        &self,
        surface: &optics_gfx::Surface,
        canvas: &mut optics_gfx::Canvas,
        delta: &FrameDamage,
    ) -> (u32, FrameDamage, Vec<u8>) {
        let mut frame = surface
            .begin_frame_timeout_with_damage(2_000_000_000, &delta.to_gfx_damage())
            .unwrap();
        let image = frame.image_index();
        let repaint = FrameDamage::for_canvas_repaint(frame.repaint_scope().unwrap());
        let pass = begin_opaque_frame_repaint(
            canvas,
            &mut frame,
            SIZE,
            optics_gfx::rgba(255, 255, 255, 255),
            &repaint,
        )
        .unwrap();
        if let Some(reel) = self.reel {
            draw_reel_scrim(
                &pass,
                (
                    (SIZE.0 as f32 / self.scale) as u32,
                    (SIZE.1 as f32 / self.scale) as u32,
                ),
                self.scale,
                reel,
                tessera_desktop::settings::ColorScheme::Dark,
            );
        }
        if let Some(popup) = self.popup {
            let rect = popup.bounds;
            pass.fill_rect(
                rect.origin.x as f32 * self.scale,
                rect.origin.y as f32 * self.scale,
                rect.size.w as f32 * self.scale,
                rect.size.h as f32 * self.scale,
                optics_gfx::rgba(
                    20,
                    40,
                    80,
                    if popup.serial.is_multiple_of(2) {
                        128
                    } else {
                        220
                    },
                ),
            );
        }
        pass.end().unwrap();
        frame.submit().unwrap().present().unwrap();
        let mut pixels = vec![
            0;
            optics_gfx::ReadbackRegion::full(SIZE.0, SIZE.1)
                .byte_len()
                .unwrap()
        ];
        surface.read_pixels(&mut pixels).unwrap();
        (image, repaint, pixels)
    }
}

#[test]
fn incremental_reel_exit_and_popup_updates_match_full_render() {
    for depth in [2, 3] {
        // [INV-ARCH-193] A missing device cannot certify pixel equivalence.
        let device = optics_gfx::Device::new(true, &[], &[], depth)
            .expect("Reel pixel regression requires Vulkan (Lavapipe is sufficient)");
        for scale in [1.0, 1.5, 2.0] {
            let actual = optics_gfx::Surface::offscreen(&device, SIZE.0, SIZE.1).unwrap();
            let reference = optics_gfx::Surface::offscreen(&device, SIZE.0, SIZE.1).unwrap();
            let mut canvas = optics_gfx::Canvas::new(&actual).unwrap();
            let mut clean = optics_gfx::Canvas::new(&reference).unwrap();
            let mut tracker = ClientDamageTracker::default();
            let windows = [WindowId(1), WindowId(2)].map(tessera_desktop::window::Window::new);
            let mut reel = Reel::new();
            let input = portico_ui::Input::new((1536.0, 960.0), 1.0 / 120.0);
            let display = Rect::new(0, 0, 1536, 960);
            reel.start();
            reel.prepare(
                &input,
                display,
                &windows,
                &[WindowId(1), WindowId(2)],
                Some(WindowId(1)),
            );
            reel.finish();
            let mut repairs = std::collections::BTreeMap::new();
            for tick in 0..48 {
                let was_active = reel.is_active();
                let live = if was_active { windows.as_slice() } else { &[] };
                let presentation = reel.prepare(&input, display, live, &[], None);
                let popup = (tick % 4 != 3).then_some(Popup {
                    bounds: Rect::new(if tick % 4 == 2 { 42 } else { 8 }, 16, 24, 12),
                    serial: tick,
                });
                let local = tracker
                    .assess(popup.iter().map(|p| p as &dyn SurfaceDamageFrame))
                    .into_frame_damage(scale, SIZE);
                // A fading scrim is unbounded. Chrome mode changes own one
                // final full delta, then only the client tracker contributes.
                let delta = if reel.is_active() || was_active {
                    FrameDamage::Full
                } else {
                    local
                };
                let scene = Scene {
                    reel: presentation.as_ref(),
                    popup: popup.as_ref(),
                    scale,
                };
                let (image, repaint, pixels) = scene.render(&actual, &mut canvas, &delta);
                let (_, _, expected) = scene.render(&reference, &mut clean, &FrameDamage::Full);
                if matches!(repaint, FrameDamage::Area(_)) {
                    *repairs.entry(image).or_insert(0usize) += 1;
                }
                if let Some(i) = pixels.iter().zip(&expected).position(|(a, b)| a != b) {
                    let pixel = i as u32 / 4;
                    panic!(
                        "depth={depth} scale={scale} tick={tick} image={image} delta={delta:?} repaint={repaint:?} pixel=({},{}) channel={} actual={} expected={}",
                        pixel % SIZE.0,
                        pixel / SIZE.0,
                        i % 4,
                        pixels[i],
                        expected[i]
                    );
                }
            }
            assert!(
                repairs.len() == depth as usize && repairs.values().all(|&count| count >= 2),
                "need repeated partial repairs on every image at depth {depth}: {repairs:?}"
            );
        }
    }
}
