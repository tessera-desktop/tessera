//! A small chart to annotate. All feedback on top of the chart uses real Ink
//! marks, so clearing the canvas leaves the original window visible.

use optics_gfx::{
    Arena, Brush, CanvasCommands, FillRule, GradientStop, LineCap, Path, StrokeStyle,
};
use tessera_desktop::ink::{InkColor, InkMark};
use tessera_primitives::Point;

struct Plot {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

const HEADER: f32 = 36.;
const PAD: f32 = 20.;

impl Plot {
    fn layout((width, height): (f32, f32)) -> Option<Self> {
        // Reserve space for the toolbar even when the sample is pinned.
        let available = height - if width < 512. { 120. } else { 100. };
        if width < 180. || available < 138. {
            return None;
        }
        let w = (width * 0.86).min(900.) - PAD * 2.;
        let h = (available * 0.90).min(500.) - HEADER - PAD * 2.;
        Some(Self {
            x: (width - w) * 0.5,
            y: (available - h + HEADER) * 0.5,
            w,
            h,
        })
    }

    fn point(&self, x: f32, y: f32) -> Point {
        Point {
            x: (self.x + self.w * x).round() as i32,
            y: (self.y + self.h * y).round() as i32,
        }
    }
}

pub(super) fn marks(display: (f32, f32)) -> Vec<InkMark> {
    let Some(plot) = Plot::layout(display) else {
        return vec![];
    };
    let p = |x, y| plot.point(x, y);
    // A text mark has a fixed size, even when the chart shrinks.
    let mut label = p(0.60, 0.15);
    label.y = label.y.min(p(0., 0.49).y - 23);
    let (cx, cy) = if plot.w < 300. && plot.h < 240. {
        (0.80, 0.70)
    } else {
        (0.32, 0.39)
    };
    vec![
        InkMark::Highlighter {
            points: vec![p(0.25, 0.5), p(0.33, 0.53), p(0.41, 0.49)],
            color: InkColor::Amber,
        },
        InkMark::Rect {
            points: [p(0.45, 0.60), p(0.56, 0.82)],
            color: InkColor::Red,
        },
        InkMark::Pen {
            points: vec![
                p(cx - 0.03, cy - 0.06),
                p(cx - 0.01, cy - 0.03),
                p(cx, cy),
                p(cx + 0.02, cy - 0.09),
                p(cx + 0.05, cy - 0.15),
            ],
            color: InkColor::Mint,
        },
        InkMark::Arrow {
            points: [
                Point {
                    x: p(0.62, 0.).x,
                    y: label.y,
                },
                p(0.81, 0.12),
            ],
            color: InkColor::Red,
        },
        InkMark::Text {
            at: Point {
                x: label.x - 68,
                y: label.y - 18,
            },
            color: InkColor::White,
            text: "Peak".into(),
        },
    ]
}

pub(super) fn draw(canvas: &CanvasCommands<'_>, display: (f32, f32), dark: bool) {
    let Some(Plot { x, y, w, h }) = Plot::layout(display) else {
        return;
    };
    let (surface, grid, line) = if dark {
        (0xff202734, 0xff333d50, 0xff80aaff)
    } else {
        (0xfffbfcff, 0xffe1e6ee, 0xff3c68d6)
    };
    let (left, top) = (x - PAD, y - PAD - HEADER);
    let (width, height) = (w + 2. * PAD, h + 2. * PAD + HEADER);
    canvas.draw_rrect_shadow(
        left, top, width, height, 16., 1., 0., 8., 32., 0., 0x29091a34,
    );
    canvas.fill_rrect(left, top, width, height, 16., 1., surface);
    canvas.stroke_rrect(left, top, width, height, 16., 1., grid, 1.);
    canvas.fill_rect(left, top + HEADER, width, 1., grid);
    for (i, color) in [0xffff706f, 0xffffbe57, 0xff56cf95].into_iter().enumerate() {
        let dx = i as f32 * 15.;
        canvas.fill_rrect(left + 15. + dx, top + 13., 10., 10., 5., 0., color);
        canvas.fill_rrect(
            left + width - 18. - dx * 0.5,
            top + 16.,
            4.,
            4.,
            2.,
            0.,
            0xff8492a9,
        );
    }
    for i in 0..=4 {
        canvas.fill_rect(x, y + h * i as f32 / 4., w, 1., grid);
    }

    let Ok(arena) = Arena::with_capacity(4096) else {
        return;
    };
    let Ok(path) = Path::new(&arena) else { return };
    let samples = [
        0.83, 0.70, 0.76, 0.50, 0.53, 0.49, 0.72, 0.57, 0.35, 0.38, 0.12, 0.28, 0.22,
    ];
    let step = w / (samples.len() - 1) as f32;
    path.move_to(x, y + h * samples[0]);
    for (i, pair) in samples.windows(2).enumerate() {
        let end = x + (i + 1) as f32 * step;
        let mid = end - step * 0.5;
        path.cubic_to(
            mid,
            y + h * pair[0],
            mid,
            y + h * pair[1],
            end,
            y + h * pair[1],
        );
    }
    let stroke = StrokeStyle {
        width: 2.5,
        cap: LineCap::Round,
        ..Default::default()
    };
    canvas.stroke_path(&path, stroke, &Brush::solid(line));
    path.line_to(x + w, y + h).line_to(x, y + h).close();
    let fill = Brush::linear_gradient(
        (x, y),
        (x, y + h),
        &[
            GradientStop::new(0., 0x605988ff),
            GradientStop::new(1., 0x045988ff),
        ],
    );
    canvas.fill_path(&path, FillRule::NonZero, &fill);
    for (i, sample) in samples.into_iter().enumerate() {
        let (cx, cy) = (x + step * i as f32, y + sample * h);
        canvas.fill_rrect(cx - 4., cy - 4., 8., 8., 4., 0., line);
        canvas.fill_rrect(cx - 2., cy - 2., 4., 4., 2., 0., surface);
    }
}

#[test]
fn sample_fits_the_stage_at_compact_and_regular_sizes() {
    for (w, h) in [(180, 258), (320, 480), (512, 238), (960, 640), (1920, 1080)] {
        let marks = marks((w as f32, h as f32));
        assert_eq!(marks.len(), 5);
        let bounds = tessera_primitives::Rect::new(0, 0, w, h);
        assert!(tessera_desktop::ink::validate_marks(&marks, bounds).is_ok());
    }
    assert!(marks((120., 72.)).is_empty());
}
