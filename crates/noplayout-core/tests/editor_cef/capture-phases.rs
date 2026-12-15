//! Different first-capture phases, not retries of a failing capture.
use super::*;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "real CEF: web build and renderer bundle first"]
async fn editor_cef_capture_phase_sweep() {
    for delay_ms in [0, 1, 5, 20, 50, 90, 125, 200] {
        let mut rig = Rig::new().await;
        rig.command(CommandKind::Seek {
            segment_id: "in".into(),
            time_ms: 250.0,
        })
        .await;
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        let wall_us = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros();
        eprintln!("CAPTURE_PHASE delay_ms={delay_ms} request=1 wall_us={wall_us}");
        // The normal helper retains the existing native watchdog and event deadline and
        // verifies the actual PNG hash/raster. Any failure stops the sweep immediately.
        rig.capture(1).await;
        rig.finish().await;
    }
}
