#![cfg(unix)]

use cd_tpms::{Band, Capture, CaptureOptions, SensorId};
use std::{path::Path, time::Duration};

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
