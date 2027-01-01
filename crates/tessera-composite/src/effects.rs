//! Deferred effect outputs and the boundary that makes them sampleable.
//!
//! Optics applies a reusable effect (`optics_gfx::BlurFilter` and the
//! `tessera-material` surfaces) by *registering* a pass (Optics ADR-0147): the
//! output handle is valid the moment `apply` returns, but its pixels are not
//! written until something requires them. Two consequences reach this
//! workspace and they point in opposite directions:
//!
//! - Asking for an effect that nothing samples now costs nothing. The pass is
//!   pruned at submit and never touches the GPU.
//! - Sampling the output from inside a canvas pass is a contract violation and
//!   is *rejected*, because a render pass cannot contain the compute that would
//!   have to run first. Drawing a deferred output without materializing it
//!   fails the pass instead of compositing last frame's pixels or a blank
//!   image.
//!
//! The boundary rule is therefore stated once, here: a consumer that composites
//! an effect output through a canvas pass calls `BlurredImage::materialize` or
//! `ShadowedImage::materialize` on the recording frame at the pass boundary
//! where it applied the filter, which requires the producer and executes it
//! immediately. Passes are executed at a boundary and only at a boundary, so
//! this call is legal exactly where `apply` was.

/// Per-frame accounting of the deferred pass plan, or `None` when the frame
/// cannot report it.
///
/// `pruned` counts the passes nothing required: work an unconditional `apply`
/// asked for and no consumer sampled. Tessera's consumers still materialize
/// everything they composite, so a non-zero `pruned` normally means a filter
/// was driven for an output that never reached the screen, and `fallbacks`
/// means the plan was full and recorded eagerly instead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanCounters {
    pub registered: u32,
    pub executed: u32,
    pub pruned: u32,
    pub fallbacks: u32,
}

/// Read the frame's deferred-pass counters. Cheap (no GPU work, no allocation).
pub fn plan_counters(frame: &optics_gfx::Frame<'_>) -> Option<PlanCounters> {
    let mut raw = optics_gfx::sys::optics_gfx_frame_plan_counters::default();
    // SAFETY: `raw` is a fully initialized counter block; the frame is live.
    let rc = unsafe { optics_gfx::sys::optics_gfx_frame_plan_stats(frame.as_raw(), &mut raw) };
    (rc == optics_gfx::sys::optics_gfx_result::OPTICS_GFX_OK).then_some(PlanCounters {
        registered: raw.registered,
        executed: raw.executed,
        pruned: raw.pruned,
        fallbacks: raw.fallbacks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (64, 48);

    /// Fill `target` through a canvas pass, so the blur has real input.
    fn paint(
        canvas: &mut optics_gfx::Canvas,
        frame: &mut optics_gfx::Frame<'_>,
        target: &mut optics_gfx::Image,
        color: u32,
    ) {
        let session = canvas
            .begin_session(
                optics_gfx::ImageTarget {
                    frame,
                    image: target,
                },
                optics_gfx::CanvasPassOptions {
                    clear: Some(color),
                    ..Default::default()
                },
            )
            .unwrap();
        session.end().unwrap();
    }

    /// The counters report this frame's plan, not a running total.
    #[test]
    fn plan_counters_are_per_frame() {
        let Ok(device) = optics_gfx::Device::new(true, &[], &[], 0) else {
            return;
        };
        let surface = optics_gfx::Surface::offscreen(&device, SIZE.0, SIZE.1).unwrap();
        let frame = surface.begin_frame().unwrap();
        assert_eq!(plan_counters(&frame), Some(PlanCounters::default()));
    }

    /// ADR-0147's rejection: a canvas pass may not sample an effect output whose
    /// pass has not run. The draw is refused and the refusal names the remedy —
    /// so a consumer that skipped materialization sees a missing layer plus a
    /// diagnostic, never a blank or last-frame image composited as if it were
    /// this frame's.
    #[test]
    fn deferred_output_is_rejected_until_materialized() {
        let Ok(device) = optics_gfx::Device::new(true, &[], &[], 0) else {
            return;
        };
        let surface = optics_gfx::Surface::offscreen(&device, SIZE.0, SIZE.1).unwrap();
        let mut canvas = optics_gfx::Canvas::new(&surface).unwrap();
        let mut input =
            optics_gfx::Image::render_target(&device, SIZE.0, SIZE.1, surface.format()).unwrap();
        let mut blur = optics_gfx::BlurFilter::new(&device).unwrap();

        let mut frame = surface.begin_frame().unwrap();
        paint(
            &mut canvas,
            &mut frame,
            &mut input,
            optics_gfx::rgba(90, 140, 200, 255),
        );
        let blurred = blur.apply(&frame, &input, 2.0).unwrap();

        let session = canvas
            .begin_session(
                &mut frame,
                optics_gfx::CanvasPassOptions {
                    clear: Some(optics_gfx::rgba(0, 0, 0, 255)),
                    ..Default::default()
                },
            )
            .unwrap();
        blurred.draw(&session, 0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32);
        // The sample is refused at the draw, which records the diagnostic on
        // the thread-local slot and surfaces that sticky refusal from
        // `session.end()`; the pass still closes cleanly without corrupting
        // the command stream and the refused draw contributes no pixels.
        let err = session.end().unwrap_err();
        assert_eq!(
            err.0,
            optics_gfx::sys::optics_gfx_result::OPTICS_GFX_ERROR_INVALID_STATE
        );
        let info = optics_gfx::ErrorInfo::last_if_code(
            optics_gfx::sys::optics_gfx_result::OPTICS_GFX_ERROR_INVALID_STATE,
        )
        .expect("the refusal must be observable");
        let message = info.message.unwrap_or_default();
        assert!(
            message.contains("materialize"),
            "the diagnostic must name the remedy, not just the violation: {message}"
        );
        frame.submit().unwrap().present().unwrap();

        let mut pixels = vec![
            0u8;
            optics_gfx::ReadbackRegion::full(SIZE.0, SIZE.1)
                .byte_len()
                .unwrap()
        ];
        surface.read_pixels(&mut pixels).unwrap();
        // The refused draw contributed nothing: every pixel is the pass clear.
        // The output transform dithers ±1 LSB (Optics ADR-0069), so "black"
        // means within one quantum, not bit-identical.
        assert!(
            pixels
                .chunks_exact(4)
                .all(|pixel| pixel[..3].iter().all(|channel| *channel <= 1)),
            "an un-materialized output must contribute no pixels"
        );
    }

    /// The same draw succeeds after [`optics_gfx::BlurredImage::materialize`],
    /// which executes the producer at the boundary that had to precede the
    /// sample.
    #[test]
    fn materialized_output_composites() {
        let Ok(device) = optics_gfx::Device::new(true, &[], &[], 0) else {
            return;
        };
        let surface = optics_gfx::Surface::offscreen(&device, SIZE.0, SIZE.1).unwrap();
        let mut canvas = optics_gfx::Canvas::new(&surface).unwrap();
        let mut input =
            optics_gfx::Image::render_target(&device, SIZE.0, SIZE.1, surface.format()).unwrap();
        let mut blur = optics_gfx::BlurFilter::new(&device).unwrap();

        let mut frame = surface.begin_frame().unwrap();
        paint(
            &mut canvas,
            &mut frame,
            &mut input,
            optics_gfx::rgba(220, 60, 30, 255),
        );
        let blurred = blur.apply(&frame, &input, 2.0).unwrap();
        blurred.materialize(&mut frame).unwrap();

        let session = canvas
            .begin_session(
                &mut frame,
                optics_gfx::CanvasPassOptions {
                    clear: Some(optics_gfx::rgba(0, 0, 0, 255)),
                    ..Default::default()
                },
            )
            .unwrap();
        blurred.draw(&session, 0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32);
        session.end().unwrap();
        frame.submit().unwrap().present().unwrap();

        let mut pixels = vec![
            0u8;
            optics_gfx::ReadbackRegion::full(SIZE.0, SIZE.1)
                .byte_len()
                .unwrap()
        ];
        surface.read_pixels(&mut pixels).unwrap();
        assert!(
            pixels
                .chunks_exact(4)
                .any(|pixel| pixel[0] > 20 || pixel[1] > 20 || pixel[2] > 20),
            "a materialized blur must reach the output"
        );
    }

    /// An effect nothing samples costs nothing: the pass is registered and then
    /// pruned at submit, and the counters are what make that observable rather
    /// than assumed.
    #[test]
    fn unsampled_effect_pass_is_pruned() {
        let Ok(device) = optics_gfx::Device::new(true, &[], &[], 0) else {
            return;
        };
        let surface = optics_gfx::Surface::offscreen(&device, SIZE.0, SIZE.1).unwrap();
        let mut canvas = optics_gfx::Canvas::new(&surface).unwrap();
        let mut input =
            optics_gfx::Image::render_target(&device, SIZE.0, SIZE.1, surface.format()).unwrap();
        let mut blur = optics_gfx::BlurFilter::new(&device).unwrap();

        let mut frame = surface.begin_frame().unwrap();
        paint(
            &mut canvas,
            &mut frame,
            &mut input,
            optics_gfx::rgba(10, 20, 30, 255),
        );
        let _unused = blur.apply(&frame, &input, 2.0).unwrap();

        let counters = plan_counters(&frame).expect("a recording frame reports its plan");
        assert_eq!(counters.executed, 0, "nothing required the blur");
        assert_eq!(counters.pruned, counters.registered);
        assert!(counters.registered >= 1);
        assert_eq!(counters.fallbacks, 0);
    }
}
