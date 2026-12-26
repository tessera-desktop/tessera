//! [INV-ARCH-192, INV-ARCH-193] Observe the nested desktop from its parent.
use super::{
    AutomationBackend, DesktopDriver, DriverConfig, Duration, InteractiveWaylandApp,
    place_vista_clients, rgb_near,
};
use tessera_primitives::input::{ButtonState, SyntheticInputAction};
use tessera_protocol::OutputFlipSample;
use tessera_telemetry::{DiagnosticProfile, EventKind, FlightEvent, FramePathCode};

#[test]
fn nested_reel_exit_presents_a_clean_desktop_before_client_updates() {
    verify_reel_exit(AutomationBackend::Headless, "1600x1000@60");
}

#[test]
fn nested_reel_exit_at_double_scale() {
    verify_reel_exit(AutomationBackend::Headless, "2560x1440@60@2.0");
}

#[test]
#[ignore = "requires an active local text VT and a single DRM connector"]
fn drm_reel_exit_reaches_a_fresh_host_flip() {
    assert_eq!(
        std::env::var("TESSERA_AUTOMATION_BACKEND").as_deref(),
        Ok("drm")
    );
    verify_reel_exit(AutomationBackend::Drm, "");
}

// Both timestamps use CLOCK_MONOTONIC. Reject an older commit that
// happened to finish after the observation, and drivers without timing.
fn committed_after(flip: &OutputFlipSample, connector: &str, observed_us: u64) -> bool {
    flip.connector == connector
        && flip
            .flip_mono_us
            .zip(flip.commit_to_flip_us)
            .and_then(|(time, elapsed)| time.checked_sub(elapsed))
            .is_some_and(|commit| commit > observed_us)
}

#[test]
fn reel_flip_evidence_requires_a_fresh_commit_on_the_tested_connector() {
    let mut sample = OutputFlipSample {
        connector: "eDP-1".into(),
        crtc: 1,
        sequence: 10,
        flip_mono_us: Some(120),
        commit_to_flip_us: Some(10),
        interval_us: None,
        last_vblank_gap: None,
        commit_to_flip: Default::default(),
        intervals: Default::default(),
    };
    assert!(committed_after(&sample, "eDP-1", 100));
    assert!(!committed_after(&sample, "DP-2", 100));
    assert!(!committed_after(&sample, "eDP-1", 115));
    sample.commit_to_flip_us = None;
    assert!(!committed_after(&sample, "eDP-1", 100));
    sample.commit_to_flip_us = Some(10);
    sample.flip_mono_us = None;
    assert!(!committed_after(&sample, "eDP-1", 100));
}

fn verify_reel_exit(backend: AutomationBackend, output_spec: &str) {
    // The parent sends real wl_keyboard events. Direct IPC input in the
    // child intentionally bypasses compositor shortcuts. Observe only the
    // parent's pixels so a child screenshot cannot repair a stale image.
    let mut host = DesktopDriver::spawn(DriverConfig {
        backend,
        output_spec: output_spec.into(),
        ..DriverConfig::default()
    })
    .unwrap();
    if backend == AutomationBackend::Drm {
        assert_eq!(
            host.outputs().unwrap().len(),
            1,
            "isolate the tested output"
        );
        assert_eq!(
            host.primary_connector(),
            std::env::var("TESSERA_PROFILE_CONNECTOR").unwrap()
        );
        assert_eq!(host.primary_scale(), 2.0);
    }
    let mut desktop = host.spawn_nested().unwrap();
    let timeout = Duration::from_secs(6);
    let outer = host
        .wait_for_window(timeout, |w| {
            w.app_id.as_deref() == Some("tessera") && w.state.activated && w.transition.is_none()
        })
        .unwrap();
    let _clients: Vec<_> = (0..2)
        .map(|_| InteractiveWaylandApp::spawn(desktop.runtime_dir(), desktop.wayland_display()))
        .collect();
    place_vista_clients(
        &mut desktop,
        &[(32, 48), (400, 48)],
        "org.tessera.AutomationApp",
        timeout,
    );
    let (initial_id, initial, other) = desktop
        .wait_for(timeout, "both clients settled", |d| {
            let windows = d.windows()?;
            if windows.iter().any(|w| w.transition.is_some()) {
                return Ok(None);
            }
            Ok(windows
                .iter()
                .find(|w| w.state.activated)
                .zip(windows.iter().find(|w| !w.state.activated))
                .map(|(focused, other)| (focused.id, focused.position, other.position)))
        })
        .unwrap();
    let output = desktop.outputs().unwrap().remove(0);
    let logical = output.geometry.logical_size();
    let sample =
        |d: &mut DesktopDriver, img: &tessera_image::RgbaImage, pos: tessera_primitives::Point| {
            let x = outer.position.x + (pos.x + 128) * outer.size.w / logical.w;
            let y = outer.position.y + (pos.y + 96) * outer.size.h / logical.h;
            d.sample_logical_pixel(img, x, y)
        };
    // Even a flat color can differ by one channel value across the
    // output. Compare each location against its own pre-switch value.
    let (baseline, other_baseline) = host
        .wait_for(timeout, "settled client", |d| {
            let img = d.capture_output_image()?;
            let pixel = sample(d, &img, initial);
            let second = sample(d, &img, other);
            Ok(
                (rgb_near(pixel, [30, 120, 220], 2) && rgb_near(second, [30, 120, 220], 2))
                    .then_some((pixel, second)),
            )
        })
        .unwrap();
    let mut recorder = tessera_ipc::Client::connect_scoped_with_timeout(
        desktop.ipc_socket(),
        tessera_protocol::ConnectionCapabilities::QUERY,
        tessera_protocol::LOCAL_OWNER_ADMIN_SCOPE,
        timeout,
    )
    .unwrap();
    recorder.set_io_timeout(Some(timeout)).unwrap();
    let lease = recorder
        .flight_recorder_start(DiagnosticProfile::Render.facets(), 20000, None)
        .unwrap();
    let super_key = |state| SyntheticInputAction::Key { code: 125, state };
    host.inject_output_input(vec![
        super_key(ButtonState::Pressed),
        SyntheticInputAction::KeyPress { code: 15 },
    ])
    .unwrap();
    host.wait_for(timeout, "visible Reel scrim", |d| {
        let img = d.capture_output_image()?;
        Ok((sample(d, &img, initial)[2] < 200).then_some(()))
    })
    .unwrap();
    host.inject_output_input(vec![super_key(ButtonState::Released)])
        .unwrap();
    let next = desktop
        .wait_for_window(timeout, |w| w.state.activated && w.id != initial_id)
        .unwrap();
    assert_eq!(next.position, other);
    let (trace, exit, outcome) = host
        .wait_for(timeout, "clean client after release", |d| {
            let img = d.capture_output_image()?;
            if sample(d, &img, initial) != baseline
                || sample(d, &img, next.position) != other_baseline
            {
                return Ok(None);
            }
            // Quantization can make a nonzero fade look completely clear.
            // Wait for the compositor to actually finish the handoff before
            // allowing another client commit to introduce damage.
            let snapshot = recorder.flight_recorder_snapshot(lease.lease_id, false, false)?;
            // A scene is recorded before submission. Keep the first snapshot
            // containing the completed handoff. A second read can include drops
            // caused by the first read contending with later frames.
            let exit = snapshot
                .events
                .iter()
                .filter(|e| e.kind == EventKind::RenderScene)
                .skip_while(|e| e.flags & FlightEvent::REEL_PRESENT == 0)
                .find(|e| e.flags & FlightEvent::REEL_PRESENT == 0);
            let Some(&exit) = exit else {
                return Ok(None);
            };
            let outcome = snapshot
                .events
                .iter()
                .find(|e| e.a == exit.a && e.kind == EventKind::RenderOutcome)
                .map(|e| e.d);
            Ok(outcome.map(|path| (snapshot, exit, path)))
        })
        .unwrap();
    recorder.flight_recorder_stop(lease.lease_id).unwrap();
    assert_eq!(trace.dropped_events, 0, "incomplete Reel trace");
    assert_ne!(exit.flags & FlightEvent::FULL_DELTA, 0);
    assert!(
        trace
            .events
            .iter()
            .any(|e| e.a == exit.a && e.kind == EventKind::RenderTarget && e.b > 0 && e.c >= e.b)
    );
    assert_eq!(outcome, FramePathCode::Composited as u32);
    let report = tessera_telemetry::diagnose_snapshot(DiagnosticProfile::Render, &trace);
    assert_eq!(report.render.as_ref().unwrap().reel_exits, 1);
    if std::env::var("TESSERA_FORCE_FULL_REPAINT").as_deref() == Ok("1") {
        assert_ne!(exit.flags & FlightEvent::FORCE_REPAINT, 0);
        let mode = output.geometry.mode;
        let area = mode.width as u64 * mode.height as u64;
        for event in trace
            .events
            .iter()
            .filter(|e| e.kind == EventKind::RenderTarget)
        {
            assert_eq!(event.c, area);
        }
    }
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.code == "render.reel_handoff"),
        "{report:?}"
    );
    // Alternate through the child's images. The client repaints on each
    // key. Only the parent takes captures, including on the DRM path.
    let after_clean = tessera_wayland::monotonic_ns() / 1000;
    let mut need_flip = backend == AutomationBackend::Drm;
    for count in 1..=40 {
        host.press_key(30).unwrap();
        let title = format!("Automation App [clicks=0, keys={count}]");
        desktop
            .wait_for_window(timeout, |w| {
                w.id == next.id && w.title.as_deref() == Some(title.as_str())
            })
            .unwrap();
        let expected = if count % 2 == 1 {
            [40, 210, 80]
        } else {
            [30, 120, 220]
        };
        host.wait_for(timeout, "new client pixels after key", |d| {
            let img = d.capture_output_image()?;
            assert_eq!(
                sample(d, &img, initial),
                baseline,
                "residue after key {count}"
            );
            Ok(rgb_near(sample(d, &img, next.position), expected, 2).then_some(()))
        })
        .unwrap();

        // FrameStats is published every 16 submissions. Drive bounded
        // client updates until a fresh hardware sample is published.
        if need_flip
            && let Some(flip) = host
                .frame_stats()
                .unwrap()
                .output_flips
                .iter()
                .find(|flip| committed_after(flip, host.primary_connector(), after_clean))
        {
            eprintln!(
                "Reel exit={} clean={} flip={flip:?}",
                exit.mono_us, after_clean
            );
            need_flip = false;
        }
        if count >= 6 && !need_flip {
            break;
        }
    }
    assert!(!need_flip, "no KMS commit and flip after the clean desktop");
    desktop.assert_no_presentation_errors();
    host.assert_no_presentation_errors();
}
