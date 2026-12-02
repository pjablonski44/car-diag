use cd_adapter::{Adapter, Error as AdapterError, ReadRequest};
use cd_protocol::{obd, Mode};
use cd_transport::Transport;
use std::{
    error::Error,
    fs::{File, OpenOptions},
    io::{self, Write},
    path::Path,
};

pub mod read;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub mod coding;
pub mod oem;
pub mod recipe;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearEvent {
    EvidenceSaved,
    NoTargets,
    BeforeWrite,
    Acknowledged(u32),
    Verified,
    AddressRestoreFailed,
}

pub const DTC_CATEGORIES: [(Mode, ReadRequest, &str); 3] = [
    (Mode::StoredDtcs, ReadRequest::StoredDtcs, "Stored"),
    (Mode::PendingDtcs, ReadRequest::PendingDtcs, "Pending"),
    (Mode::PermanentDtcs, ReadRequest::PermanentDtcs, "Permanent"),
];

pub fn source(id: Option<u32>) -> String {
    match id {
        Some(id @ 0..=0x7ff) => format!("ECU {id:03X}"),
        Some(id) => format!("ECU {id:08X}"),
        None => "unaddressed ECU".into(),
    }
}

pub fn new_private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn open_evidence_parent(path: &Path) -> io::Result<File> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let directory = File::open(parent)?;
    directory.sync_all()?;
    Ok(directory)
}

fn check_dtc_clear_preconditions(adapter: &mut Adapter<impl Transport>) -> Result<f32> {
    let volts = adapter.voltage()?;
    if volts < 12.2 {
        return Err(
            format!("DTC clear refused: adapter voltage is {volts:.1} V (minimum 12.2 V)").into(),
        );
    }
    for (pid, width, name) in [(0x0d, 1, "vehicle speed"), (0x0c, 2, "engine speed")] {
        let replies = adapter.read_only().query(ReadRequest::Live(pid))?;
        let mut valid = false;
        for reply in replies {
            let Ok(data) = obd::pid_response(&obd::live(pid), &reply.data) else {
                continue;
            };
            if data.len() != width || data.iter().any(|&byte| byte != 0) {
                return Err(format!(
                    "DTC clear refused: {name} is not zero or could not be verified"
                )
                .into());
            }
            valid = true;
        }
        if !valid {
            return Err(format!("DTC clear refused: {name} could not be verified").into());
        }
    }
    Ok(volts)
}

/// Clears confirmed stored and pending emissions DTCs on a negotiated 11-bit CAN session.
/// The evidence is diagnostic only. Permanent codes clear after their monitor passes.
/// An error after a write may indicate a partial clear; inspect the evidence before retrying.
/// If restoring the functional header fails, reconnect before reusing the adapter.
pub fn clear_dtcs(
    adapter: &mut Adapter<impl Transport>,
    backup: &Path,
    confirmed: bool,
    mut notify: impl FnMut(ClearEvent),
) -> Result<()> {
    if !confirmed {
        return Err("DTC clear requires explicit confirmation".into());
    }
    let protocol = adapter
        .protocol()
        .ok_or("DTC clear requires a negotiated protocol")?
        .protocol;
    if protocol.standard_can_id_width() != Some(3) {
        return Err(
            "DTC clear currently requires 11-bit OBD-II CAN so only backed-up ECUs are addressed"
                .into(),
        );
    }
    adapter.set_header(0x7df)?;
    let volts = check_dtc_clear_preconditions(adapter)?;
    let directory = open_evidence_parent(backup)?;
    let mut saved = new_private_file(backup)?;
    writeln!(saved, "car-diag OBD-II pre-clear evidence (not restorable)\nProtocol: {protocol:?}\nAdapter voltage: {volts:.1} V")?;
    let mut target_ecus = std::collections::BTreeSet::new();
    let mut stored_backups = std::collections::BTreeSet::new();
    let mut pending_backups = std::collections::BTreeSet::new();
    let mut any_dtc_reply = false;
    for &(mode, request, label) in &DTC_CATEGORIES {
        match adapter.read_only().query(request) {
            Ok(replies) => {
                for reply in replies {
                    let codes = obd::dtcs(mode, &reply.data, true)?;
                    let Some(id @ 0x7e8..=0x7ef) = reply.source else {
                        return Err("DTC clear refused: an unknown ECU address replied".into());
                    };
                    any_dtc_reply = true;
                    match mode {
                        Mode::StoredDtcs => {
                            stored_backups.insert(id);
                        }
                        Mode::PendingDtcs => {
                            pending_backups.insert(id);
                        }
                        _ => {}
                    }
                    if mode != Mode::PermanentDtcs && !codes.is_empty() {
                        target_ecus.insert(id);
                    }
                    writeln!(saved, "{label} {}: {codes:?}", source(reply.source))?;
                }
            }
            Err(AdapterError::NoData) => writeln!(saved, "{label}: no reply")?,
            Err(err) => return Err(err.into()),
        }
    }
    if !any_dtc_reply {
        return Err("DTC clear refused: no ECU provided a DTC backup".into());
    }
    for (request, label) in [
        (ReadRequest::Live(1), "Readiness"),
        (
            ReadRequest::FreezeFrame { pid: 2, index: 0 },
            "Freeze frame 0 trigger DTC",
        ),
    ] {
        match adapter.read_only().query(request) {
            Ok(replies) => {
                for reply in replies {
                    writeln!(
                        saved,
                        "{label} {}: {:02X?}",
                        source(reply.source),
                        reply.data
                    )?;
                }
            }
            Err(AdapterError::NoData) => writeln!(saved, "{label}: no reply")?,
            Err(err) => return Err(err.into()),
        }
    }
    saved.sync_all()?;
    directory.sync_all()?;
    notify(ClearEvent::EvidenceSaved);
    if let Some(&id) = target_ecus.difference(&stored_backups).next() {
        return Err(format!(
            "DTC clear refused: {} did not provide a stored-code (Mode 03) backup",
            source(Some(id))
        )
        .into());
    }
    if let Some(&id) = target_ecus.difference(&pending_backups).next() {
        return Err(format!(
            "DTC clear refused: {} did not provide a pending-code (Mode 07) backup",
            source(Some(id))
        )
        .into());
    }
    if target_ecus.is_empty() {
        notify(ClearEvent::NoTargets);
        return Ok(());
    }
    let mut failures = Vec::new();
    let mut attempted_clear = false;
    let mut needs_functional_header = false;
    let result = (|| -> Result<()> {
        for id in target_ecus {
            writeln!(saved, "Mode 04 planned for {}", source(Some(id)))?;
            saved.sync_all()?;
            adapter.set_header(0x7df)?;
            needs_functional_header = false;
            check_dtc_clear_preconditions(adapter)?;
            needs_functional_header = true;
            adapter.set_header(id - 8)?;
            let location = source(Some(id));
            if !attempted_clear {
                notify(ClearEvent::BeforeWrite);
            }
            attempted_clear = true;
            match adapter.expect_dtc_clear(true).unwrap().clear() {
                Ok(replies) if replies.iter().any(|reply| reply.source == Some(id)) => {
                    notify(ClearEvent::Acknowledged(id));
                }
                Ok(_) => record_clear_failure(
                    &mut saved,
                    &mut failures,
                    format!("{location} did not acknowledge the clear"),
                )?,
                Err(err) => record_clear_failure(
                    &mut saved,
                    &mut failures,
                    format!("{location} clear acknowledgment failed: {err}"),
                )?,
            }
            for &(mode, request, label) in &DTC_CATEGORIES[..2] {
                let verification = adapter
                    .read_only()
                    .query(request)
                    .map_err(|err| err.to_string())
                    .and_then(|replies| {
                        let reply = replies
                            .iter()
                            .find(|response| response.source == Some(id))
                            .ok_or("no matching ECU reply")?;
                        obd::dtcs(mode, &reply.data, true).map_err(|err| err.to_string())
                    });
                match verification {
                    Ok(codes) if codes.is_empty() => {
                        writeln!(saved, "Verified no {label} emissions DTCs on {location}")?
                    }
                    Ok(codes) => record_clear_failure(
                        &mut saved,
                        &mut failures,
                        format!("{location} still reports {label} DTCs after clear: {codes:?}"),
                    )?,
                    Err(err) => record_clear_failure(
                        &mut saved,
                        &mut failures,
                        format!("{location} could not verify {label} DTCs: {err}"),
                    )?,
                }
            }
            saved.sync_all()?;
        }
        Ok(())
    })();
    let restore_error = if needs_functional_header {
        adapter.set_header(0x7df).err().map(|err| {
            notify(ClearEvent::AddressRestoreFailed);
            format!("Could not restore functional addressing: {err}; reconnect before reusing the adapter")
        })
    } else {
        None
    };
    if let Err(err) = result {
        if !attempted_clear && restore_error.is_none() {
            return Err(err);
        }
        failures.push(err.to_string());
    }
    failures.extend(restore_error);
    if !attempted_clear && !failures.is_empty() {
        return Err(failures.join("\n").into());
    }
    if !failures.is_empty() {
        return Err(format!(
            "DTC clear was not fully verified; do not retry blindly:\n{}",
            failures.join("\n")
        )
        .into());
    }
    notify(ClearEvent::Verified);
    Ok(())
}

fn record_clear_failure(
    saved: &mut File,
    failures: &mut Vec<String>,
    message: String,
) -> io::Result<()> {
    writeln!(saved, "{message}")?;
    failures.push(message);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cd_transport::MemoryTransport;
    use std::{path::PathBuf, time::Duration};

    fn backup_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("cd-diag-{}-{name}", std::process::id()))
    }

    fn test_adapter(
        respond: impl FnMut(&[u8]) -> io::Result<Vec<u8>> + Send + 'static,
    ) -> Adapter<Box<dyn Transport>> {
        let transport: Box<dyn Transport> = Box::new(MemoryTransport::new(respond));
        let mut adapter = Adapter::new(transport, Duration::from_millis(100));
        adapter.initialize().unwrap();
        adapter.detect_protocol().unwrap();
        adapter
    }

    #[test]
    fn unconfirmed_clear_does_not_create_evidence_or_send_mode_04() {
        let mut vehicle = cd_sim::Vehicle::default().stationary(true);
        let mut adapter = test_adapter(move |command| {
            assert_ne!(command, b"04");
            vehicle.respond(command)
        });
        let backup = backup_path("unconfirmed");
        let error = clear_dtcs(&mut adapter, &backup, false, |_| panic!("unexpected event"));
        assert!(error
            .unwrap_err()
            .to_string()
            .contains("explicit confirmation"));
        assert!(!backup.exists());
    }

    #[test]
    fn clear_restores_functional_addressing_after_success_or_failure() {
        for (name, failed_command) in [
            ("restore-after-success", None),
            ("restore-after-clear-failure", Some(b"04".as_slice())),
            ("restore-after-header-failure", Some(b"ATSH7E0".as_slice())),
        ] {
            let mut vehicle = cd_sim::Vehicle::default().stationary(true);
            let mut adapter = test_adapter(move |command| {
                let response = vehicle.respond(command)?;
                if Some(command) == failed_command {
                    return Ok(b"?\r>".to_vec());
                }
                Ok(response)
            });
            let backup = backup_path(name);
            let result = clear_dtcs(&mut adapter, &backup, true, |_| {});
            assert_eq!(result.is_err(), failed_command.is_some(), "{result:?}");
            let replies = adapter.read_only().query(ReadRequest::Live(0)).unwrap();
            assert!(replies.iter().any(|reply| reply.source == Some(0x7e8)));
            assert!(replies.iter().any(|reply| reply.source == Some(0x7e9)));
            std::fs::remove_file(backup).unwrap();
        }
    }

    #[test]
    fn clear_refuses_when_preconditions_change_during_backup() {
        let cases: &[(&str, &[u8], &[u8], &str)] = &[
            ("speed", b"010D", b"7E8 03 41 0D 20\r>", "vehicle speed"),
            ("rpm", b"010C", b"7E8 04 41 0C 10 00\r>", "engine speed"),
            ("voltage", b"ATRV", b"11.0V\r>", "voltage is 11.0 V"),
        ];
        for &(name, pid, changed, reason) in cases {
            let mut vehicle = cd_sim::Vehicle::default().stationary(true);
            let mut seen = false;
            let mut adapter = test_adapter(move |command| {
                assert_ne!(command, b"04", "must not clear after preconditions changed");
                if command == pid && std::mem::replace(&mut seen, true) {
                    return Ok(changed.to_vec());
                }
                vehicle.respond(command)
            });
            let backup = backup_path(name);
            let error = clear_dtcs(&mut adapter, &backup, true, |_| {}).unwrap_err();
            assert!(error.to_string().contains(reason));
            assert!(std::fs::read_to_string(&backup).unwrap().contains("P0171"));
            std::fs::remove_file(backup).unwrap();
        }
    }

    #[test]
    fn evidence_sync_handles_relative_and_missing_parent_directories() {
        open_evidence_parent(Path::new("before-clear.txt")).unwrap();
        let directory = backup_path("sync-parent");
        let evidence = directory.join("before-clear.txt");
        assert_eq!(
            open_evidence_parent(&evidence).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        std::fs::create_dir(&directory).unwrap();
        let backup = new_private_file(&evidence).unwrap();
        backup.sync_all().unwrap();
        open_evidence_parent(&evidence).unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn inaccessible_evidence_directory_does_not_leave_a_backup() {
        use std::os::unix::fs::PermissionsExt;

        let directory = backup_path("write-only");
        let backup = directory.join("evidence.txt");
        std::fs::create_dir(&directory).unwrap();
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o300)).unwrap();
        if File::open(&directory).is_ok() {
            std::fs::remove_dir(&directory).unwrap();
            return;
        }
        let mut vehicle = cd_sim::Vehicle::default().stationary(true);
        let mut adapter = test_adapter(move |command| {
            assert_ne!(command, b"04");
            vehicle.respond(command)
        });
        let result = clear_dtcs(&mut adapter, &backup, true, |_| {});
        let leftover = backup.exists();
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::remove_dir_all(directory).unwrap();
        assert!(result.is_err());
        assert!(!leftover);
    }

    #[test]
    fn clear_targets_pending_only_ecus_but_does_not_write_to_permanent_only_ecus() {
        let mut vehicle = cd_sim::Vehicle::default().stationary(true);
        let mut id = 0x7df;
        let mut adapter = test_adapter(move |command| {
            let reply: &[u8] = match (id, command) {
                (_, b"ATSH7DF") => {
                    id = 0x7df;
                    return vehicle.respond(command);
                }
                (_, b"ATSH7E0") => {
                    id = 0x7e0;
                    return vehicle.respond(command);
                }
                (_, b"ATSH7E1") => {
                    id = 0x7e1;
                    return vehicle.respond(command);
                }
                (_, b"ATSH7E2") => panic!("must not target an ECU with only permanent DTCs"),
                (0x7df, b"03") => b"7E8 04 43 01 01 71\r7E9 02 43 00\r7EA 02 43 00\r>",
                (0x7df, b"07") => b"7E8 02 47 00\r7E9 04 47 01 07 11\r>",
                (0x7df, b"0A") => b"7EA 04 4A 01 04 20\r>",
                _ => return vehicle.respond(command),
            };
            Ok(reply.to_vec())
        });
        let backup = backup_path("pending-and-permanent");
        clear_dtcs(&mut adapter, &backup, true, |_| {}).unwrap();
        let evidence = std::fs::read_to_string(&backup).unwrap();
        assert!(evidence.contains("Pending ECU 7E9: [\"P0711\"]"));
        assert!(evidence.contains("Permanent ECU 7EA: [\"P0420\"]"));
        assert!(evidence.contains("Mode 04 planned for ECU 7E9"));
        assert!(!evidence.contains("Mode 04 planned for ECU 7EA"));
        assert!(evidence.contains("Verified no Pending emissions DTCs on ECU 7E9"));
        std::fs::remove_file(backup).unwrap();
    }

    #[test]
    fn clear_refuses_all_writes_when_a_target_lacks_a_stored_backup() {
        let mut vehicle = cd_sim::Vehicle::default().stationary(true);
        let mut adapter = test_adapter(move |command| {
            assert_ne!(
                command, b"04",
                "must not write with a missing stored-code backup"
            );
            match command {
                b"03" => Ok(b"7E8 04 43 01 01 71\r>".to_vec()),
                b"07" => Ok(b"7E9 04 47 01 07 11\r>".to_vec()),
                _ => vehicle.respond(command),
            }
        });
        let backup = backup_path("missing-stored");
        let error = clear_dtcs(&mut adapter, &backup, true, |_| {}).unwrap_err();
        assert!(error
            .to_string()
            .contains("ECU 7E9 did not provide a stored-code (Mode 03) backup"));
        std::fs::remove_file(backup).unwrap();
    }

    #[test]
    fn clear_requires_pending_readback_even_when_no_pending_codes_were_reported() {
        let mut vehicle = cd_sim::Vehicle::default().stationary(true);
        let mut id = 0x7df;
        let mut adapter = test_adapter(move |command| {
            match command {
                b"ATSH7DF" => id = 0x7df,
                b"ATSH7E0" => id = 0x7e0,
                b"ATSH7E1" => id = 0x7e1,
                b"07" if id == 0x7df => return Ok(b"7E8 02 47 00\r7E9 02 47 00\r>".to_vec()),
                b"07" if id == 0x7e0 => return Ok(b"7E8 04 47 01 01 71\r>".to_vec()),
                _ => {}
            }
            vehicle.respond(command)
        });
        let backup = backup_path("pending-verification");
        let error = clear_dtcs(&mut adapter, &backup, true, |_| {}).unwrap_err();
        assert!(error
            .to_string()
            .contains("ECU 7E8 still reports Pending DTCs"));
        let evidence = std::fs::read_to_string(&backup).unwrap();
        assert!(evidence.contains("ECU 7E8 still reports Pending DTCs"));
        assert!(evidence.contains("Verified no Stored emissions DTCs on ECU 7E9"));
        assert!(evidence.contains("Verified no Pending emissions DTCs on ECU 7E9"));
        std::fs::remove_file(backup).unwrap();
    }

    #[test]
    fn clear_refuses_all_writes_when_a_target_lacks_a_pending_backup() {
        let mut vehicle = cd_sim::Vehicle::default().stationary(true);
        let mut adapter = test_adapter(move |command| {
            assert_ne!(command, b"04", "must not clear even the backed-up ECU");
            match command {
                b"07" => Ok(b"7E8 02 47 00\r>".to_vec()),
                _ => vehicle.respond(command),
            }
        });
        let backup = backup_path("missing-pending");
        let error = clear_dtcs(&mut adapter, &backup, true, |_| {}).unwrap_err();
        assert!(error
            .to_string()
            .contains("ECU 7E9 did not provide a pending-code (Mode 07) backup"));
        std::fs::remove_file(backup).unwrap();
    }

    #[test]
    fn later_safety_abort_preserves_earlier_clear_failure() {
        let mut vehicle = cd_sim::Vehicle::default().stationary(true);
        let mut cleared = false;
        let mut adapter = test_adapter(move |command| match command {
            b"04" => {
                assert!(!cleared, "must not clear the second ECU");
                cleared = true;
                Ok(b"NO DATA\r>".to_vec())
            }
            b"ATRV" if cleared => Ok(b"11.0V\r>".to_vec()),
            _ => vehicle.respond(command),
        });
        let backup = backup_path("abort-after-clear");
        let error = clear_dtcs(&mut adapter, &backup, true, |_| {})
            .unwrap_err()
            .to_string();
        assert!(error.contains("do not retry blindly"));
        assert!(error.contains("ECU 7E8 clear acknowledgment failed"));
        assert!(error.contains("voltage is 11.0 V"));
        std::fs::remove_file(backup).unwrap();
    }
}
