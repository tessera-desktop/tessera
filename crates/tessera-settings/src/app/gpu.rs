//! gfx/portico-ui rendering for the Settings window's single surface.

use std::rc::Rc;

use std::ptr;

use portico_ui::{Input, Ui};
use tessera_design::{CursorShape, Design, themes};
use tessera_i18n::Localizer;
use tessera_wl_client::gpu::{Gpu, Swapchain, physical_size};
use wayland_client::protocol::wl_surface;

use super::clipboard;
use crate::SettingsHost;

#[derive(Debug)]
pub enum RenderError {
    Presentation(tessera_wl_client::gpu::Error),
    Gfx(optics_gfx::Error),
    Ui(portico_ui::Error),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Presentation(err) => write!(f, "{err}"),
            Self::Gfx(err) => write!(f, "{err}"),
            Self::Ui(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for RenderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Gfx(err) => Some(err),
            Self::Ui(err) => Some(err),
            Self::Presentation(err) => Some(err),
        }
    }
}

impl From<tessera_wl_client::gpu::Error> for RenderError {
    fn from(err: tessera_wl_client::gpu::Error) -> Self {
        Self::Presentation(err)
    }
}

impl From<optics_gfx::Error> for RenderError {
    fn from(err: optics_gfx::Error) -> Self {
        Self::Gfx(err)
    }
}

impl From<portico_ui::Error> for RenderError {
    fn from(err: portico_ui::Error) -> Self {
        Self::Ui(err)
    }
}

/// What one rendered frame asks of the event loop.
pub struct FrameOutcome {
    /// An eased widget value is still moving; draw again next frame.
    pub animating: bool,
    pub cursor: CursorShape,
}

impl RenderSurface {
    pub fn new(
        gpu: &Rc<Gpu>,
        wl_surface: &wl_surface::WlSurface,
        logical_size: (u32, u32),
        scale: f32,
        clipboard: &Rc<clipboard::Host>,
    ) -> Result<RenderSurface, RenderError> {
        let target = gpu.swapchain(wl_surface, physical_size(logical_size, scale))?;
        let mut context = Context::new(Some(gpu.device()), scale, clipboard)?;
        let ui = &mut context.ui;
        ui.set_panic_on_duplicate_id(cfg!(debug_assertions));
        // Glyphs are host-registered per context since Optics v0.0.88.
        if let Err(error) = tessera_design::icons::install(ui) {
            log::error!("settings: glyphs unavailable: {error}");
        }
        Ok(RenderSurface {
            target,
            context,
            logical_size,
            scale,
            design: None,
            preview: super::illustration::Preview::default(),
            panels: Default::default(),
        })
    }
}

// The Rust constructor has no clipboard parameter. Keep the borrowed
// view and its C owner together, in drop order.
struct Context {
    ui: Ui,
    _owner: OwnedUi,
}

impl Context {
    fn new(
        device: Option<&optics_gfx::Device>,
        scale: f32,
        clipboard: &Rc<clipboard::Host>,
    ) -> Result<Self, portico_ui::Error> {
        // Use the engine default until the first frame installs the application theme.
        let desc = portico_ui::sys::portico_ui_desc {
            device: device.map_or(ptr::null_mut(), |d| d.as_raw().cast()),
            scale,
            clipboard: clipboard.descriptor(),
            ..Default::default()
        };
        let mut raw = ptr::null_mut();
        // SAFETY: Portico copies the descriptor and retains the device. The
        // context holds the clipboard callback data through release.
        let result = unsafe { portico_ui::sys::portico_ui_create(&desc, &mut raw) };
        if result != portico_ui::sys::optics_gfx_result::OPTICS_GFX_OK || raw.is_null() {
            return Err(portico_ui::Error::Create(
                portico_ui::GfxDiagnostic::for_test(result),
            ));
        }
        let owner = OwnedUi {
            raw,
            _clipboard: Rc::clone(clipboard),
        };
        // SAFETY: owner outlives this unique borrowed view.
        let ui = unsafe { Ui::borrow_raw(raw) };
        Ok(Self { ui, _owner: owner })
    }
}

struct OwnedUi {
    raw: *mut portico_ui::sys::portico_ui,
    _clipboard: Rc<clipboard::Host>,
}

impl Drop for OwnedUi {
    fn drop(&mut self) {
        // SAFETY: `portico_ui_create` returned this context and this guard has not
        // released it; the borrowed `Ui` is dropped first.
        unsafe { portico_ui::sys::portico_ui_release(self.raw) };
    }
}

pub struct RenderSurface {
    target: Swapchain,
    context: Context,

    logical_size: (u32, u32),
    scale: f32,
    /// The design the portico-ui base theme was last set from.
    design: Option<Design>,
    preview: super::illustration::Preview,
    pub(super) panels: super::panels::Panels,
}

impl RenderSurface {
    pub(super) fn install_samples(
        &mut self,
        host: &mut SettingsHost,
        samples: super::appearance::Samples,
    ) {
        host.font_samples = samples
            .into_iter()
            .filter_map(|(name, icon)| Some((name, self.context.ui.register_icon(&icon)?)))
            .collect();
    }

    fn cursor(&self, input: &Input) -> CursorShape {
        // The device illustration is a separate canvas pass with its own hit test.
        if self.preview.dragging() {
            CursorShape::Grabbing
        } else if self.preview.hit(input.cursor()) {
            CursorShape::Grab
        } else {
            self.context.ui.cursor_hint().into()
        }
    }

    pub fn logical_size(&self) -> (u32, u32) {
        self.logical_size
    }

    pub fn resize(&mut self, logical_size: (u32, u32), scale: f32) -> Result<(), RenderError> {
        let physical = physical_size(logical_size, scale);
        self.target.resize(physical)?;
        self.logical_size = logical_size;
        self.scale = scale;
        self.context.ui.set_scale(scale);
        Ok(())
    }

    /// Complete the pending paste. Portico checks the original editor on the next frame.
    pub fn paste(&mut self, text: &str) {
        self.context.ui.paste(text);
    }

    pub(super) fn receive_wallpaper(
        &mut self,
        device: &optics_gfx::Device,
        host: &mut SettingsHost,
    ) -> bool {
        self.panels.receive_wallpaper(device, host)
    }

    pub(super) fn caret_live(&self) -> bool {
        self.context.ui.caret_clock_live()
    }

    pub(super) fn render_if_needed(
        &mut self,
        device: &optics_gfx::Device,
        host: &mut SettingsHost,
        i18n: &Localizer,
        input: &mut Input,
        force: bool,
        trace: &mut super::frame::Trace,
        before_present: impl FnOnce(),
    ) -> Result<FrameOutcome, RenderError> {
        let design = *host.design();
        if self.design != Some(design) {
            self.context.ui.set_theme(themes::application_base(&design));
            self.design = Some(design);
        }
        self.context.ui.set_text_scale(host.text_scale());
        tessera_design::interaction::configure_motion(&mut self.context.ui, host.reduced_motion());

        let size = (self.logical_size.0 as f32, self.logical_size.1 as f32);
        // The device is a separate canvas pass, outside Portico's damage tree.
        let gesture =
            host.illustration.is_some() && !host.overlay_open && self.preview.route_scroll(input);
        let gesture = gesture || self.panels.route_zones(host, input);
        // Draft edits and navigation can change the preview during layout.
        // Finish this frame with the original canvas and schedule the new
        // palette even when the pointer stops moving or motion is reduced.
        let background = host.background();
        self.context.ui.frame(input, |f| host.render(f, size, i18n));
        let preview_changed = host.redraw || *host.design() != design;

        trace.built = trace.mark();
        if !force
            && !preview_changed
            && !self.preview.dragging()
            && !self.panels.zones_dragging()
            && !gesture
            && self.context.ui.stats().damage_rects == 0
        {
            return Ok(FrameOutcome {
                animating: false,
                cursor: self.cursor(input),
            });
        }

        // Only request a compositor callback for a frame we will commit.
        before_present();
        let (surface, canvas) = self.target.parts();
        let mut frame = surface.begin_frame()?;
        trace.acquired = trace.mark();
        self.panels
            .prepare_wallpaper_frame(device, canvas, &mut frame, surface.format(), host);
        let session = canvas.begin_session(
            &mut frame,
            optics_gfx::CanvasPassOptions {
                clear: Some(background.with_alpha(255).raw()),
                ..Default::default()
            },
        )?;
        let snapshot = self.context.ui.snapshot()?;
        // SAFETY: the canvas session is live until `end` below.
        unsafe {
            snapshot.submit(
                session
                    .as_raw()
                    .cast::<portico_ui::sys::optics_gfx_canvas>(),
            )?;
        }
        let animating = self
            .preview
            .render(
                &mut self.context.ui,
                &snapshot,
                host,
                input,
                &session,
                self.scale,
            )
            .unwrap_or_else(|error| {
                // A scratch path failure must not close the Settings window.
                log::warn!("settings: device illustration unavailable: {error}");
                false
            });
        let panel_active = self.panels.paint(
            &mut self.context.ui,
            &snapshot,
            host,
            input,
            &session,
            self.scale,
        );
        session.end()?;
        trace.recorded = trace.mark();
        let submitted = frame.submit()?;
        trace.submitted = trace.mark();
        submitted.present()?;
        self.context.ui.activate(&snapshot)?;
        Ok(FrameOutcome {
            animating: preview_changed
                || animating
                || panel_active
                || self.context.ui.anim_pending(),
            cursor: self.cursor(input),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Input, Localizer, SettingsHost, Ui};
    use tessera_desktop::settings::SettingsSnapshot;

    #[test]
    fn optics_retains_clipboard_callbacks_until_context_release() {
        use super::{Context, clipboard};
        let wake = tessera_wl_client::WakeSignal::new().unwrap();
        let (tx, rx) = tessera_wl_client::wake_channel(wake);
        let host = clipboard::Host::new(tx);
        let weak = std::rc::Rc::downgrade(&host);
        let mut context = Context::new(None, 1.25, &host).unwrap();
        drop(host);
        context.ui.request_paste();
        assert_eq!(rx.try_recv().unwrap(), clipboard::HostEvent::Paste(1));
        context.ui.paste("");
        context.ui.copy("你好");
        assert_eq!(
            rx.try_recv().unwrap(),
            clipboard::HostEvent::Copy("你好".into())
        );
        drop(context);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn motion_over_an_unchanged_page_can_skip_presentation_then_resume() {
        let mut host = SettingsHost::new(Some("display"));
        host.apply_snapshot(SettingsSnapshot::default());
        let mut ui = Ui::headless().unwrap();
        let i18n = Localizer::new("en");
        let size = (960., 680.);
        let mut skipped = 0;
        for step in 0..40 {
            let mut input = Input::new(size, 0.016);
            input.set_cursor(350. + step as f32, 28.);
            ui.frame(&input, |f| host.render(f, size, &i18n));
            if ui.stats().damage_rects > 0 {
                let snapshot = ui.snapshot().unwrap();
                ui.activate(&snapshot).unwrap();
            } else {
                skipped += 1;
            }
        }
        assert!(skipped > 0);
        assert!(host.navigate("input"));
        ui.frame(&Input::new(size, 0.016), |f| host.render(f, size, &i18n));
        assert!(ui.stats().damage_rects > 0);
    }

    #[test]
    fn scrolling_a_settled_page_requires_a_new_frame() {
        let mut host = SettingsHost::new(Some("about"));
        let mut ui = Ui::headless().unwrap();
        let i18n = Localizer::new("en");
        let size = (540., 400.);
        let mut input = Input::new(size, 0.016);
        input.set_cursor(200., 200.);
        for _ in 0..40 {
            ui.frame(&input, |f| host.render(f, size, &i18n));
            if ui.stats().damage_rects == 0 {
                break;
            }
            let snapshot = ui.snapshot().unwrap();
            ui.activate(&snapshot).unwrap();
        }
        assert!(ui.stats().damage_rects == 0);
        input.set_scroll_pixels(0., -60.);
        ui.frame(&input, |f| host.render(f, size, &i18n));
        assert!(ui.stats().damage_rects > 0);
    }

    #[test]
    fn search_caret_can_blink_across_skipped_frames() {
        let mut host = SettingsHost::new(Some("display"));
        let mut ui = Ui::headless().unwrap();
        let i18n = Localizer::new("en");
        let size = (960., 680.);
        let input = Input::new(size, 0.1);
        host.focus_search();
        let mut flips = 0;
        let mut skipped = 0;
        for _ in 0..30 {
            ui.frame(&input, |f| host.render(f, size, &i18n));
            if ui.stats().damage_rects > 0 {
                flips += usize::from(ui.caret_flip_pending());
                let snapshot = ui.snapshot().unwrap();
                ui.activate(&snapshot).unwrap();
            } else {
                skipped += 1;
            }
        }
        assert!(ui.caret_clock_live());
        assert!(
            flips >= 2 && skipped > 0,
            "flips={flips}, skipped={skipped}"
        );
    }
}
