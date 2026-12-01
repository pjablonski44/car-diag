use cd_sim::tpms::{write_tpms_drive, OWN_IDS, PARKED_ID, TRAFFIC_ID};
use cd_tpms::{rank, read_json_log, read_speed_log, SensorId, WheelCount};
use std::{collections::BTreeSet, fs, path::PathBuf, process::Command};

fn artifact(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("car-diag-tpms-{}-{name}", std::process::id()))
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_car-diag-cli"))
}

#[test]
fn long_drive_ranks_own_sensors_over_bursty_and_stationary_noise() {
    for (count, wheels) in [(4, WheelCount::Four), (5, WheelCount::Five)] {
        let mut raw = Vec::new();
        let mut speeds = Vec::new();
        write_tpms_drive(count, &mut raw, &mut speeds).unwrap();
        let recording = read_json_log(raw.as_slice()).unwrap();
        assert!(recording.ignored_lines > 0);
        assert!(recording.malformed_lines > 0);
        let speed = read_speed_log(speeds.as_slice()).unwrap();
        let analysis = rank(&recording.samples, &speed, wheels);
        let ids: BTreeSet<_> = analysis.suggestions.into_iter().map(|id| id.0).collect();
        assert_eq!(ids, OWN_IDS[..count].iter().copied().collect());
        assert!(analysis.moving_windows >= 15);
        assert!(analysis.idle_windows >= 3);
        let own = analysis
            .sensors
            .iter()
            .find(|row| row.id == SensorId(OWN_IDS[0]))
            .unwrap();
        let traffic = analysis
            .sensors
            .iter()
            .find(|row| row.id == SensorId(TRAFFIC_ID))
            .unwrap();
        let stationary = analysis
            .sensors
            .iter()
            .find(|row| row.id == SensorId(PARKED_ID))
            .unwrap();
        assert!(traffic.frames > own.frames);
        assert!(own.confidence > 0.85);
        assert!(own.speed_association.unwrap() > 0.3);
        assert!(own.co_occurrence > traffic.co_occurrence);
        assert!(stationary.stationary_nearby);
        assert!(stationary.speed_association.unwrap() < 0.0);
        let without_speed = rank(&recording.samples, &[], wheels);
        assert_eq!(without_speed.moving_windows, 0);
        assert!(without_speed
            .sensors
            .iter()
            .all(|sensor| sensor.confidence <= 0.59));
    }
}

#[test]
fn simulator_and_replay_export_four_ids_in_both_bases() {
    let json_path = artifact("capture.jsonl");
    let speed_path = artifact("capture-speed.csv");
    let csv_path = artifact("ids.csv");
    let result = cli()
        .args(["--sim", "tpms", "sniff", "--raw-log"])
        .arg(&json_path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let output = String::from_utf8(result.stdout).unwrap();
    assert!(output.contains("4 of 4 requested IDs suggested"));
    assert!(output.contains("stationary nearby"));
    assert!(output.contains("score"));
    assert!(output.contains("frames/drive-minute"));
    let speed = fs::File::create_new(&speed_path).unwrap();
    write_tpms_drive(4, std::io::sink(), speed).unwrap();
    let result = cli()
        .args(["tpms", "replay"])
        .arg(&json_path)
        .arg("--speed-log")
        .arg(&speed_path)
        .arg("--export")
        .arg(&csv_path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let csv = fs::read_to_string(&csv_path).unwrap();
    assert_eq!(csv.lines().count(), 5);
    assert_eq!(csv.lines().next(), Some("id_hex,id_decimal,confidence"));
    for id in &OWN_IDS[..4] {
        assert!(csv.contains(&format!("{id:08X},{id},")), "{csv}");
    }
    for path in [json_path, speed_path, csv_path] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn live_speed_log_emits_one_value_per_poll_even_with_multiple_ecus() {
    let speed_path = artifact("live-speed.csv");
    let result = cli()
        .args([
            "--sim",
            "live",
            "0D",
            "--samples",
            "3",
            "--interval-ms",
            "0",
            "--speed-log",
        ])
        .arg(&speed_path)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let csv = fs::read(&speed_path).unwrap();
    let speed = read_speed_log(csv.as_slice()).unwrap();
    assert_eq!(speed.len(), 3);
    assert!(speed.iter().all(|sample| sample.time > 1_700_000_000.0));
    assert!(speed.windows(2).all(|pair| pair[0].kmh != pair[1].kmh));
    fs::remove_file(speed_path).unwrap();
}

#[test]
fn capture_requires_band_and_does_not_guess_vin_market_from_wmi() {
    let xdg = artifact("empty-xdg");
    let result = cli()
        .args(["tpms", "sniff", "--duration-seconds", "2"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("select --band"));
    let result = cli()
        .args(["tpms", "sniff", "--vin", "JTJHY7AX0D4100001"])
        .env("XDG_DATA_HOME", xdg)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no verified profile matches"));
}

#[test]
fn vin_band_lookup_ignores_renamed_profile_copies() {
    let xdg = artifact("renamed-profile-xdg");
    let profiles = xdg.join("car-diag/vehicles");
    fs::create_dir_all(&profiles).unwrap();
    let backup = profiles.join("backup.json");
    fs::write(
        &backup,
        r#"{"version":1,"id":"test-car","name":"Test car","source":"test","verified":true,
            "vin_prefixes":["JTJHY7AX"],"tpms_market":"europe",
            "ecus":[{"name":"PCM","request_id":2016,"response_id":2024}]}"#,
    )
    .unwrap();
    let result = cli()
        .args(["tpms", "sniff", "--vin", "JTJHY7AX0D4100001"])
        .env("XDG_DATA_HOME", &xdg)
        .env("PATH", "")
        .output()
        .unwrap();
    fs::remove_file(backup).unwrap();
    fs::remove_dir(profiles).unwrap();
    fs::remove_dir(xdg.join("car-diag")).unwrap();
    fs::remove_dir(xdg).unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no verified profile matches"));
}
