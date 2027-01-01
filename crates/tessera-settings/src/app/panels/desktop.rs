//! A transparent desktop study over the live wallpaper. Only the wallpaper
//! needs to advance at video cadence. Resolve fonts and artwork off-thread.
use super::*;
use optics_gfx::{Device, Format};
use portico_ui::Color;
use tessera_assets::{RasterImage, VectorDocument, cursors, decode_file};
use tessera_design::{Design, SettingsColors};
use tessera_desktop::settings::{Contrast, DesktopPreferences, Material};
use tessera_launch_services::icons;
use tessera_wl_client::{WakeReceiver, WakeSignal, wake_channel};

const W: u32 = 1080;
const H: u32 = 480;

#[derive(Clone, PartialEq)]
struct Scene {
    design: Design,
    font: String,
    mono: String,
    scale: f64,
    icons: String,
    cursor: String,
    size: u32,
    battery: Option<bool>,
}

impl Scene {
    fn new(
        design: Design,
        prefs: &DesktopPreferences,
        battery: bool,
        snapshot: Option<&tessera_desktop::settings::SettingsSnapshot>,
    ) -> Self {
        let mut source = snapshot.map(|s| s.power).unwrap_or_default();
        source.on_battery = battery;
        let ceilings = prefs
            .material_power
            .ceilings(source, snapshot.and_then(|s| s.battery));
        let material = if prefs.effective_contrast() == Contrast::High {
            Material::Opaque
        } else {
            tessera_desktop::settings::resolve_material(prefs.material, ceilings).effective
        };
        Self {
            design: design.with_material(material),
            font: prefs.font_name.clone(),
            mono: prefs.monospace_font_name.clone(),
            scale: prefs.text_scale,
            icons: prefs.icon_theme.clone(),
            cursor: prefs.cursor_theme.clone(),
            size: prefs.cursor_size,
            battery: source.has_battery.then_some(battery),
        }
    }

    fn raster(&self) -> Result<RasterImage, tessera_assets::DecodeError> {
        let p = SettingsColors::for_design(&self.design);
        let panel = self.design.surfaces.floating_panel.body;
        let dock = self.design.surfaces.dock.body;
        let (family, size) = font(&self.font, self.scale);
        let (mono, mono_size) = font(&self.mono, self.scale);
        let mut symbols = String::new();
        let mut images = Vec::new();
        let bases = icons::icon_search_bases();
        for (i, (name, path)) in [
            ("folder", "M2 6h8l2 2h10v12H2Z"),
            ("web-browser", "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M2 12h20M12 2q-9 10 0 20 9-10 0-20"),
            ("utilities-terminal","M4 6l6 6-6 6M12 18h8"),
            ("accessories-text-editor","M4 20l1-5L17 3l4 4L9 19ZM14 6l4 4"),
            ("preferences-system","M3 8h5m4 0h9M3 16h9m4 0h5M8 8a2 2 0 1 0 4 0 2 2 0 1 0-4 0M12 16a2 2 0 1 0 4 0 2 2 0 1 0-4 0")
        ].into_iter().enumerate() {
            let x = 186 + 36 * i as u32;
            if let Some(image) = icons::resolve_icon(name, Some(&self.icons), &bases, 52)
                .and_then(|path| decode_file(&path, 52).ok()) {
                images.push((x * 2 - 2, 400, image));
            } else {
                symbols.push_str(&format!(r#"<path transform="translate({x} 201)" d="{path}"/>"#));
            }
        }
        let svg = format!(
            include_str!("desktop.svg"),
            window = hex(p.canvas),
            rail = hex(p.card),
            text = hex(p.text),
            muted = hex(p.text_secondary),
            accent = hex(p.accent),
            track = hex(p.control),
            tint = hex(p.canvas.lerp(p.accent, 0.23)),
            panel = hex(panel),
            opacity = panel.a() as f32 / 255.,
            dock = hex(dock),
            dock_opacity = dock.a() as f32 / 255.,
            show_battery = if self.battery.is_some() {
                "inline"
            } else {
                "none"
            },
            battery = if self.battery == Some(true) {
                "M413 55h5"
            } else {
                "M416 50l-3 5h5l-3 5"
            },
            family = family,
            size = size * 1.5,
            mono = mono,
            mono_size = mono_size * 1.15,
            symbols = symbols
        );
        // VectorDocument contains the viewport in a square. Keep the centre strip.
        let square = VectorDocument::parse(svg.as_bytes())?.rasterize(W)?;
        let offset = (W * (W - H) * 2) as usize;
        let mut pixels = square.as_bgra()[offset..offset + (W * H * 4) as usize].to_vec();
        if let Some(cursor) = self.pointer() {
            images.push((534, 226, cursor));
        }
        for (x, y, image) in images {
            composite(&mut pixels, x, y, &image);
        }
        RasterImage::new(W, H, pixels)
    }

    fn pointer(&self) -> Option<RasterImage> {
        let extent = self.size.clamp(8, 128) * 2;
        let dark = match self.cursor.as_str() {
            "tessera-user-light" => false,
            "tessera-user-dark" => true,
            tessera_desktop::settings::DEFAULT_CURSOR_THEME => self.design.is_light(),
            name => {
                if std::path::Path::new(name)
                    .file_name()
                    .is_some_and(|n| n == name)
                {
                    for root in icons::cursor_search_bases() {
                        let dir = root.join(name).join("cursors");
                        for key in tessera_primitives::cursor_shape::xdg_names(1) {
                            for ext in ["svg", "svgz", "png"] {
                                let file = dir.join(format!("{key}.{ext}"));
                                if file.is_file()
                                    && let Ok(image) = decode_file(&file, extent)
                                {
                                    return Some(image);
                                }
                            }
                        }
                    }
                }
                self.design.is_light()
            }
        };
        let theme = if dark {
            cursors::USER_DARK
        } else {
            cursors::USER_LIGHT
        };
        theme.cursor("default")?.rasterize(extent).ok()
    }
}

fn hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

fn font(description: &str, scale: f64) -> (String, f64) {
    let (family, pt) = description
        .rsplit_once(' ')
        .and_then(|(family, pt)| Some((family, pt.parse::<f64>().ok()?)))
        .filter(|(_, pt)| pt.is_finite() && *pt > 0.)
        .unwrap_or((description, 10.));
    let escaped = family
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    (escaped, (pt * scale).clamp(5., 32.))
}

// Both rasters are premultiplied BGRA.
fn composite(pixels: &mut [u8], x: u32, y: u32, src: &RasterImage) {
    for row in 0..src.height().min(H - y) {
        let start = ((row + y) * W + x) as usize * 4;
        let from = (row * src.width()) as usize * 4;
        for (dst, src) in pixels[start..]
            .chunks_exact_mut(4)
            .zip(src.as_bgra()[from..].chunks_exact(4))
            .take(src.width().min(W - x) as usize)
        {
            for (d, s) in dst.iter_mut().zip(src) {
                *d = s.saturating_add((u16::from(*d) * u16::from(255 - src[3]) / 255) as u8);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Desktop {
    requested: Option<Scene>,
    pending: Option<WakeReceiver<Option<RasterImage>>>,
    texture: Option<Image>,
    elapsed: f32,
    reduced: bool,
}

impl Desktop {
    // One in-flight job. During slider drags only the newest draft follows it.
    pub(super) fn step(
        &mut self,
        host: &SettingsHost,
        prefs: &DesktopPreferences,
        battery: bool,
        wake: &WakeSignal,
    ) {
        if self.pending.is_some() {
            // A previous palette must not flash over a newer selection.
            // Keep intermediate frames for continuous size and font changes.
            if self.requested.as_ref().is_some_and(|scene| {
                scene.design.colors != host.design().with_material(scene.design.material).colors
            }) {
                self.requested = None;
            }
            return;
        }
        let scene = Scene::new(*host.design(), prefs, battery, host.snapshot());
        if self.requested.as_ref() == Some(&scene) {
            return;
        }
        self.requested = Some(scene.clone());
        let (tx, rx) = wake_channel(wake.clone());
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(
                scene
                    .raster()
                    .map_err(|e| log::warn!("desktop preview: {e}"))
                    .ok(),
            );
        });
    }

    pub(super) fn receive(&mut self, device: &Device) -> bool {
        let Some(result) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return false;
        };
        self.pending = None;
        if self.requested.is_none() {
            // Schedule the most recent draft without uploading obsolete pixels.
            return true;
        }
        if let Some(image) = result {
            match Image::from_bytes(device, W, H, Format::Bgra8Unorm, image.as_bgra()) {
                Ok(texture) => {
                    // Continuous font and cursor edits must stay anchored.
                    if self.texture.is_none() {
                        self.elapsed = 0.;
                    }
                    self.texture = Some(texture);
                }
                Err(e) => log::warn!("desktop preview upload: {e}"),
            }
        }
        true
    }

    pub(super) fn advance(&mut self, dt: f32, reduced: bool) -> bool {
        if self.reduced && !reduced {
            self.elapsed = 0.;
        }
        self.reduced = reduced;
        self.elapsed = if reduced {
            1.
        } else {
            (self.elapsed + dt / 0.18).min(1.)
        };
        self.texture.is_some() && self.elapsed < 1.
    }

    pub(super) fn paint(&self, c: &CanvasCommands<'_>, r: Rect) {
        if let Some(image) = &self.texture {
            let (x, y, w, h) = placement(r);
            c.draw_image(image, x, y + 5. * (1. - self.elapsed).powi(3), w, h);
        }
    }
}

fn placement(r: Rect) -> (f32, f32, f32, f32) {
    let scale = (r.w / W as f32).min(r.h / H as f32);
    let (w, h) = (W as f32 * scale, H as f32 * scale);
    ((r.w - w) * 0.5, (r.h - h) * 0.5, w, h)
}

/// Composite the built-in wallpaper and the same desktop artwork into the
/// Appearance gallery's CPU readback. No media playback or Wayland required.
pub fn paint_appearance_sample(
    host: &SettingsHost,
    ui: &mut UiContext<'_>,
    page: &mut tessera_image::RgbaImage,
) -> Result<(), Box<dyn std::error::Error>> {
    use tessera_image::{Filter, RgbaImage, resize, resize_to_fill};
    let Some((
        id,
        Panel::Desktop {
            preferences,
            on_battery,
            ..
        },
    )) = &host.panel
    else {
        return Ok(());
    };
    let r = crate::app::illustration::bounds(ui, *id).ok_or("missing desktop preview")?;
    let (width, height) = (r.w.round() as u32, r.h.round() as u32);
    let wallpaper = tessera_image::decode_memory(tessera_wallpaper::DEFAULT_WALLPAPER_BYTES)?;
    let mut bg = resize_to_fill(&wallpaper, width, height, Filter::Triangle);
    let scene = Scene::new(*host.design(), preferences, *on_battery, host.snapshot()).raster()?;
    let (x, y, w, h) = placement(r);
    let art = RgbaImage::from_raw(W, H, scene.into_bgra()).ok_or("invalid desktop artwork")?;
    let art = resize(&art, w.round() as u32, h.round() as u32, Filter::Triangle);
    for j in 0..art.height().min(height - y as u32) {
        for i in 0..art.width().min(width - x as u32) {
            let [b, g, r, a] = art.get_pixel(i, j);
            let (u, v) = (x as u32 + i, y as u32 + j);
            let mut dst = bg.get_pixel(u, v);
            for (d, s) in dst.iter_mut().zip([r, g, b]) {
                *d = s.saturating_add((u16::from(*d) * u16::from(255 - a) / 255) as u8);
            }
            bg.put_pixel(u, v, dst);
        }
    }
    let (left, top) = (r.x.round() as u32, r.y.round() as u32);
    for j in 0..height.min(page.height().saturating_sub(top)) {
        for i in 0..width.min(page.width().saturating_sub(left)) {
            let dx = 10u32.saturating_sub(i.min(width - 1 - i));
            let dy = 10u32.saturating_sub(j.min(height - 1 - j));
            if dx * dx + dy * dy <= 100 {
                page.put_pixel(left + i, top + j, bg.get_pixel(i, j));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_and_contrast_limit_only_the_sample() {
        let mut prefs = DesktopPreferences {
            material: Material::LiquidGlass,
            ..Default::default()
        };
        prefs.material_power.on_battery = Material::Translucent;
        let design = Design::for_preferences(&prefs);
        assert_eq!(
            Scene::new(design, &prefs, false, None).design.material,
            Material::LiquidGlass
        );
        assert_eq!(
            Scene::new(design, &prefs, true, None).design.material,
            Material::Translucent
        );
        prefs.accessibility.visual.high_contrast = true;
        assert_eq!(
            Scene::new(design, &prefs, true, None).design.material,
            Material::Opaque
        );
        assert_eq!(prefs.material, Material::LiquidGlass);
    }

    #[test]
    fn desktop_preserves_transparency_and_responds_to_type_and_pointer_edits() {
        let prefs = DesktopPreferences::default();
        let mut scene = Scene::new(Design::for_preferences(&prefs), &prefs, false, None);
        let original = scene.raster().unwrap();
        assert_eq!(original.as_bgra()[3], 0);
        scene.font = "A & B <test> \" 16".into();
        scene.scale = 1.5;
        let larger = scene.raster().unwrap();
        assert!(original.as_bgra() != larger.as_bgra());
        scene.size = 96;
        assert!(larger.as_bgra() != scene.raster().unwrap().as_bgra());
    }

    #[test]
    fn live_desktop_submits_wallpaper_and_chrome_together() {
        use optics_gfx::{Canvas, CanvasPassOptions, Damage, Surface};
        use portico_ui::Ui;
        use tessera_i18n::Localizer;
        let Ok(device) = Device::new(true, &[], &[], 0) else {
            return;
        };
        let surface = Surface::offscreen_readback(&device, 1080, 760).unwrap();
        let mut canvas = Canvas::new(&surface).unwrap();
        // SAFETY: UI, snapshot and panels are dropped before the Vulkan device.
        let mut ui = unsafe { Ui::with_device(device.as_raw()) }.unwrap();
        tessera_design::icons::install(&mut ui).unwrap();
        let mut host = SettingsHost::new(None);
        host.apply_snapshot(Default::default());
        let size = (1080., 760.);
        let input = Input::new(size, 0.016);
        let locale = Localizer::new("en-US");
        for _ in 0..2 {
            ui.frame(&input, |f| host.render(f, size, &locale));
            let snapshot = ui.snapshot().unwrap();
            ui.activate(&snapshot).unwrap();
        }
        let mut panels = Panels::default();
        let wake = WakeSignal::new().unwrap();
        panels.wallpaper_step(&device, &mut host, &wake, &locale);
        // Simulate a previous theme still rendering when the selection changes.
        let previous = DesktopPreferences {
            theme: Some("iris".into()),
            ..Default::default()
        };
        panels.desktop.requested.as_mut().unwrap().design = Design::for_preferences(&previous);
        panels.wallpaper_step(&device, &mut host, &wake, &locale);
        assert!(panels.desktop.requested.is_none());
        let start = std::time::Instant::now();
        while panels.desktop.texture.is_none()
            || host.wallpaper_status != Some(crate::kit::WallpaperPreviewStatus::Ready)
        {
            assert!(
                start.elapsed().as_secs() < 10,
                "desktop assets failed to load"
            );
            if panels.receive_wallpaper(&device, &mut host) && panels.desktop.requested.is_none() {
                assert!(panels.desktop.texture.is_none());
                panels.wallpaper_step(&device, &mut host, &wake, &locale);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        ui.frame(&input, |f| host.render(f, size, &locale));
        let snapshot = ui.snapshot().unwrap();
        let mut frame = surface.begin_frame_with_damage(&Damage::Full).unwrap();
        panels.prepare_wallpaper_frame(&device, &mut canvas, &mut frame, surface.format(), &host);
        let session = canvas
            .begin_session(&mut frame, CanvasPassOptions::default())
            .unwrap();
        // SAFETY: snapshot and pass use the same live device.
        unsafe { snapshot.submit(session.as_raw()).unwrap() };
        panels.desktop.elapsed = 1.;
        panels.paint(&mut ui, &snapshot, &host, &input, &session, 1.);
        session.end().unwrap();
        frame.submit().unwrap().present().unwrap();
        let mut page = tessera_image::RgbaImage::new(1080, 760);
        surface.read_pixels(page.as_mut_raw()).unwrap();

        // A non-uniform wallpaper is visible outside the miniature window.
        assert_ne!(page.get_pixel(330, 100), page.get_pixel(330, 240));
        let accent = SettingsColors::for_design(host.design()).accent;
        assert!(
            page.as_raw()
                .chunks_exact(4)
                .take(1080 * 280)
                .filter(|p| *p == [accent.r(), accent.g(), accent.b(), 255])
                .count()
                > 40
        );
    }
}
