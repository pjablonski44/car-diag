use cd_adapter::{Adapter, Error as AdapterError, Protocol, ReadRequest, Response};
use cd_db::vehicle::VehicleProfile;
use cd_protocol::{obd, Mode};
use cd_transport::{
    connect_tcp, replay, scan_ports, RecordingTransport, SerialTransport, Transport,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::{
    error::Error,
    fs::{File, OpenOptions},
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

mod tpms;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(version, about = "Linux OBD-II diagnostics for ELM327/STN adapters")]
struct Args {
    #[arg(long, global = true, conflicts_with_all = ["serial", "tcp", "replay"])]
    sim: bool,
    #[arg(long, global = true, conflicts_with_all = ["tcp", "replay"])]
    serial: Option<PathBuf>,
    #[arg(long, global = true, conflicts_with = "replay")]
    tcp: Option<String>,
    #[arg(long, global = true, default_value_t = 38400)]
    baud: u32,
    #[arg(long, global = true, conflicts_with = "trace")]
    replay: Option<PathBuf>,
    #[arg(long, global = true)]
    trace: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    ScanPorts,
    Tpms {
        #[command(subcommand)]
        action: tpms::Action,
    },
    ConnectTest {
        /// Profile name from the user vehicle directory (11-bit CAN only).
        #[arg(long)]
        vehicle: Option<String>,
    },
    ValidateVehicle {
        path: PathBuf,
    },
    Dtc {
        #[command(subcommand)]
        action: DtcAction,
    },
    Live {
        #[arg(required = true, value_parser = parse_pid)]
        pids: Vec<u8>,
        #[arg(long, default_value = "1", value_parser = clap::value_parser!(u16).range(1..))]
        samples: u16,
        #[arg(long, default_value_t = 500)]
        interval_ms: u64,
        /// Write a timestamped PID 0D speed CSV for TPMS correlation.
        #[arg(long)]
        speed_log: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum DtcAction {
    Read {
        #[arg(long, value_enum, default_value_t = Category::All)]
        category: Category,
    },
    /// Clear emissions DTCs and reset readiness; cannot restore them from the backup.
    Clear {
        /// Confirm that you intend to erase emissions DTCs, freeze frames and readiness state.
        #[arg(long)]
        confirm: bool,
        /// Save a new backup file before any clear request is sent.
        #[arg(long)]
        backup: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Category {
    All,
    Stored,
    Pending,
    Permanent,
}

const TRANSPORT_TIMEOUT: Duration = Duration::from_millis(150);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);

fn main() {
    if let Err(err) = run(Args::parse()) {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}

fn run(args: Args) -> Result<()> {
    if let Command::Tpms { action } = args.command {
        if args.serial.is_some()
            || args.tcp.is_some()
            || args.replay.is_some()
            || args.trace.is_some()
        {
            return Err("TPMS is independent of the OBD link; run live 0D --speed-log PATH alongside it for speed correlation".into());
        }
        return tpms::run(action, args.sim);
    }
    if let Command::ValidateVehicle { path } = &args.command {
        let profile = VehicleProfile::load(path)?;
        println!(
            "Valid vehicle profile: {} ({} ECUs)",
            profile.id,
            profile.ecus.len()
        );
        return Ok(());
    }
    if matches!(args.command, Command::ScanPorts) {
        if args.sim {
            println!("sim://stn1170");
        } else {
            let ports = scan_ports()?;
            if ports.is_empty() {
                println!("No serial adapters found.");
            }
            for port in ports {
                println!("{port}");
            }
        }
        return Ok(());
    }

    if let Command::Live {
        pids,
        speed_log: Some(_),
        ..
    } = &args.command
    {
        if !pids.contains(&0x0d) || args.replay.is_some() {
            return Err(
                "--speed-log requires a current live stream including PID 0D (not replay)".into(),
            );
        }
    }
    let clear = match &args.command {
        Command::Dtc {
            action: DtcAction::Clear { confirm: false, .. },
        } => {
            return Err("Mode 04 erases emissions DTCs, may erase freeze frames and resets readiness monitors. To proceed add --confirm and --backup PATH.".into());
        }
        Command::Dtc {
            action: DtcAction::Clear { .. },
        } => true,
        _ => false,
    };
    if clear && args.replay.is_some() {
        return Err("DTC clearing is unavailable in replay mode".into());
    }
    let connect_test = matches!(args.command, Command::ConnectTest { .. });
    let profile = match &args.command {
        Command::ConnectTest { vehicle: Some(id) } => {
            if id == "simulator" && !args.sim && args.replay.is_none() {
                return Err("simulator profile cannot be used on real hardware".into());
            }
            Some(VehicleProfile::load_named(id)?)
        }
        Command::ConnectTest { .. } if args.sim => Some(VehicleProfile::load_named("simulator")?),
        _ => None,
    };
    let transport = match open_transport(&args, clear) {
        Ok(transport) => transport,
        Err(err) => {
            if connect_test {
                println!("FAIL transport: {err}");
            }
            return Err(err);
        }
    };
    let mut adapter = Adapter::new(transport, COMMAND_TIMEOUT);
    let identity = if args.serial.is_some() {
        adapter
            .initialize_serial(args.baud)
            .map(|(identity, baud)| {
                if connect_test {
                    println!("OK serial link: {baud} baud");
                }
                identity
            })
    } else {
        adapter.initialize()
    };
    let identity = match identity {
        Ok(identity) => identity,
        Err(err) => {
            if connect_test {
                println!("FAIL adapter: {err}");
            }
            return Err(err.into());
        }
    };
    if args.sim {
        println!("Mode: simulator (no vehicle connection)");
    }
    if args.replay.is_some() {
        println!("Mode: transcript replay (no vehicle connection)");
    }
    if connect_test {
        println!("OK adapter: {}", identity.ati);
        if let Some(sti) = identity.sti {
            println!("OK STN identity: {sti}");
        }
        match adapter.voltage() {
            Ok(volts) => println!("OK adapter supply: {volts:.1} V"),
            Err(err) => println!("FAIL adapter supply measurement: {err}"),
        }
    }
    let protocol = match adapter.detect_protocol() {
        Ok(negotiated) => {
            if connect_test {
                println!("OK protocol: {:?}", negotiated.protocol);
            }
            negotiated.protocol
        }
        Err(err) => {
            if connect_test {
                println!("FAIL vehicle/protocol: {err}");
                println!("Check ignition, adapter power and vehicle OBD-II compatibility.");
            }
            return Err(err.into());
        }
    };
    match args.command {
        Command::ConnectTest { .. } => test_connection(&mut adapter, protocol, profile.as_ref()),
        Command::Dtc {
            action: DtcAction::Read { category },
        } => read_dtcs(&mut adapter, protocol, category),
        Command::Dtc {
            action: DtcAction::Clear { backup, .. },
        } => clear_dtcs(&mut adapter, &backup, protocol),
        Command::Live {
            pids,
            samples,
            interval_ms,
            speed_log,
        } => {
            let mut speed_log = speed_log.as_deref().map(new_private_file).transpose()?;
            if let Some(file) = &mut speed_log {
                writeln!(file, "timestamp_unix_s,speed_kmh")?;
            }
            read_live(
                &mut adapter,
                &pids,
                samples,
                interval_ms,
                speed_log.as_mut(),
            )
        }
        Command::ScanPorts | Command::ValidateVehicle { .. } | Command::Tpms { .. } => {
            unreachable!()
        }
    }
}

fn new_private_file(path: &Path) -> io::Result<File> {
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

fn open_transport(args: &Args, stationary: bool) -> Result<Box<dyn Transport>> {
    let transport: Box<dyn Transport> = if args.sim {
        Box::new(
            cd_sim::Vehicle::default()
                .stationary(stationary)
                .transport(),
        )
    } else if let Some(path) = &args.serial {
        Box::new(SerialTransport::open(path, args.baud, TRANSPORT_TIMEOUT)?)
    } else if let Some(endpoint) = &args.tcp {
        Box::new(connect_tcp(endpoint.as_str(), TRANSPORT_TIMEOUT)?)
    } else if let Some(path) = &args.replay {
        Box::new(replay(BufReader::new(File::open(path)?))?)
    } else {
        return Err("select --sim, --serial PATH (USB or an existing Bluetooth SPP device), --tcp HOST:PORT or --replay PATH".into());
    };
    if let Some(path) = &args.trace {
        Ok(Box::new(RecordingTransport::new(
            transport,
            new_private_file(path)?,
        )))
    } else {
        Ok(transport)
    }
}

fn test_connection(
    adapter: &mut Adapter<Box<dyn Transport>>,
    protocol: Protocol,
    profile: Option<&VehicleProfile>,
) -> Result<()> {
    println!("Capabilities: {:?}", adapter.capabilities());
    let responses = adapter.read_only().query(ReadRequest::Live(0))?;
    if !responses.iter().any(supported_pid_reply) {
        return Err("no ECU confirmed a functional Mode 01 PID 00 request".into());
    }
    for response in responses.iter().filter(|reply| supported_pid_reply(reply)) {
        println!("OK functional OBD reply from {}", source(response.source));
    }
    if protocol.standard_can_id_width() != Some(3) {
        println!("Physical ECU probes require a matching addressing profile for this protocol.");
        return Ok(());
    }
    let candidates: Vec<_> = if let Some(profile) = profile {
        println!(
            "Vehicle profile: {} ({})",
            profile.name,
            if profile.verified {
                "verified"
            } else {
                "unverified"
            }
        );
        profile
            .ecus
            .iter()
            .map(|ecu| (ecu.request_id, ecu.response_id, ecu.name.clone()))
            .collect()
    } else {
        (0x7e0..=0x7e7)
            .map(|id| (id, id + 8, format!("emissions address {id:03X}")))
            .collect()
    };
    for (id, rx_id, label) in candidates {
        if id == 0x7df {
            println!(
                "NOT CONFIRMED {label}: 7DF is a functional broadcast, not a physical address"
            );
            continue;
        }
        adapter.set_header(id)?;
        match adapter.read_only().query(ReadRequest::Live(0)) {
            Ok(replies) if replies.iter().any(|r| r.source == Some(rx_id) && supported_pid_reply(r)) =>
                println!("OK {label}: {rx_id:03X} replied to read-only probe"),
            Ok(_) | Err(AdapterError::NoData) => println!("NOT CONFIRMED {label}: no matching reply (module may be absent or use different diagnostics)"),
            Err(err) => println!("FAIL {label}: {err}"),
        }
    }
    adapter.set_header(0x7df)?;
    Ok(())
}

fn supported_pid_reply(response: &Response) -> bool {
    matches!(response.data.as_slice(), [0x41, 0, _, _, _, _])
}

fn categories(category: Category) -> &'static [(Mode, ReadRequest, &'static str)] {
    const ALL: [(Mode, ReadRequest, &str); 3] = [
        (Mode::StoredDtcs, ReadRequest::StoredDtcs, "Stored"),
        (Mode::PendingDtcs, ReadRequest::PendingDtcs, "Pending"),
        (Mode::PermanentDtcs, ReadRequest::PermanentDtcs, "Permanent"),
    ];
    match category {
        Category::All => &ALL,
        Category::Stored => &ALL[..1],
        Category::Pending => &ALL[1..2],
        Category::Permanent => &ALL[2..],
    }
}

fn read_dtcs(
    adapter: &mut Adapter<Box<dyn Transport>>,
    protocol: Protocol,
    category: Category,
) -> Result<()> {
    let mut usable = false;
    for &(mode, request, label) in categories(category) {
        let replies = match adapter.read_only().query(request) {
            Ok(replies) => replies,
            Err(AdapterError::NoData) => {
                println!("{label}: no reply (not equivalent to zero codes)");
                continue;
            }
            Err(err) => return Err(err.into()),
        };
        for reply in replies {
            let location = source(reply.source);
            let codes = match obd::dtcs(
                mode,
                &reply.data,
                protocol.standard_can_id_width().is_some(),
            ) {
                Ok(codes) => codes,
                Err(err) => {
                    println!("{label} {location}: {err}");
                    continue;
                }
            };
            usable = true;
            if codes.is_empty() {
                println!("{label} {location}: no codes");
            }
            for code in codes {
                let description = cd_db::generic().dtc_description(&code).unwrap_or(
                    "No description in the generic database; consult vehicle documentation",
                );
                println!("{label} {location}: {code} — {description}");
            }
        }
    }
    if !usable {
        return Err("no usable DTC response received".into());
    }
    Ok(())
}

fn check_dtc_clear_preconditions(adapter: &mut Adapter<Box<dyn Transport>>) -> Result<f32> {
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

fn clear_dtcs(
    adapter: &mut Adapter<Box<dyn Transport>>,
    backup: &Path,
    protocol: Protocol,
) -> Result<()> {
    if protocol.standard_can_id_width() != Some(3) {
        return Err(
            "DTC clear currently requires 11-bit OBD-II CAN so only backed-up ECUs are addressed"
                .into(),
        );
    }
    let volts = check_dtc_clear_preconditions(adapter)?;
    let directory = open_evidence_parent(backup)?;
    let mut saved = new_private_file(backup)?;
    writeln!(saved, "car-diag OBD-II pre-clear evidence (not restorable)\nProtocol: {protocol:?}\nAdapter voltage: {volts:.1} V")?;
    let mut target_ecus = std::collections::BTreeSet::new();
    let mut stored_backups = std::collections::BTreeSet::new();
    let mut pending_backups = std::collections::BTreeSet::new();
    let mut any_dtc_reply = false;
    for &(mode, request, label) in categories(Category::All) {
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
    println!("Saved pre-clear evidence to {}", backup.display());
    println!("Permanent DTCs are not erased by Mode 04; the vehicle clears them only after the corresponding monitor passes.");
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
        println!("No stored or pending emissions DTCs reported; no write sent.");
        return Ok(());
    }
    println!("Warning: Mode 04 can erase freeze frames and reset emissions readiness. The backup is diagnostic evidence, not a restore file.");
    let mut failures = Vec::new();
    let mut attempted_clear = false;
    let result = (|| -> Result<()> {
        for id in target_ecus {
            writeln!(saved, "Mode 04 planned for {}", source(Some(id)))?;
            saved.sync_all()?;
            adapter.set_header(0x7df)?;
            check_dtc_clear_preconditions(adapter)?;
            adapter.set_header(id - 8)?;
            let location = source(Some(id));
            attempted_clear = true;
            match adapter.expect_dtc_clear(true).unwrap().clear() {
                Ok(replies) if replies.iter().any(|reply| reply.source == Some(id)) => {
                    println!("Clear acknowledged by {location}")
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
            for &(mode, request, label) in &categories(Category::All)[..2] {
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
    if let Err(err) = result {
        if !attempted_clear {
            return Err(err);
        }
        failures.push(err.to_string());
    }
    if !failures.is_empty() {
        return Err(format!(
            "DTC clear was not fully verified; do not retry blindly:\n{}",
            failures.join("\n")
        )
        .into());
    }
    println!("Verified: no stored emissions DTCs or pending DTCs on the targeted ECUs.");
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

fn read_live(
    adapter: &mut Adapter<Box<dyn Transport>>,
    pids: &[u8],
    samples: u16,
    interval_ms: u64,
    mut speed_log: Option<&mut File>,
) -> Result<()> {
    let mut readings = 0;
    for index in 0..samples {
        let mut speed_recorded = false;
        for &pid in pids {
            let metadata = cd_db::generic().pid(pid);
            let responses = match adapter.read_only().query(ReadRequest::Live(pid)) {
                Ok(responses) => responses,
                Err(AdapterError::NoData) => {
                    println!("PID {pid:02X}: no reply / unsupported");
                    continue;
                }
                Err(err) => return Err(err.into()),
            };
            for response in responses {
                let location = source(response.source);
                let data = match obd::pid_response(&obd::live(pid), &response.data) {
                    Ok(data) => data,
                    Err(err) => {
                        println!("{location} PID {pid:02X}: {err}");
                        continue;
                    }
                };
                if let (0x0d, false, [kmh], Some(file)) =
                    (pid, speed_recorded, data, speed_log.as_deref_mut())
                {
                    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
                    writeln!(file, "{:.3},{kmh}", now.as_secs_f64())?;
                    speed_recorded = true;
                }
                if let Some(metadata) = metadata {
                    let decoded = metadata
                        .decode(data)
                        .ok_or("PID reply is too short for its definition")?;
                    let values = decoded
                        .iter()
                        .map(|value| format!("{} = {:.2} {}", value.label, value.value, value.unit))
                        .collect::<Vec<_>>()
                        .join(", ");
                    println!("{location} PID {pid:02X}: {values}");
                } else {
                    println!("{location} PID {pid:02X}: {data:02X?} (no generic definition)");
                }
                readings += 1;
            }
        }
        if index + 1 < samples {
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    if readings == 0 {
        return Err("no requested live PID returned usable data".into());
    }
    Ok(())
}

fn source(id: Option<u32>) -> String {
    match id {
        Some(id @ 0..=0x7ff) => format!("ECU {id:03X}"),
        Some(id) => format!("ECU {id:08X}"),
        None => "unaddressed ECU".into(),
    }
}

fn parse_pid(pid: &str) -> std::result::Result<u8, String> {
    let digits = pid
        .strip_prefix("0x")
        .or_else(|| pid.strip_prefix("0X"))
        .unwrap_or(pid);
    if digits.is_empty() || digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("invalid hexadecimal PID {pid:?} (example: 0C)"));
    }
    u8::from_str_radix(digits, 16).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cd_transport::MemoryTransport;

    fn backup_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("car-diag-cli-{}-{name}", std::process::id()))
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
            let error = clear_dtcs(&mut adapter, &backup, Protocol::Can11Bit500).unwrap_err();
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
        let result = clear_dtcs(&mut adapter, &backup, Protocol::Can11Bit500);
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
        clear_dtcs(&mut adapter, &backup, Protocol::Can11Bit500).unwrap();
        let evidence = std::fs::read_to_string(&backup).unwrap();
        assert!(evidence.contains("Pending ECU 7E9: [\"P0711\"]"));
        assert!(evidence.contains("Permanent ECU 7EA: [\"P0420\"]"));
        assert!(evidence.contains("Mode 04 planned for ECU 7E9"));
        assert!(!evidence.contains("Mode 04 planned for ECU 7EA"));
        assert!(evidence.contains("Verified no Pending emissions DTCs on ECU 7E9"));
        std::fs::remove_file(backup).unwrap();
    }

    #[test]
    fn connection_never_counts_a_functional_reply_as_a_physical_probe() {
        let mut vehicle = cd_sim::Vehicle::default();
        let mut requests = 0;
        let mut adapter = test_adapter(move |command| {
            if command == b"0100" {
                requests += 1;
                assert!(
                    requests <= 2,
                    "one protocol detection and one functional test only"
                );
            }
            vehicle.respond(command)
        });
        let mut profile = VehicleProfile::load_named("simulator").unwrap();
        profile.ecus.truncate(1);
        profile.ecus[0].request_id = 0x7df;
        test_connection(&mut adapter, Protocol::Can11Bit500, Some(&profile)).unwrap();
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
        let error = clear_dtcs(&mut adapter, &backup, Protocol::Can11Bit500).unwrap_err();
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
        let error = clear_dtcs(&mut adapter, &backup, Protocol::Can11Bit500).unwrap_err();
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
        let error = clear_dtcs(&mut adapter, &backup, Protocol::Can11Bit500).unwrap_err();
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
        let error = clear_dtcs(&mut adapter, &backup, Protocol::Can11Bit500)
            .unwrap_err()
            .to_string();
        assert!(error.contains("do not retry blindly"));
        assert!(error.contains("ECU 7E8 clear acknowledgment failed"));
        assert!(error.contains("voltage is 11.0 V"));
        std::fs::remove_file(backup).unwrap();
    }
}
