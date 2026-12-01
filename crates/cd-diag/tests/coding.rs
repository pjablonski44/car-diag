use cd_diag::coding::{
    ids_from_export, init_simulator_state, preflight_paths, Backup, Change, Evidence, Outcome,
    Target, Value,
};
use cd_sim::{coding::Fault as CodingFault, Fault, Personality, Vehicle};
use cd_transport::TraceExchange;
use std::{
    fs,
    io::BufReader,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const OVERLAY: &str = "lexus-lx570-2013";

fn trace_rows(path: &Path) -> Vec<TraceExchange> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn trace_text(path: &Path) -> String {
    trace_rows(path)
        .into_iter()
        .map(|row| {
            format!(
                "TX {}\nRX {}\n",
                String::from_utf8(row.command).unwrap(),
                String::from_utf8(row.reply).unwrap()
            )
        })
        .collect()
}

#[cfg(unix)]
#[test]
fn simulator_state_updates_the_target_of_a_symlink() {
    let files = Artifacts::new();
    let target = files.0.join("real-state.json");
    let link = files.0.join("state.json");
    std::os::unix::fs::symlink("real-state.json", &link).unwrap();
    init_simulator_state(&link).unwrap();
    assert!(target.is_file());
    let next = cd_sim::coding::State::new().unwrap();
    let validated = preflight_paths(Some(&link), None, None)
        .unwrap()
        .state
        .unwrap();
    validated.save(&next).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(
        preflight_paths(Some(&target), None, None)
            .unwrap()
            .state
            .unwrap()
            .state,
        next
    );
}

#[test]
fn state_cannot_alias_an_evidence_file() {
    let files = Artifacts::new();
    let state = files.0.join("state.json");
    let backup = files.0.join("backup.json");
    let trace = files.0.join("trace.jsonl");
    init_simulator_state(&state).unwrap();
    let previous = fs::read(&state).unwrap();
    let error = preflight_paths(Some(&state), Some(&state), Some(&trace))
        .err()
        .unwrap();
    assert!(error.to_string().contains("same file"));
    assert_eq!(previous, fs::read(&state).unwrap());

    fs::hard_link(&state, &backup).unwrap();
    let error = preflight_paths(Some(&state), Some(&backup), Some(&trace))
        .err()
        .unwrap();
    assert!(error.to_string().contains("same file"));
    assert_eq!(previous, fs::read(&backup).unwrap());
    assert!(!trace.exists());
}

struct Artifacts(PathBuf);

impl Artifacts {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "car-diag-coding-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Artifacts {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stationary(fault: Option<CodingFault>) -> Vehicle {
    Vehicle::new(Personality::Stn1170, fault.map(Fault::Coding))
        .with_coding_state(cd_sim::coding::State::new().unwrap())
        .stationary(true)
}

#[test]
fn backup_precedes_confirmation_and_restore_checks_identity() {
    let files = Artifacts::new();
    let backup = files.0.join("backup.json");
    let trace = files.0.join("write.trace");
    let target = Target::lookup(OVERLAY, "auto-lock").unwrap();
    let mut vehicle = stationary(None);
    let changed = target
        .write(
            &mut vehicle,
            Change::Choice("20 km/h"),
            Evidence {
                backup: &backup,
                trace: &trace,
            },
            |current, desired| {
                assert_eq!(Backup::load(&backup).unwrap().raw, [0xa5, 0x81]);
                assert_eq!(current.vin.len(), 17);
                assert!(current.vin.starts_with("ZZZZ"));
                assert_eq!(current.bus, "MS-CAN");
                assert_eq!(current.request_id, 0x760);
                assert_eq!(current.did, 0xe301);
                assert_eq!(desired, [0xa5, 0x82]);
                assert!(!trace_text(&trace).contains("STPX d:2E"));
                true
            },
        )
        .unwrap();
    assert_eq!(changed, Outcome::Verified(Value::Choice("20 km/h".into())));
    assert_eq!(
        target.read(&mut vehicle).unwrap(),
        Value::Choice("20 km/h".into())
    );
    let wire = trace_text(&trace);
    assert!(cd_transport::replay(BufReader::new(fs::File::open(&trace).unwrap())).is_ok());
    assert!(wire.contains("STPX d:2EE301A582"));
    assert!(wire.contains("6E E3 01"));
    assert!(wire.contains("62 E3 01 A5 82"));

    let initial = Backup::load(&backup).unwrap();
    let restore_backup = files.0.join("before-restore.json");
    let error = target.restore(
        &mut stationary(None),
        &initial,
        Evidence {
            backup: &restore_backup,
            trace: &files.0.join("refused.trace"),
        },
        |_, _| panic!("wrong VIN"),
    );
    assert!(error
        .unwrap_err()
        .to_string()
        .contains("VIN does not match"));
    let restored = target
        .restore(
            &mut vehicle,
            &initial,
            Evidence {
                backup: &restore_backup,
                trace: &files.0.join("restore.trace"),
            },
            |_, _| true,
        )
        .unwrap();
    assert_eq!(restored, Outcome::Verified(Value::Choice("15 km/h".into())));
    assert_eq!(Backup::load(&restore_backup).unwrap().raw, [0xa5, 0x82]);
}

#[test]
fn refusal_and_preconditions_never_open_a_write_session() {
    let target = Target::lookup(OVERLAY, "auto-lock").unwrap();
    for (mut vehicle, expected) in [
        (stationary(None), "cancelled"),
        (stationary(None).ignition(false), "ignition"),
        (stationary(Some(CodingFault::LowVoltage)), "12.2 V"),
        (Vehicle::default(), "engine speed"),
        (
            Vehicle::new(Personality::ElmClone, None).stationary(true),
            "segmentation",
        ),
    ] {
        let files = Artifacts::new();
        let backup = files.0.join("backup.json");
        let trace = files.0.join("refused.trace");
        let error = target
            .write(
                &mut vehicle,
                Change::Choice("off"),
                Evidence {
                    backup: &backup,
                    trace: &trace,
                },
                |_, _| false,
            )
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        let text = trace_text(&trace);
        assert!(!text.contains("TX 1003") && !text.contains("STPX d:2E"));
        assert_eq!(backup.exists(), expected == "cancelled");
    }
}

#[test]
fn interrupted_and_negative_writes_are_traced_without_retry() {
    let target = Target::lookup(OVERLAY, "auto-lock").unwrap();
    for (fault, expected, changed) in [
        (
            CodingFault::PowerLossBeforeWrite,
            "inspect backup and trace",
            false,
        ),
        (
            CodingFault::PowerLossAfterWrite,
            "inspect backup and trace",
            true,
        ),
        (CodingFault::ConditionsNotCorrect, "NRC 0x22", false),
        (CodingFault::SecurityDenied, "NRC 0x33", false),
        (CodingFault::OutOfRange, "NRC 0x31", false),
        (CodingFault::PendingWithoutFinalReply, "NRC 0x78", false),
        (CodingFault::IncorrectReadback, "readback mismatch", true),
    ] {
        let mut vehicle = stationary(Some(fault));
        let before = vehicle.coding_state().clone();
        let files = Artifacts::new();
        let backup = files.0.join("backup.json");
        let trace = files.0.join("write.trace");
        let result = target.write(
            &mut vehicle,
            Change::Choice("off"),
            Evidence {
                backup: &backup,
                trace: &trace,
            },
            |_, _| true,
        );
        let err = result.unwrap_err();
        assert!(err.to_string().contains(expected), "{err}");
        assert_eq!(vehicle.coding_state() != &before, changed);
        assert_eq!(Backup::load(&backup).unwrap().raw, [0xa5, 0x81]);
        let rows = trace_rows(&trace);
        let writes: Vec<_> = rows
            .iter()
            .filter(|row| row.command.starts_with(b"STPX d:2E"))
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(
            writes[0].timed_out,
            matches!(
                fault,
                CodingFault::PowerLossBeforeWrite | CodingFault::PowerLossAfterWrite
            )
        );
    }
}

#[test]
fn restore_recovers_undecodable_tpms_readback_and_backs_up_raw_bytes() {
    let target = Target::lookup(OVERLAY, "tpms-main").unwrap();
    let mut vehicle = stationary(Some(CodingFault::IncorrectReadback));
    let original = target.read(&mut vehicle).unwrap();
    let files = Artifacts::new();
    let backup = files.0.join("backup.json");
    let error = target
        .write(
            &mut vehicle,
            Change::TpmsIds(&[1, 2, 3, 4, 5]),
            Evidence {
                backup: &backup,
                trace: &files.0.join("write.trace"),
            },
            |_, _| true,
        )
        .unwrap_err();
    assert!(error.to_string().contains("readback mismatch"));
    assert!(target
        .read(&mut vehicle)
        .unwrap_err()
        .to_string()
        .contains("invalid TPMS IDs"));

    let mut recovery = stationary(None).with_coding_state(vehicle.coding_state().clone());
    let before_restore = files.0.join("before-restore.json");
    let corrupted: Vec<u8> = [2u32, 2, 3, 4, 5]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect();
    let outcome = target
        .restore(
            &mut recovery,
            &Backup::load(&backup).unwrap(),
            Evidence {
                backup: &before_restore,
                trace: &files.0.join("restore.trace"),
            },
            |current, _| {
                assert!(current
                    .reason
                    .as_deref()
                    .unwrap()
                    .contains("invalid TPMS IDs"));
                let saved = Backup::load(&before_restore).unwrap();
                assert_eq!(saved.raw, corrupted);
                assert!(!saved.restorable);
                assert_eq!(saved.reason, current.reason);
                true
            },
        )
        .unwrap();
    assert_eq!(outcome, Outcome::Verified(original));
    let error = target
        .restore(
            &mut recovery,
            &Backup::load(&before_restore).unwrap(),
            Evidence {
                backup: &files.0.join("rejected.json"),
                trace: &files.0.join("rejected.trace"),
            },
            |_, _| panic!("undecodable backups must not reach confirmation"),
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "backup is not restorable: coding read returned invalid TPMS IDs"
    );
    assert!(!files.0.join("rejected.json").exists());
    assert!(!files.0.join("rejected.trace").exists());
}

#[test]
fn pending_ack_and_five_sensor_export_leave_the_other_bank_unchanged() {
    let main = Target::lookup(OVERLAY, "tpms-main").unwrap();
    let alternate = Target::lookup(OVERLAY, "tpms-alternate").unwrap();
    let mut vehicle = stationary(Some(CodingFault::PendingThenAcknowledged));
    let first_bank = main.read(&mut vehicle).unwrap();
    let csv = "id_hex,id_decimal,confidence\n00000001,1,0.99\n00000002,2,0.90\n00000003,3,0.84\n00000004,4,0.75\n00000005,5,0.6\n";
    let ids = ids_from_export(csv.as_bytes()).unwrap();
    assert!(ids_from_export(csv.replace("00000004,4", "00000004,5").as_bytes()).is_err());
    assert!(ids_from_export(csv.replace("00000004,4", "00000001,1").as_bytes()).is_err());
    let files = Artifacts::new();
    let backup = files.0.join("backup.json");
    let trace = files.0.join("write.trace");
    let changed = alternate
        .write(
            &mut vehicle,
            Change::TpmsIds(&ids),
            Evidence {
                backup: &backup,
                trace: &trace,
            },
            |_, _| true,
        )
        .unwrap();
    assert_eq!(changed, Outcome::Verified(Value::TpmsIds(ids)));
    assert_eq!(main.read(&mut vehicle).unwrap(), first_bank);
    assert_eq!(Backup::load(&backup).unwrap().raw.len(), 20);
    assert!(trace_text(&trace).contains("7F 2E 78"));
}
