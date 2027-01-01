//! Vector rendering shared by desktop composition and the Ink preview.
use super::{Ink, InkTool};

impl Ink {
    /// Draw paths below the shell's text and toolbar in an active canvas pass.
    /// The caller supplies a physical-pixel canvas and its logical scale.
    pub fn draw_strokes(&self, canvas: &optics_gfx::CanvasCommands<'_>, scale: f32) {
        let Some(longest) = self.visible_strokes().map(|s| s.points.len()).max() else {
            return;
        };
        // Optics doubles path capacity in a bump arena. During growth all
        // previous buffers remain live, requiring up to four 32-byte slots
        // per point. The minimum covers the first block and path header.
        let capacity = longest.saturating_mul(4 * 32).max(4096);
        let Ok(mut arena) = optics_gfx::Arena::with_capacity(capacity) else {
            return;
        };
        canvas.save();
        if scale != 1.0 {
            canvas.scale(scale, scale);
        }
        for stroke in self.visible_strokes() {
            // The canvas consumes each path synchronously. Short strokes
            // must not exhaust the scratch space needed for later paths.
            arena.reset();
            let color = optics_gfx::rgba(
                stroke.color[0],
                stroke.color[1],
                stroke.color[2],
                stroke.color[3],
            );
            let brush = optics_gfx::Brush::solid(color);
            let style = optics_gfx::StrokeStyle {
                width: stroke.width,
                cap: optics_gfx::LineCap::Round,
                join: optics_gfx::LineJoin::Round,
                ..Default::default()
            };
            match stroke.tool {
                InkTool::Pen | InkTool::Highlighter => {
                    let Ok(path) = optics_gfx::Path::new(&arena) else {
                        continue;
                    };
                    let pts = &stroke.points;
                    path.move_to(pts[0].0, pts[0].1);
                    if pts.len() == 1 {
                        path.line_to(pts[0].0 + 0.1, pts[0].1 + 0.1);
                    } else if pts.len() == 2 {
                        path.line_to(pts[1].0, pts[1].1);
                    } else {
                        for i in 1..(pts.len() - 1) {
                            let mid_x = (pts[i].0 + pts[i + 1].0) * 0.5;
                            let mid_y = (pts[i].1 + pts[i + 1].1) * 0.5;
                            path.quad_to(pts[i].0, pts[i].1, mid_x, mid_y);
                        }
                        let last = pts[pts.len() - 1];
                        path.line_to(last.0, last.1);
                    }
                    canvas.stroke_path(&path, style, &brush);
                }
                InkTool::Arrow => {
                    let (x0, y0) = stroke.points[0];
                    let (x1, y1) = stroke.points[1];
                    let Ok(path) = optics_gfx::Path::new(&arena) else {
                        continue;
                    };
                    path.move_to(x0, y0);
                    path.line_to(x1, y1);
                    let dx = x1 - x0;
                    let dy = y1 - y0;
                    let len = (dx * dx + dy * dy).sqrt();
                    if len > 4.0 {
                        let head = (len * 0.25).clamp(10.0, 22.0);
                        let ux = dx / len;
                        let uy = dy / len;
                        let px = -uy;
                        let py = ux;
                        let back_x = x1 - ux * head;
                        let back_y = y1 - uy * head;
                        let wing = head * 0.55;
                        path.move_to(back_x + px * wing, back_y + py * wing);
                        path.line_to(x1, y1);
                        path.line_to(back_x - px * wing, back_y - py * wing);
                    }
                    canvas.stroke_path(&path, style, &brush);
                }
                InkTool::Rect => {
                    let (x0, y0) = stroke.points[0];
                    let (x1, y1) = stroke.points[1];
                    let rx = x0.min(x1);
                    let ry = y0.min(y1);
                    let rw = (x1 - x0).abs();
                    let rh = (y1 - y0).abs();
                    canvas.stroke_rrect(rx, ry, rw, rh, 6.0, 1.0, color, stroke.width);
                }
                InkTool::Text => {}
            }
        }
        canvas.restore();
    }
}
