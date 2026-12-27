//! The shell's own Vulkan device and the panel's swapchain.
//!
//! The panel surface is created when a component draws and destroyed when
//! none does, so an idle shell holds no swapchain and the compositor sees an
//! unmapped surface (ADR-0297).

use std::rc::Rc;

use tessera_wl_client::gpu::{Gpu, Swapchain};
use wayland_client::protocol::wl_surface::WlSurface;

#[derive(Debug)]
pub enum RenderError {
    Presentation(tessera_wl_client::gpu::Error),
    Gfx(optics_gfx::Error),
    Shell(Box<tessera_shell::ShellError>),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Presentation(err) => write!(f, "{err}"),
            Self::Gfx(error) => write!(f, "{error}"),
            Self::Shell(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<tessera_wl_client::gpu::Error> for RenderError {
    fn from(err: tessera_wl_client::gpu::Error) -> Self {
        Self::Presentation(err)
    }
}

impl From<optics_gfx::Error> for RenderError {
    fn from(error: optics_gfx::Error) -> Self {
        Self::Gfx(error)
    }
}

impl From<tessera_shell::ShellError> for RenderError {
    fn from(error: tessera_shell::ShellError) -> Self {
        Self::Shell(Box::new(error))
    }
}

impl PanelSurface {
    pub fn new(
        gpu: &Rc<Gpu>,
        wl_surface: &WlSurface,
        physical: (u32, u32),
    ) -> Result<PanelSurface, RenderError> {
        let target = gpu.swapchain(wl_surface, physical)?;
        Ok(PanelSurface {
            target,
            presented_geometry: None,
        })
    }
}

/// The panel's swapchain while the shell has something to draw.
pub struct PanelSurface {
    target: Swapchain,
    presented_geometry: Option<PanelGeometry>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct PanelGeometry {
    pub output: tessera_primitives::Rect,
    pub buffer: tessera_primitives::Rect,
    pub paint: Option<tessera_primitives::Rect>,
    pub scale: f32,
}

impl PanelGeometry {
    pub fn new(
        logical: (u32, u32),
        scale: f32,
        paint: Option<tessera_primitives::Rect>,
        crop: bool,
    ) -> Self {
        use tessera_primitives::Rect;
        let output = Rect::new(0, 0, logical.0 as i32, logical.1 as i32);
        let buffer = paint
            .filter(|_| crop)
            .and_then(|r| r.intersect(output))
            .map_or(output, |r| {
                // Integral physical origins at every Wayland fractional scale (n/120).
                // Reuse the same swapchain as animations move inside these tiles.
                const TILE: i32 = 120;
                let x = r.origin.x / TILE * TILE;
                let y = r.origin.y / TILE * TILE;
                let round_up = |v: i32| v.saturating_add(TILE - 1) / TILE * TILE;
                Rect::new(
                    x,
                    y,
                    round_up(r.origin.x + r.size.w).min(output.size.w) - x,
                    round_up(r.origin.y + r.size.h).min(output.size.h) - y,
                )
            });
        Self {
            output,
            buffer,
            paint,
            scale,
        }
    }

    fn damage(self, rects: Option<Vec<tessera_primitives::Rect>>) -> optics_gfx::Damage {
        let translated = rects.map(|rects| {
            rects
                .into_iter()
                .filter_map(|r| {
                    let mut r = r.intersect(self.buffer)?;
                    r.origin.x -= self.buffer.origin.x;
                    r.origin.y -= self.buffer.origin.y;
                    Some(r)
                })
                .collect()
        });
        panel_damage(translated, self.scale)
    }
}

impl PanelSurface {
    pub fn resize(&mut self, physical: (u32, u32)) -> Result<(), RenderError> {
        if self.target.resize(physical)? {
            self.presented_geometry = None;
        }
        Ok(())
    }

    /// Draw the chrome scene `shell` built this frame onto a transparent
    /// frame and present it.
    pub fn render(
        &mut self,
        shell: &mut tessera_shell::Shell,
        geometry: PanelGeometry,
        damage: Option<Vec<tessera_primitives::Rect>>,
        stage_role_state: impl FnOnce(bool),
    ) -> Result<bool, RenderError> {
        let geometry_changed = self.presented_geometry != Some(geometry);
        if geometry_changed {
            log::trace!(target: "tessera::shell_frame",
                "kind=state stage=panel_geometry output={:?} buffer={:?} physical={:?} scale={} paint_bounds={:?}",
                geometry.output, geometry.buffer, self.target.size(), geometry.scale, geometry.paint);
        }
        let damage = if geometry_changed {
            geometry.damage(geometry.paint.map(|rect| vec![rect]))
        } else {
            geometry.damage(damage)
        };
        if damage == optics_gfx::Damage::None {
            shell.activate_scene()?;
            stage_role_state(false);
            return Ok(false);
        }
        let (surface, canvas) = self.target.parts();
        let mut frame = surface.begin_frame_with_damage(&damage)?;
        let repaint = match frame.repaint_scope()? {
            optics_gfx::Damage::None => None,
            optics_gfx::Damage::Area(rects) => Some(rects),
            // A fresh slot has undefined pixels. The compositor clips to the
            // same committed footprint. An expansion dirties the new bounds.
            optics_gfx::Damage::Full => {
                Some(match geometry.damage(geometry.paint.map(|r| vec![r])) {
                    optics_gfx::Damage::Area(areas) => areas,
                    _ => Vec::new(),
                })
            }
        };
        if let Some(damage) = repaint {
            let session = canvas.begin_session(
                &mut frame,
                optics_gfx::CanvasPassOptions {
                    clear: Some(optics_gfx::rgba(0, 0, 0, 0)),
                    damage,
                },
            )?;
            // SAFETY: the canvas session is open until `end` and owns its target.
            unsafe {
                shell.submit_at(
                    session.as_raw().cast(),
                    (
                        geometry.buffer.origin.x as f32 * geometry.scale,
                        geometry.buffer.origin.y as f32 * geometry.scale,
                    ),
                )
            }?;
            crate::pace::measure("panel_canvas_end", || session.end())?;
        } else {
            shell.activate_scene()?;
        }
        let submitted = crate::pace::measure("panel_submit", || frame.submit())?;
        stage_role_state(geometry_changed);
        crate::pace::measure("panel_present", || submitted.present())?;
        self.presented_geometry = Some(geometry);
        Ok(true)
    }
}

fn panel_damage(logical: Option<Vec<tessera_primitives::Rect>>, scale: f32) -> optics_gfx::Damage {
    let Some(logical) = logical else {
        return optics_gfx::Damage::Full;
    };
    if logical.is_empty() {
        return optics_gfx::Damage::None;
    }
    optics_gfx::Damage::Area(
        logical
            .into_iter()
            .map(|rect| {
                let x0 = (rect.origin.x as f32 * scale).floor();
                let y0 = (rect.origin.y as f32 * scale).floor();
                let x1 = (rect.origin.x.saturating_add(rect.size.w) as f32 * scale).ceil();
                let y1 = (rect.origin.y.saturating_add(rect.size.h) as f32 * scale).ceil();
                optics_gfx::CanvasRenderArea {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                }
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::panel_damage;

    #[test]
    fn panel_damage_rounds_both_edges_at_fractional_scale() {
        let rect = tessera_primitives::Rect::new(1, 3, 2, 3);
        let optics_gfx::Damage::Area(areas) = panel_damage(Some(vec![rect]), 1.25) else {
            panic!("expected regional damage");
        };
        assert_eq!(areas.len(), 1);
        let area = areas[0];
        assert_eq!(
            (area.x, area.y, area.width, area.height),
            (1.0, 3.0, 3.0, 5.0)
        );
        assert!(matches!(panel_damage(None, 1.25), optics_gfx::Damage::Full));
        assert_eq!(
            panel_damage(Some(Vec::new()), 1.25),
            optics_gfx::Damage::None
        );
    }
}
