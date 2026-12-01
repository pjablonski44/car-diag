#![cfg(unix)]

use cd_tpms::{Band, Capture, CaptureOptions, SensorId};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[test]
fn capture_executes_rtl_433_contract_and_tees_raw_json() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rtl_433_mock.sh");
    let capture = Capture::new(CaptureOptions {
        band: Band::Mhz315,
        duration: Duration::from_secs(2),
        protocols: vec![110],
    })
    .unwrap();
    let mut raw = Vec::new();
    let recording = capture.record(&fixture, &mut raw).unwrap();
    assert_eq!(recording.samples.len(), 1);
    assert_eq!(recording.samples[0].id, SensorId(0xa1b2c3d4));
    assert!(String::from_utf8(raw)
        .unwrap()
        .contains("\"pressure_PSI\":32.0"));
    let error = capture
        .record(Path::new("/bin/false"), std::io::sink())
        .unwrap_err();
    assert!(error.to_string().contains("rtl_433 exited"));
}

#[test]
fn live_capture_reports_frames_then_stops_while_radio_is_silent() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rtl_433_mock.sh");
    Capture::check_executable(&fixture).unwrap();
    assert!(Capture::check_executable(Path::new("/bin/false")).is_err());
    let capture = Capture::new(CaptureOptions {
        band: Band::Mhz433,
        duration: Duration::from_secs(30),
        protocols: vec![],
    })
    .unwrap();
    let mut raw = Vec::new();
    let stop = AtomicBool::new(false);
    let start = Instant::now();
    let recording = capture
        .record_live(&fixture, &mut raw, &stop, |progress| {
            assert_eq!(progress.samples[0].id, SensorId(0xa1b2c3d4));
            assert!(progress.observation_duration.is_some());
            stop.store(true, Ordering::Relaxed);
        })
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(recording.samples.len(), 1);
    assert!(recording
        .observation_duration
        .is_some_and(|duration| !duration.is_zero()));
    assert_eq!(
        cd_tpms::read_json_log(raw.as_slice())
            .unwrap()
            .observation_duration,
        recording.observation_duration
    );
    assert_eq!(
        cd_tpms::read_json_log(raw.as_slice())
            .unwrap()
            .samples
            .len(),
        1
    );
}
