use cd_adapter::{Adapter, Protocol, ReadRequest};
use cd_db::vehicle::VehicleProfile;
use cd_diag::read::{self, EcuTarget, ProbeResult};
use cd_diag::{clear_dtcs, new_private_file, source, ClearEvent, DTC_CATEGORIES};
use cd_protocol::Mode;
use cd_transport::{
    connect_tcp, replay, scan_ports, RecordingTransport, SerialTransport, Transport,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::{
    error::Error,
    fs::File,
    io::{BufReader, Write},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

mod coding;
mod oem;
mod tpms;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(
    version,
    about = "Linux OBD-II diagnostics for ELM327/STN adapters",
    after_help = "Adapter setup and troubleshooting: https://github.com/pjablonski44/car-diag/blob/main/docs/ADAPTER_SETUP.md"
)]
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
    /// List local serial ports for USB or an existing Bluetooth Classic serial connection.
    ScanPorts,
    Tpms {
        #[command(subcommand)]
        action: tpms::Action,
    },
    /// Read data from one explicitly addressed UDS ECU.
    Uds {
        #[command(subcommand)]
        action: oem::UdsAction,
    },
    /// Sample a data-driven diagnostic recipe without modifying the vehicle.
    Recipe {
        #[command(subcommand)]
        action: oem::RecipeAction,
    },
    /// List and exercise reversible coding procedures in the simulator.
    Coding {
        #[command(subcommand)]
        action: coding::Action,
    },
    /// Check the adapter and vehicle connection without sending vehicle writes.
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
    /// Export a new read-only emissions DTC report; does not clear codes.
    Export {
        #[arg(long, value_enum, default_value_t = Category::All)]
        category: Category,
        #[arg(long)]
        output: PathBuf,
    },
    /// Read an attributable generic emissions freeze frame.
    FreezeFrame {
        #[arg(long, default_value_t = 0)]
        frame: u8,
        #[arg(long, default_value = "0C", value_parser = parse_pid)]
        pid: u8,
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
    if let Command::Coding { action } = args.command {
        return coding::run(action, args.sim, args.trace.as_deref());
    }
    if let Command::Tpms { action } = args.command {
        if let tpms::Action::Ids { action } = action {
            return coding::run_ids(action, args.sim, args.trace.as_deref());
        }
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
    let oem = match &args.command {
        Command::Uds { action } => Some(oem::Run::read(action, args.sim)?),
        Command::Recipe { action } => Some(oem::Run::recipe(action, args.sim)?),
        _ => None,
    };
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
    if let Some(oem) = oem {
        return oem.execute(&mut adapter);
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
        Command::Dtc { action: DtcAction::Export { category, output } } => {
            let faults = read::faults(&mut adapter, protocol, categories(category))?;
            read::export_faults(&output, &faults).map_err(|err| err.to_string())?;
            println!("Saved report: {}", output.display());
            Ok(())
        }
        Command::Dtc { action: DtcAction::FreezeFrame { frame, pid } } => {
            let frames = read::freeze_frames(&mut adapter, frame, pid)?;
            for line in read::freeze_frame_lines(&frames, frame, pid) {
                println!("{line}");
            }
            Ok(())
        }
        Command::Dtc {
            action: DtcAction::Clear { backup, confirm },
        } => clear_dtcs(&mut adapter, &backup, confirm, |event| match event {
            ClearEvent::EvidenceSaved => {
                println!("Saved pre-clear evidence to {}", backup.display());
                println!("Permanent DTCs are not erased by Mode 04; the vehicle clears them only after the corresponding monitor passes.");
            }
            ClearEvent::NoTargets => println!("No stored or pending emissions DTCs reported; no write sent."),
            ClearEvent::BeforeWrite => println!("Warning: Mode 04 can erase freeze frames and reset emissions readiness. The backup is diagnostic evidence, not a restore file."),
            ClearEvent::Acknowledged(id) => println!("Clear acknowledged by {}", source(Some(id))),
            ClearEvent::Verified => println!("Verified: no stored emissions DTCs or pending DTCs on the targeted ECUs."),
            ClearEvent::AddressRestoreFailed => {}
        }).map_err(|err| -> Box<dyn Error> { err }),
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
        Command::ScanPorts | Command::ValidateVehicle { .. } | Command::Tpms { .. }
        | Command::Uds { .. } | Command::Recipe { .. } | Command::Coding { .. } => {
            unreachable!()
        }
    }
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
            .map(|ecu| {
                (
                    ecu.request_id,
                    ecu.response_id,
                    ecu.name.clone(),
                    ecu.bus.unwrap_or_default(),
                )
            })
            .collect()
    } else {
        (0x7e0..=0x7e7)
            .map(|id| {
                (
                    id,
                    id + 8,
                    format!("emissions address {id:03X}"),
                    cd_db::vehicle::Bus::HsCan,
                )
            })
            .collect()
    };
    let targets: Vec<_> = candidates
        .iter()
        .map(|(request_id, response_id, name, bus)| EcuTarget {
            name,
            bus: *bus,
            request_id: *request_id,
            response_id: *response_id,
        })
        .collect();
    read::probe(adapter, protocol, &targets, |event| match event {
        ProbeResult::Functional(id) => println!("OK functional OBD reply from {}", source(id)),
        ProbeResult::PhysicalUnsupported => println!("Physical ECU probes require a matching addressing profile for this protocol."),
        ProbeResult::MsCanSkipped(target) => println!("NOT PROBED {}: the emissions connection test only probes HS-CAN; use uds read for an explicit MS-CAN target.", target.name),
        ProbeResult::Physical { target, result } => {
            let label = target.name;
            match result {
                Ok(true) => println!("OK {label}: {:03X} replied to read-only probe", target.response_id),
                Ok(false) if target.request_id == 0x7df => println!("NOT CONFIRMED {label}: 7DF is a functional broadcast, not a physical address"),
                Ok(false) => println!("NOT CONFIRMED {label}: no matching reply (module may be absent or use different diagnostics)"),
                Err(err) => println!("FAIL {label}: {err}"),
            }
        }
    }).map_err(|err| -> Box<dyn Error> { err })
}

fn categories(category: Category) -> &'static [(Mode, ReadRequest, &'static str)] {
    match category {
        Category::All => &DTC_CATEGORIES,
        Category::Stored => &DTC_CATEGORIES[..1],
        Category::Pending => &DTC_CATEGORIES[1..2],
        Category::Permanent => &DTC_CATEGORIES[2..],
    }
}

fn read_dtcs(
    adapter: &mut Adapter<Box<dyn Transport>>,
    protocol: Protocol,
    category: Category,
) -> Result<()> {
    let mut usable = false;
    for &(mode, request, label) in categories(category) {
        let replies = read::dtcs(adapter, mode, request, protocol)?;
        if replies.is_empty() {
            println!("{label}: no reply (not equivalent to zero codes)");
        }
        for reply in replies {
            let location = source(reply.source);
            let codes = match reply.value {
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
            let responses = read::pid(adapter, pid)?;
            if responses.is_empty() {
                println!("PID {pid:02X}: no reply / unsupported");
            }
            for response in responses {
                let location = source(response.source);
                let data = match response.value {
                    Ok(data) => data,
                    Err(err) => {
                        println!("{location} PID {pid:02X}: {err}");
                        continue;
                    }
                };
                if let (0x0d, false, [kmh], Some(file)) = (
                    pid,
                    speed_recorded,
                    data.as_slice(),
                    speed_log.as_deref_mut(),
                ) {
                    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
                    writeln!(file, "{:.3},{kmh}", now.as_secs_f64())?;
                    speed_recorded = true;
                }
                if let Some(metadata) = metadata {
                    let decoded = metadata
                        .decode(&data)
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
mod parity;

#[cfg(test)]
mod tests {
    use super::*;
    use cd_transport::MemoryTransport;
    use std::io;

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
    fn connection_does_not_send_a_physical_probe_to_ms_can_addresses() {
        let mut vehicle = cd_sim::Vehicle::default();
        let mut adapter = test_adapter(move |command| {
            assert_ne!(
                command, b"ATSH760",
                "MS-CAN target must not be probed on HS-CAN"
            );
            vehicle.respond(command)
        });
        let mut profile = VehicleProfile::load_named("simulator").unwrap();
        profile.ecus.truncate(1);
        profile.ecus[0].bus = Some(cd_db::vehicle::Bus::MsCan);
        profile.ecus[0].request_id = 0x760;
        profile.ecus[0].response_id = 0x768;
        test_connection(&mut adapter, Protocol::Can11Bit500, Some(&profile)).unwrap();
    }
}
