use cd_adapter::{Adapter, Error, ReadRequest};
use cd_sim::{Fault, Personality, Vehicle};
use cd_transport::{RecordingTransport, TraceExchange};
use std::{
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

const SIM_TIMEOUT: Duration = Duration::from_millis(250);

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_car-diag-cli"))
        .args(args)
        .output()
        .unwrap()
}

fn output(result: Output) -> String {
    assert!(
        result.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn artifact(name: &str) -> std::path::PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "car-diag-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn help_points_to_adapter_setup() {
    let help = output(cli(&["--help"]));
    assert!(help.contains("docs/ADAPTER_SETUP.md"));
    assert!(help.contains("connect-test"));
}

#[test]
fn bundled_oem_dids_and_recipes_work_in_simulation() {
    for overlay in cd_db::overlay::bundled() {
        for ecu in &overlay.ecus {
            for did in &ecu.dids {
                let number = format!("{:04X}", did.did);
                let reply = output(cli(&[
                    "--sim",
                    "uds",
                    "read",
                    &number,
                    "--overlay",
                    &overlay.id,
                    "--ecu",
                    &ecu.id,
                ]));
                assert!(reply.contains("unverified") && reply.contains(&did.source));
                for field in &did.fields {
                    assert!(reply.contains(&field.label));
                }
            }
        }
        for recipe in &overlay.recipes {
            let reply = output(cli(&[
                "--sim",
                "recipe",
                "run",
                &recipe.id,
                "--samples",
                "2",
                "--interval-ms",
                "0",
            ]));
            assert!(reply.contains("Sample 2") && !reply.contains("unavailable"));
            assert_eq!(reply.matches("expected ").count(), 2 * recipe.watches.len());
        }
    }
}

#[test]
fn uds_routes_to_ms_can_and_refuses_simulator_overlays_without_sim_flag() {
    let reply = output(cli(&[
        "--sim",
        "uds",
        "read",
        "E300",
        "--bus",
        "ms-can",
        "--request-id",
        "760",
        "--response-id",
        "768",
    ]));
    assert!(reply.contains("MS-CAN 768 DID E300: [2A]"));

    let refused = cli(&[
        "uds",
        "read",
        "E120",
        "--overlay",
        "lexus-lx570-2013",
        "--ecu",
        "tpms",
    ]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("unverified simulator-only overlay"));
}

#[test]
fn overlay_cli_reads_addressed_dids_only_with_simulation_enabled() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cd-diag/tests/addressing-overlay.json"
    );
    for (ecu, did, address) in [
        ("can29", "F1A0", "18DAF110"),
        ("isotp", "F1A1", "607"),
        ("combined", "F1A2", "18DAF111"),
    ] {
        let args = ["uds", "read", did, "--overlay", path, "--ecu", ecu];
        let reply = output(cli(&[&["--sim"][..], &args].concat()));
        assert!(reply.contains(&format!("HS-CAN {address} DID {did}: [01, 02, 03, 04]")));
        assert!(reply.contains("Synthetic value: 772 V"));
        let refused = cli(&args);
        assert!(!refused.status.success());
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("unverified simulator-only overlay")
        );
    }
}

#[test]
fn cli_addressed_overlay_honors_250_kbit_without_functional_obd() {
    let overlay = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cd-diag/tests/addressing-overlay.json"
    );
    let path = artifact("addressed-can250.jsonl");
    let reply = output(cli(&[
        "--sim",
        "--trace",
        path.to_str().unwrap(),
        "uds",
        "read",
        "F1A0",
        "--overlay",
        overlay,
        "--ecu",
        "can29",
        "--can-bitrate",
        "250000",
    ]));
    let trace = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(reply.contains("HS-CAN 18DAF110 DID F1A0:"));
    let commands: Vec<_> = trace
        .lines()
        .map(|line| {
            let exchange: TraceExchange = serde_json::from_str(line).unwrap();
            exchange.command
        })
        .collect();
    assert!(commands
        .windows(2)
        .any(|pair| pair[0] == b"ATM0\r" && pair[1] == b"ATTP9\r"));
    assert!(!commands.iter().any(|command| command == b"ATSP7\r"
        || command == b"ATSP9\r"
        || command == b"ATTP7\r"
        || command == b"0100\r"));
}

#[test]
fn simulator_cli_basics() {
    assert_eq!(
        output(cli(&["scan-ports", "--sim"])).trim(),
        "sim://stn1170"
    );
    let conn = output(cli(&["--sim", "connect-test"]));
    for value in [
        "OK adapter:",
        "12.6 V",
        "Can11Bit500",
        "PCM: 7E8",
        "TCM: 7E9",
        "ABS: 7B8",
    ] {
        assert!(conn.contains(value), "{conn}");
    }
    let dtcs = output(cli(&["--sim", "dtc", "read"]));
    assert!(dtcs.contains("Stored ECU 7E8: P0171"));
    assert!(dtcs.contains("Stored ECU 7E9: P0711"));
    assert!(dtcs.contains("Pending ECU 7E8: P0133"));
    assert!(dtcs.contains("Permanent ECU 7E8: P0420"));
    let live = output(cli(&[
        "--sim",
        "live",
        "0C",
        "0D",
        "24",
        "--samples",
        "2",
        "--interval-ms",
        "0",
    ]));
    assert_eq!(live.matches("Engine speed").count(), 2);
    assert!(live.contains("Vehicle speed"));
    assert!(live.contains("Equivalence ratio"));
}

#[test]
fn connect_test_trace_is_read_only_and_replays() {
    let trace = artifact("trace.jsonl");
    let path = trace.to_str().unwrap();
    output(cli(&["--sim", "--trace", path, "connect-test"]));
    let file = std::fs::read_to_string(&trace).unwrap();
    let commands: Vec<_> = file
        .lines()
        .map(|line| {
            let exchange: TraceExchange = serde_json::from_str(line).unwrap();
            String::from_utf8(exchange.command).unwrap()
        })
        .collect();
    assert_eq!(
        commands,
        [
            "ATZ\r",
            "ATE0\r",
            "ATL0\r",
            "ATS1\r",
            "ATH0\r",
            "ATSP0\r",
            "ATI\r",
            "STI\r",
            "ATRV\r",
            "0100\r",
            "ATDPN\r",
            "ATCAF1\r",
            "ATH1\r",
            "ATCRA\r",
            "ATCFC1\r",
            "0100\r",
            "ATSH7E0\r",
            "0100\r",
            "ATSH7E1\r",
            "0100\r",
            "ATSH7B0\r",
            "0100\r",
            "ATSH7DF\r",
        ]
    );
    assert!(output(cli(&[
        "--replay",
        path,
        "connect-test",
        "--vehicle",
        "simulator"
    ]))
    .contains("ABS: 7B8"));
    std::fs::remove_file(trace).unwrap();
}

#[test]
fn mode04_requires_confirmation_and_backup_then_verifies() {
    let backup = artifact("backup.txt");
    let path = backup.to_str().unwrap();
    let missing = cli(&["--sim", "dtc", "clear", "--backup", path]);
    assert!(!missing.status.success());
    assert!(!backup.exists());
    let result = output(cli(&[
        "--sim",
        "dtc",
        "clear",
        "--confirm",
        "--backup",
        path,
    ]));
    assert!(result.contains("Verified: no stored emissions DTCs"));
    assert!(result.contains("only after the corresponding monitor passes"));
    let evidence = std::fs::read_to_string(&backup).unwrap();
    for entry in [
        "P0171",
        "P0711",
        "P0420",
        "Readiness",
        "Freeze frame",
        "not restorable",
    ] {
        assert!(evidence.contains(entry), "{evidence}");
    }
    let duplicate = cli(&["--sim", "dtc", "clear", "--confirm", "--backup", path]);
    assert!(!duplicate.status.success());
    assert!(!String::from_utf8_lossy(&duplicate.stdout).contains("Clear acknowledged"));
    std::fs::remove_file(backup).unwrap();
}

#[test]
fn typed_read_requests_cannot_emit_write_modes() {
    let mut trace = Vec::new();
    {
        let transport = RecordingTransport::new(Vehicle::default().transport(), &mut trace);
        let mut adapter = Adapter::new(transport, SIM_TIMEOUT);
        adapter.initialize().unwrap();
        adapter.detect_protocol().unwrap();
        assert!(adapter.expect_dtc_clear(false).is_none());
        let mut session = adapter.read_only();
        for request in [
            ReadRequest::Live(0x0c),
            ReadRequest::FreezeFrame {
                pid: 0x0c,
                index: 0,
            },
            ReadRequest::StoredDtcs,
            ReadRequest::PendingDtcs,
            ReadRequest::PermanentDtcs,
            ReadRequest::VehicleInfo(2),
            ReadRequest::UdsData(0xf190),
            ReadRequest::UdsDtcs(0xff),
        ] {
            session.query(request).unwrap();
        }
    }
    let commands: Vec<_> = std::str::from_utf8(&trace)
        .unwrap()
        .lines()
        .map(|line| {
            let exchange: TraceExchange = serde_json::from_str(line).unwrap();
            String::from_utf8(exchange.command).unwrap()
        })
        .filter(|command| command.as_bytes()[0].is_ascii_digit())
        .collect();
    assert_eq!(
        commands,
        [
            "0100\r", "010C\r", "020C00\r", "03\r", "07\r", "0A\r", "0902\r", "22F190\r",
            "1902FF\r"
        ]
    );
}

#[test]
fn typed_uds_read_session_only_emits_read_sids_and_non_programming_sessions() {
    let mut trace = Vec::new();
    {
        let transport = RecordingTransport::new(Vehicle::default().transport(), &mut trace);
        let mut adapter = Adapter::new(transport, SIM_TIMEOUT);
        adapter.initialize().unwrap();
        let mut read = adapter
            .uds(cd_adapter::UdsTarget {
                bus: cd_adapter::CanBus::HsCan,
                request_id: 0x7e0,
                response_id: 0x7e8,
                addressing: Default::default(),
            })
            .unwrap();
        read.set_session(cd_protocol::uds::Session::Extended)
            .unwrap();
        read.read_did(0xf190).unwrap();
        read.read_dtcs(0xff).unwrap();
        read.tester_present().unwrap();
        read.set_session(cd_protocol::uds::Session::Default)
            .unwrap();
    }
    let commands: Vec<_> = std::str::from_utf8(&trace)
        .unwrap()
        .lines()
        .map(|line| {
            let exchange: TraceExchange = serde_json::from_str(line).unwrap();
            String::from_utf8(exchange.command).unwrap()
        })
        .filter(|command| !command.starts_with("AT") && !command.starts_with("STP"))
        .collect();
    assert_eq!(
        commands,
        ["STI\r", "1003\r", "22F190\r", "1902FF\r", "3E00\r", "1001\r"]
    );
    assert!(!std::str::from_utf8(&trace).unwrap().lines().any(|line| {
        let exchange: TraceExchange = serde_json::from_str(line).unwrap();
        exchange.command.starts_with(b"STPX")
    }));
}

#[test]
fn coding_dry_run_ignores_unusable_hardware_and_creates_no_evidence() {
    let adapter = artifact("adapter");
    let backup = artifact("preview.json");
    let trace = artifact("preview.trace");
    let params = [
        "--serial",
        adapter.to_str().unwrap(),
        "--trace",
        trace.to_str().unwrap(),
        "coding",
        "write",
        "auto-lock",
        "--overlay",
        "lexus-lx570-2013",
        "--value",
        "off",
        "--backup",
        backup.to_str().unwrap(),
    ];
    let mut dry_run = params.to_vec();
    dry_run.push("--dry-run");
    assert!(output(cli(&dry_run)).contains("no transport opened, no commands sent"));
    let refused = cli(&params);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("real hardware is disabled"));
    assert!(!backup.exists() && !trace.exists());
}

#[test]
fn coding_dry_run_validates_supplied_paths_without_changing_files() {
    let state = artifact("preview-state.json");
    let trace = artifact("preview-paths.trace");
    let backup = artifact("preview-paths.json");
    let [state_path, backup_path, trace_path] =
        [&state, &backup, &trace].map(|p| p.to_str().unwrap());
    let run = |backup, mode| {
        cli(&[
            "--sim",
            "--trace",
            trace_path,
            "coding",
            "write",
            "auto-lock",
            "--overlay",
            "lexus-lx570-2013",
            "--value",
            "off",
            "--state",
            state_path,
            "--backup",
            backup,
            mode,
        ])
    };
    let preview = |backup| run(backup, "--dry-run");
    let reject = |result: Output, message: &str| {
        assert!(!result.status.success());
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(message), "{stderr}");
    };
    reject(preview(backup_path), "simulator state does not exist");
    assert!(!state.exists());
    output(cli(&["--sim", "coding", "init", "--state", state_path]));
    let original = std::fs::read(&state).unwrap();
    let trailing_slash = format!("{backup_path}/");
    let trailing_dot = format!("{backup_path}/.");
    let missing_parent = format!("{backup_path}/child.json");
    for mode in ["--dry-run", "--confirm"] {
        reject(run(&trailing_slash, mode), "trailing slash");
        reject(run(&trailing_dot, mode), "trailing slash");
        reject(run(&missing_parent, mode), "cannot resolve parent");
    }
    reject(preview(state_path), "same file");
    reject(preview(trace_path), "must be distinct");
    std::fs::write(&backup, b"existing backup").unwrap();
    reject(preview(backup_path), "evidence path already exists");
    assert_eq!(std::fs::read(&backup).unwrap(), b"existing backup");
    std::fs::remove_file(&backup).unwrap();
    assert!(output(preview(backup_path)).contains("no transport opened"));
    assert_eq!(std::fs::read(&state).unwrap(), original);
    assert!(!backup.exists() && !trace.exists());
    std::fs::remove_file(state).unwrap();
}

#[test]
fn coding_persists_tpms_ranking_ids_and_restores_the_saved_bank() {
    let csv = artifact("ranked.csv");
    let state = artifact("coding-state.json");
    let backup = artifact("coding.json");
    let undo = artifact("undo.json");
    let trace = artifact("coding.trace");
    let undo_trace = artifact("undo.trace");
    let paths = [&csv, &state, &backup, &undo, &trace, &undo_trace].map(|p| p.to_str().unwrap());
    let [csv_path, state_path, backup_path, undo_path, trace_path, undo_trace_path] = paths;
    output(cli(&[
        "--sim", "tpms", "sniff", "--wheels", "5", "--export", csv_path,
    ]));
    let read_args = [
        "--sim",
        "tpms",
        "ids",
        "read",
        "--set",
        "alternate",
        "--state",
        state_path,
    ];
    let missing = cli(&read_args);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("simulator state does not exist"));
    let missing = cli(&[
        "--sim",
        "coding",
        "read",
        "auto-lock",
        "--overlay",
        "lexus-lx570-2013",
        "--state",
        state_path,
    ]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("simulator state does not exist"));
    assert!(!state.exists());
    output(cli(&["--sim", "coding", "init", "--state", state_path]));
    let initial = output(cli(&read_args));
    let written = output(cli(&[
        "--sim",
        "--trace",
        trace_path,
        "tpms",
        "ids",
        "write",
        "--set",
        "alternate",
        "--from",
        csv_path,
        "--backup",
        backup_path,
        "--state",
        state_path,
        "--confirm",
    ]));
    assert!(written.contains("Readback verified"));
    let read = output(cli(&read_args));
    assert!(read.contains("00A1B205"));
    assert_ne!(initial, read);
    let restore_args = [
        "--sim",
        "--trace",
        undo_trace_path,
        "coding",
        "restore",
        backup_path,
        "--backup",
        undo_path,
        "--state",
        state_path,
        "--confirm",
    ];
    let missing_state = artifact("missing-restore-state.json");
    let mut missing_restore_args = restore_args;
    let state_index = missing_restore_args
        .iter()
        .position(|arg| *arg == "--state")
        .unwrap()
        + 1;
    missing_restore_args[state_index] = missing_state.to_str().unwrap();
    let missing = cli(&missing_restore_args);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("simulator state does not exist"));
    assert!(!missing_state.exists());
    assert!(!undo.exists() && !undo_trace.exists());
    let old_state = std::fs::read(&state).unwrap();
    assert!(!cli(&["--sim", "coding", "init", "--state", state_path])
        .status
        .success());
    assert_eq!(std::fs::read(&state).unwrap(), old_state);
    output(cli(&restore_args));
    assert_eq!(initial, output(cli(&read_args)));
    for path in [&csv, &state, &backup, &undo, &trace, &undo_trace] {
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn simulator_faults_and_clone_behavior() {
    for fault in [Fault::NoData, Fault::BufferFull, Fault::LowVoltageReset] {
        let mut adapter = Adapter::new(
            Vehicle::new(Personality::Stn1170, Some(fault)).transport(),
            SIM_TIMEOUT,
        );
        adapter.initialize().unwrap();
        assert!(adapter.detect_protocol().is_err());
    }
    let mut adapter = Adapter::new(
        Vehicle::new(Personality::ElmClone, Some(Fault::TruncatedVin)).transport(),
        SIM_TIMEOUT,
    );
    assert!(adapter.initialize().unwrap().sti.is_none());
    adapter.detect_protocol().unwrap();
    assert!(!adapter.capabilities().can_rx_filter);
    assert!(matches!(
        adapter.read_only().query(ReadRequest::VehicleInfo(2)),
        Err(Error::Malformed(_))
    ));
    let mut adapter = Adapter::new(
        Vehicle::new(Personality::Stn1170, Some(Fault::ResponsePending)).transport(),
        SIM_TIMEOUT,
    );
    adapter.initialize().unwrap();
    adapter.detect_protocol().unwrap();
    assert_eq!(
        adapter
            .read_only()
            .query(ReadRequest::UdsData(0xf190))
            .unwrap()[0]
            .data,
        [0x7f, 0x22, 0x78]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn simulator_through_serial_pty() {
    use cd_transport::SerialTransport;
    use std::{
        io::{Read, Write},
        os::fd::AsRawFd,
    };
    let pty = nix::pty::openpty(None, None).unwrap();
    let path = std::fs::read_link(format!("/proc/self/fd/{}", pty.slave.as_raw_fd())).unwrap();
    let transport = SerialTransport::open(&path, 38400, Duration::from_millis(50)).unwrap();
    let server = std::thread::spawn(move || {
        let mut master = std::fs::File::from(pty.master);
        let mut vehicle = Vehicle::default();
        let mut command = Vec::new();
        let mut finished = false;
        while !finished {
            let mut byte = [0; 1];
            master.read_exact(&mut byte).unwrap();
            if byte == *b"\r" {
                finished = command == b"0902";
                master
                    .write_all(&vehicle.respond(&command).unwrap())
                    .unwrap();
                command.clear();
            } else {
                command.push(byte[0]);
            }
        }
        master
    });
    let mut adapter = Adapter::new(transport, SIM_TIMEOUT);
    assert!(adapter.initialize_serial(38400).unwrap().0.sti.is_some());
    adapter.detect_protocol().unwrap();
    let replies = adapter
        .read_only()
        .query(ReadRequest::VehicleInfo(2))
        .unwrap();
    assert_eq!(
        cd_protocol::obd::can_vin(&replies[0].data),
        Ok("JTJHY7AX0D4100001")
    );
    server.join().unwrap();
}

#[test]
#[ignore = "requires a connected vehicle and CARDIAG_PORT"]
fn read_only_hardware() {
    let path = std::env::var("CARDIAG_PORT").unwrap();
    assert!(output(cli(&["--serial", &path, "connect-test"])).contains("OK functional OBD reply"));
}
