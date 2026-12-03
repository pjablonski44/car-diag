use crate::dashboard::PidLog;
use cd_adapter::{Adapter, CanBus, Protocol, ReadRequest, UdsTarget};
use cd_db::{generic, vehicle::VehicleProfile};
use cd_diag::{
    read::{self, EcuTarget, ProbeResult},
    source, ClearEvent, DTC_CATEGORIES,
};
use cd_transport::{
    connect_tcp, replay_with_commands, scan_ports, RecordingTransport, SerialTransport, Transport,
};
use std::{
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
    process::Command,
    sync::{atomic::AtomicBool, mpsc, Arc},
    time::Duration,
};

type Link = Adapter<Box<dyn Transport>>;
type Answer<T> = Result<T, String>;
const TRANSPORT_TIMEOUT: Duration = Duration::from_millis(150);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Usb,
    Bluetooth,
    Tcp,
    SocketCan,
}

#[derive(Debug)]
pub(crate) enum Endpoint {
    Serial(PathBuf, u32, Kind, bool),
    Bluetooth([u8; 6], u8),
    SocketCan(String, u32),
    Tcp(String),
    Simulator,
    Replay(PathBuf),
    Record(Box<Endpoint>, PathBuf),
    FixedProtocol(Box<Endpoint>, Protocol),
    DefaultBus(Box<Endpoint>, CanBus),
}

impl Endpoint {
    fn underlying(&self) -> &Self {
        match self {
            Self::Record(inner, _) | Self::FixedProtocol(inner, _) | Self::DefaultBus(inner, _) => {
                inner.underlying()
            }
            _ => self,
        }
    }

    fn protocol(&self) -> Option<Protocol> {
        match self {
            Self::Record(inner, _) | Self::DefaultBus(inner, _) => inner.protocol(),
            Self::FixedProtocol(_, protocol) => Some(*protocol),
            _ => None,
        }
    }

    fn bus(&self) -> Option<CanBus> {
        match self {
            Self::Record(inner, _) | Self::FixedProtocol(inner, _) => inner.bus(),
            Self::DefaultBus(_, bus) => Some(*bus),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub(crate) enum Job {
    Scan(Kind),
    Profiles,
    Connect(Endpoint, Option<String>),
    Disconnect,
    Vin,
    Dtcs,
    Clear {
        backup: PathBuf,
    },
    Dashboard(Vec<u8>),
    StartPidLog(PathBuf, Arc<AtomicBool>),
    StopPidLog,
    ImportPidLog(PathBuf),
    Coding(crate::coding::Action),
    Oem(crate::oem::Action, bool),
    Validate(PathBuf),
    DtcsFiltered(usize),
    FreezeFrame {
        index: u8,
        pid: u8,
        filter: Option<(u32, String)>,
    },
    ExportFaults(PathBuf, Vec<DtcRow>),
    LiveBatch(crate::live::Request),
}

#[derive(Debug)]
pub(crate) enum Data {
    Ports(Vec<String>, Vec<String>),
    Profiles(Vec<VehicleProfile>),
    Connected(Vec<String>, ConnectionInfo),
    AdapterReady(Vec<String>, ConnectionInfo),
    ConnectionFailed(Vec<String>, String),
    Disconnected,
    Vin(String),
    Dtcs(Vec<DtcRow>),
    FreezeFrame(Vec<String>),
    FaultReportSaved(PathBuf),
    Clear(ClearReport),
    Live(Vec<String>),
    Dashboard(Vec<crate::dashboard::Sample>),
    PidRecording(bool),
    PidLog(Vec<crate::dashboard::Entry>),
    Coding(crate::coding::Output),
    Validated(String),
    Oem {
        rows: Vec<String>,
        result: Answer<()>,
        reconnected: bool,
        protocol: Option<Protocol>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct ConnectionInfo {
    pub adapter: String,
    pub protocol: Option<Protocol>,
    pub modules: Vec<ModuleObservation>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ModuleObservation {
    pub target: UdsTarget,
    pub status: &'static str,
}

pub(crate) struct Worker {
    pub jobs: mpsc::SyncSender<Job>,
    pub results: mpsc::Receiver<Answer<Data>>,
}

#[derive(Debug)]
pub(crate) struct ClearReport {
    pub details: Vec<String>,
    pub result: Answer<()>,
    pub reconnect_required: bool,
    pub verified: bool,
}

pub(crate) use cd_diag::read::Fault as DtcRow;

impl Worker {
    pub fn start(wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (jobs, input) = mpsc::sync_channel(1);
        let (output, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("car-diag-io".into())
            .spawn(move || {
                let mut session = None;
                while let Ok(job) = input.recv() {
                    if output.send(execute(&mut session, job)).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        Ok(Self { jobs, results })
    }
}

struct Session {
    adapter: Link,
    identity: String,
    modules: Vec<ModuleObservation>,
    protocol: Option<Protocol>,
    replay: bool,
    fixed_protocol: Option<Protocol>,
    pid_log: Option<PidLog>,
}

fn execute(session: &mut Option<Session>, job: Job) -> Answer<Data> {
    match job {
        Job::ExportFaults(path, rows) => {
            read::export_faults(&path, &rows).map_err(|err| err.to_string())?;
            Ok(Data::FaultReportSaved(path))
        }
        Job::ImportPidLog(path) => crate::dashboard::import(&path)
            .map(Data::PidLog)
            .map_err(|err| err.to_string()),
        Job::Validate(path) => {
            let profile = VehicleProfile::load(&path).map_err(|err| err.to_string())?;
            Ok(Data::Validated(format!(
                "Valid vehicle profile: {} ({} ECUs)",
                profile.id,
                profile.ecus.len()
            )))
        }
        Job::Coding(action) => crate::coding::execute(action)
            .map(Data::Coding)
            .map_err(|err| err.to_string()),
        Job::Oem(action, sim) => {
            let link = session
                .as_mut()
                .ok_or("Run a successful connection test first.")?;
            let (mut rows, result) = crate::oem::execute(&mut link.adapter, action, sim);
            let reset = link.adapter.initialize().map(|_| ());
            let reconnected = reset.is_ok();
            let reset = reset.and_then(|_| {
                if let Some(protocol) = link.fixed_protocol {
                    link.adapter.select_standard_protocol(protocol)?;
                }
                link.adapter.detect_protocol()
            });
            match reset {
                Ok(negotiated) => {
                    link.protocol = Some(negotiated.protocol);
                }
                Err(err) => {
                    link.protocol = None;
                    rows.push(format!("Standard OBD unavailable: {err}."));
                }
            }
            let protocol = link.protocol;
            if !reconnected {
                *session = None;
            }
            Ok(Data::Oem {
                rows,
                result,
                reconnected,
                protocol,
            })
        }
        Job::Scan(kind) => {
            let ports = scan_ports().map_err(|err| err.to_string())?;
            let hints =
                if kind == Kind::Bluetooth && !ports.iter().any(|p| p.starts_with("/dev/rfcomm")) {
                    vec![bluetooth_hint()]
                } else {
                    Vec::new()
                };
            Ok(Data::Ports(ports, hints))
        }
        Job::Profiles => {
            let mut profiles = VehicleProfile::installed().map_err(|err| err.to_string())?;
            profiles.insert(
                0,
                VehicleProfile::load_named("simulator").map_err(|err| err.to_string())?,
            );
            Ok(Data::Profiles(profiles))
        }
        Job::Connect(endpoint, profile) => {
            *session = None;
            let profile = profile
                .as_deref()
                .map(VehicleProfile::load_named)
                .transpose()
                .map_err(|err| format!("Could not load the selected vehicle profile: {err}"))?;
            let mut details = Vec::new();
            match connect(endpoint, profile.as_ref(), &mut details) {
                Ok(connected) => {
                    let standard_obd = connected.protocol.is_some();
                    let info = ConnectionInfo {
                        adapter: connected.identity.clone(),
                        protocol: connected.protocol,
                        modules: connected.modules.clone(),
                    };
                    *session = Some(connected);
                    Ok(if standard_obd {
                        Data::Connected(details, info)
                    } else {
                        Data::AdapterReady(details, info)
                    })
                }
                Err(error) => Ok(Data::ConnectionFailed(details, error)),
            }
        }
        Job::Disconnect => {
            *session = None;
            Ok(Data::Disconnected)
        }
        job => {
            let link = session
                .as_mut()
                .ok_or("Run a successful connection test first.")?;
            if link.protocol.is_none() && !matches!(job, Job::StopPidLog) {
                return Err("Standard OBD is unavailable; OEM diagnostics can still use the initialized adapter.".into());
            }
            match job {
                Job::Vin => vin(link).map(Data::Vin),
                Job::Dtcs => dtcs(link).map(Data::Dtcs),
                Job::DtcsFiltered(category) => read_dtcs(link, Some(category)).map(Data::Dtcs),
                Job::FreezeFrame { index, pid, filter } => {
                    let mut frames = read::freeze_frames(&mut link.adapter, index, pid)
                        .map_err(|err| err.to_string())?;
                    if let Some((source, code)) = filter {
                        frames.retain(|frame| frame.source == source && frame.code == code);
                    }
                    Ok(Data::FreezeFrame(read::freeze_frame_lines(
                        &frames, index, pid,
                    )))
                }
                Job::StartPidLog(path, stop) => {
                    link.pid_log = Some(PidLog::open(&path, stop).map_err(|err| err.to_string())?);
                    Ok(Data::PidRecording(true))
                }
                Job::StopPidLog => {
                    link.pid_log = None;
                    Ok(Data::PidRecording(false))
                }
                Job::Dashboard(pids) => {
                    let mut samples = Vec::with_capacity(pids.len());
                    for pid in pids {
                        let log_file = link.pid_log.as_mut().and_then(PidLog::active_file);
                        let sample = crate::dashboard::read_sample(&mut link.adapter, pid);
                        if let Some(file) = log_file {
                            crate::dashboard::record(file, std::slice::from_ref(&sample))
                                .map_err(|err| format!("Could not append PID log: {err}"))?;
                        }
                        samples.push(sample);
                    }
                    Ok(Data::Dashboard(samples))
                }
                Job::LiveBatch(request) => crate::live::run(
                    &mut link.adapter,
                    request,
                    link.replay,
                    link.pid_log.as_mut(),
                )
                .map(Data::Live)
                .map_err(|err| err.to_string()),
                Job::Clear { backup } => {
                    if link.replay || link.protocol == Some(Protocol::SocketCan11Bit) {
                        return Err(
                            "DTC clearing is unavailable in replay and SocketCAN modes.".into()
                        );
                    }
                    let mut details = Vec::new();
                    let mut session_uncertain = false;
                    let mut verified = false;
                    let result = cd_diag::clear_dtcs(&mut link.adapter, &backup, true, |event| {
                        details.push(match event {
                            ClearEvent::EvidenceSaved => format!("Evidence saved to {}", backup.display()),
                            ClearEvent::NoTargets => "No stored or pending codes to clear. Permanent codes clear after their monitor passes.".into(),
                            ClearEvent::BeforeWrite => {
                                session_uncertain = true;
                                "Safety checks passed; attempting the clear.".into()
                            }
                            ClearEvent::Acknowledged(id) => format!("{} acknowledged the clear.", source(Some(id))),
                            ClearEvent::Verified => {
                                verified = true;
                                "Stored and pending readback verified.".into()
                            }
                            ClearEvent::AddressRestoreFailed => {
                                session_uncertain = true;
                                "Could not restore functional addressing.".into()
                            }
                        });
                    }).map_err(|err| err.to_string());
                    let reconnect_required = result.is_err() && session_uncertain;
                    if reconnect_required {
                        *session = None;
                    }
                    Ok(Data::Clear(ClearReport {
                        details,
                        result,
                        reconnect_required,
                        verified,
                    }))
                }
                _ => unreachable!(),
            }
        }
    }
}

fn connect(
    endpoint: Endpoint,
    profile: Option<&VehicleProfile>,
    details: &mut Vec<String>,
) -> Answer<Session> {
    if let Endpoint::Replay(path) = endpoint.underlying() {
        let file = File::open(path).map_err(|err| err.to_string())?;
        let (transport, commands) =
            replay_with_commands(BufReader::new(file)).map_err(|err| err.to_string())?;
        return start_replay(Box::new(transport), &commands, details);
    }
    let transport = open_transport(&endpoint)?;
    test_connection(transport, &endpoint, profile, details)
}

fn start_replay(
    transport: Box<dyn Transport>,
    commands: &[Vec<u8>],
    details: &mut Vec<String>,
) -> Answer<Session> {
    let mut adapter = Adapter::new(transport, COMMAND_TIMEOUT);
    let identity = adapter
        .initialize()
        .map_err(|err| format!("Could not replay adapter initialization: {err}"))?;
    details.push(format!("Replayed adapter: {}", identity.ati));
    let mut next = commands
        .iter()
        .map(Vec::as_slice)
        .skip_while(|command| *command != b"STI")
        .skip(1)
        .peekable();
    if next.peek() == Some(&b"STP33".as_slice()) || next.peek() == Some(&b"STP53".as_slice()) {
        let bus = if next.next() == Some(b"STP53") {
            CanBus::MsCan
        } else {
            CanBus::HsCan
        };
        if next.next() != Some(b"STPR") {
            return Err("Expected STN protocol readback in connection setup trace.".into());
        }
        adapter.select_stn_bus(bus).map_err(|err| err.to_string())?;
        adapter.initialize().map_err(|err| err.to_string())?;
        while next.next().is_some_and(|command| command != b"STI") {}
    }
    let connection_test = next.peek() == Some(&b"ATRV".as_slice());
    if connection_test {
        next.next();
        let _ = adapter.voltage();
    }
    let mut lookahead = next.clone();
    let cli_bitrate = matches!(
        (lookahead.next(), lookahead.next(), lookahead.next()),
        (
            Some(b"ATM0"),
            Some(b"ATTP6" | b"ATTP8"),
            Some(b"ATM0" | b"STP33" | b"STP53")
        )
    );
    let fixed_protocol = match next.peek().copied() {
        Some(b"ATM0") if connection_test || cli_bitrate => match next.nth(1) {
            Some(b"ATTP1") => Some(Protocol::J1850Pwm),
            Some(b"ATTP2") => Some(Protocol::J1850Vpw),
            Some(b"ATTP3") => Some(Protocol::Iso9141),
            Some(b"ATTP4") => Some(Protocol::KwpSlow),
            Some(b"ATTP5") => Some(Protocol::KwpFast),
            Some(b"ATTP6") => Some(Protocol::Can11Bit500),
            Some(b"ATTP7") => Some(Protocol::Can29Bit500),
            Some(b"ATTP8") => Some(Protocol::Can11Bit250),
            Some(b"ATTP9") => Some(Protocol::Can29Bit250),
            _ => {
                return Err(
                    "Expected protocol selection after ATM0 in connection setup trace.".into(),
                )
            }
        },
        _ => None,
    };
    if let Some(protocol) = fixed_protocol {
        adapter
            .select_standard_protocol(protocol)
            .map_err(|err| err.to_string())?;
    }
    let protocol = if next.peek() == Some(&b"0100".as_slice()) {
        let protocol = adapter
            .detect_protocol()
            .map_err(|err| format!("Could not replay protocol detection: {err}"))?
            .protocol;
        details.push(format!("Replayed vehicle protocol: {protocol:?}"));
        if connection_test {
            let remaining = next.skip(2).skip_while(|command| {
                matches!(*command, b"ATCAF1" | b"ATH1" | b"ATCRA" | b"ATCFC1")
            });
            replay_probes(&mut adapter, remaining, details)?;
        }
        Some(protocol)
    } else {
        None
    };
    Ok(Session {
        adapter,
        identity: identity.ati,
        modules: Vec::new(),
        protocol,
        replay: true,
        fixed_protocol,
        pid_log: None,
    })
}

fn replay_probes(
    adapter: &mut Link,
    mut commands: impl Iterator<Item = impl AsRef<[u8]>>,
    details: &mut Vec<String>,
) -> Answer<()> {
    if commands
        .next()
        .is_none_or(|command| command.as_ref() != b"0100")
    {
        return Ok(());
    }
    let _ = adapter.read_only().query(ReadRequest::Live(0));
    while let Some(command) = commands.next() {
        let Some(id) = command
            .as_ref()
            .strip_prefix(b"ATSH")
            .and_then(|id| std::str::from_utf8(id).ok())
            .and_then(|id| u32::from_str_radix(id, 16).ok())
        else {
            break;
        };
        adapter.set_header(id).map_err(|err| err.to_string())?;
        if id == 0x7df {
            break;
        }
        if commands
            .next()
            .is_none_or(|command| command.as_ref() != b"0100")
        {
            return Err("Expected a read-only PID 00 probe in the connection trace.".into());
        }
        if let Ok(replies) = adapter.read_only().query(ReadRequest::Live(0)) {
            details.extend(
                replies
                    .into_iter()
                    .map(|reply| format!("Replayed probe reply: {}", source(reply.source))),
            );
        }
    }
    Ok(())
}

fn open_transport(endpoint: &Endpoint) -> Answer<Box<dyn Transport>> {
    let transport: Box<dyn Transport> = match endpoint {
        Endpoint::Serial(path, baud, kind, _) => Box::new(SerialTransport::open(path, *baud, TRANSPORT_TIMEOUT)
            .map_err(|err| serial_hint(path, *kind, &err))?),
        Endpoint::Tcp(address) => Box::new(connect_tcp(address.as_str(), TRANSPORT_TIMEOUT)
            .map_err(|err| format!("Could not connect to {address}: {err}. Join the adapter's Wi-Fi and check its host and port in the manual."))?),
        #[cfg(target_os = "linux")]
        Endpoint::Bluetooth(mac, channel) => Box::new(cd_transport::rfcomm::Rfcomm::connect(*mac, *channel, COMMAND_TIMEOUT, TRANSPORT_TIMEOUT)
            .map_err(|err| format!("Could not open Bluetooth RFCOMM channel {channel}: {err}. Pair the adapter first and confirm its SPP channel."))?),
        #[cfg(not(target_os = "linux"))]
        Endpoint::Bluetooth(_, _) => return Err("Direct Bluetooth RFCOMM is supported on Linux only.".into()),
        #[cfg(target_os = "linux")]
        Endpoint::SocketCan(interface, _) => Box::new(cd_transport::isotp::IsoTp::open(interface, Duration::from_secs(1))
            .map_err(|err| format!("Could not open SocketCAN interface {interface}: {err}. Configure the Linux CAN interface and bring it up first."))?),
        #[cfg(not(target_os = "linux"))]
        Endpoint::SocketCan(_, _) => return Err("SocketCAN is supported on Linux only.".into()),
        Endpoint::Simulator => Box::new(cd_sim::Vehicle::default().stationary(true).transport()),
        Endpoint::Replay(_) => unreachable!("Replay uses its own startup"),
        Endpoint::Record(inner, path) => Box::new(RecordingTransport::new(open_transport(inner)?, cd_diag::new_private_file(path).map_err(|err| err.to_string())?)),
        Endpoint::FixedProtocol(inner, _) | Endpoint::DefaultBus(inner, _) => return open_transport(inner),
    };
    Ok(transport)
}

fn test_connection(
    transport: Box<dyn Transport>,
    endpoint: &Endpoint,
    profile: Option<&VehicleProfile>,
    details: &mut Vec<String>,
) -> Answer<Session> {
    let mut adapter = Adapter::new(transport, COMMAND_TIMEOUT);
    if let Endpoint::SocketCan(interface, bitrate) = endpoint.underlying() {
        details.push(format!(
            "SocketCAN {interface} · expected {bitrate} bit/s (configured by Linux)."
        ));
    }
    let identity = match endpoint.underlying() {
        Endpoint::Serial(path, baud, kind, auto) => {
            let initialization = if *auto {
                adapter.initialize_serial(*baud)
            } else {
                adapter.initialize().map(|identity| (identity, *baud))
            };
            let (identity, working_baud) = initialization.map_err(|err| {
                let mut steps = format!("Adapter did not initialize on {}: {err}. Check the adapter's power, close other diagnostics apps, and enter the baud from its manual.", path.display());
                if let Some(holder) = port_service(path) { steps.push_str(&format!(" {holder} currently holds this port.")); }
                if *kind == Kind::Bluetooth { steps.push_str(&format!(" {}", bluetooth_hint())); }
                steps
            })?;
            details.push(if working_baud == *baud {
                format!("Serial link at {working_baud} baud.")
            } else {
                format!("Baud fallback succeeded at {working_baud}; enter that rate next time.")
            });
            identity
        }
        _ => adapter.initialize().map_err(|err| {
            format!("Adapter did not initialize: {err}. Check the connection and adapter power.")
        })?,
    };
    details.push(format!("Adapter: {}", identity.ati));
    if let Some(sti) = identity.sti {
        details.push(format!("STN identity: {sti}"));
    }
    if let Some(bus) = endpoint.bus() {
        adapter.select_stn_bus(bus).map_err(|err| err.to_string())?;
        adapter.initialize().map_err(|err| err.to_string())?;
        details.push(format!("STN default for physical diagnostics: {bus}."));
    }
    details.push(match adapter.voltage() {
        Ok(volts) => format!("Adapter supply: {volts:.1} V"),
        Err(err) => format!("Adapter supply measurement unavailable: {err}"),
    });
    let fixed_protocol = endpoint.protocol();
    if let Some(protocol) = fixed_protocol {
        adapter
            .select_standard_protocol(protocol)
            .map_err(|err| format!("Could not select {protocol:?}: {err}"))?;
    }
    let protocol = match adapter.detect_protocol() {
        Ok(detected) => detected.protocol,
        Err(err) => {
            details.push(format!("Vehicle protocol could not be confirmed: {err}. Check ignition, OBD plug seating, and vehicle compatibility. OEM diagnostics remain available."));
            adapter.initialize().map_err(|err| err.to_string())?;
            if let Some(protocol) = fixed_protocol {
                adapter
                    .select_standard_protocol(protocol)
                    .map_err(|err| err.to_string())?;
            }
            return Ok(Session {
                adapter,
                identity: identity.ati,
                modules: Vec::new(),
                protocol: None,
                replay: false,
                fixed_protocol,
                pid_log: None,
            });
        }
    };
    if fixed_protocol.is_some_and(|fixed| fixed != protocol) {
        return Err(format!(
            "Adapter negotiated {protocol:?} instead of the selected protocol."
        ));
    }
    details.push(format!("Vehicle protocol: {protocol:?}"));
    let targets: Vec<_> = profile
        .into_iter()
        .flat_map(|profile| &profile.ecus)
        .map(|ecu| EcuTarget::from_profile(ecu, endpoint.bus().unwrap_or(CanBus::HsCan)))
        .collect();
    let mut modules = Vec::new();
    read::probe(&mut adapter, protocol, &targets, |event| {
        details.push(match event {
            ProbeResult::Functional(id) => format!("Responded: {} (functional OBD)", source(id)),
            ProbeResult::PhysicalUnsupported => {
                "Named physical probes are only available for 11-bit CAN profiles.".into()
            }
            ProbeResult::MsCanSkipped(target) => format!(
                "Not probed: {} (MS-CAN; use an explicit bus probe below)",
                target.name,
            ),
            ProbeResult::Physical { target, result } => {
                modules.push(ModuleObservation {
                    target: target.address(),
                    status: match &result {
                        Ok(true) => "Responding",
                        Ok(false) => "Not confirmed",
                        Err(_) => "Probe failed",
                    },
                });
                match result {
                    Ok(true) => format!("Responded: {} ({:03X})", target.name, target.response_id),
                    Ok(false) => format!(
                        "Not confirmed: {} (no matching reply; not proof of a fault)",
                        target.name
                    ),
                    Err(err) => format!("Probe failed: {} ({err})", target.name),
                }
            }
        })
    })
    .map_err(|err| err.to_string())?;
    if targets.is_empty() {
        details.push(
            "Select a matching vehicle profile to test named modules such as PCM, TCM, and ABS."
                .into(),
        );
    }
    Ok(Session {
        adapter,
        identity: identity.ati,
        modules,
        protocol: Some(protocol),
        replay: matches!(endpoint.underlying(), Endpoint::Replay(_)),
        fixed_protocol,
        pid_log: None,
    })
}

fn vin(link: &mut Session) -> Answer<String> {
    if link
        .protocol
        .and_then(Protocol::standard_can_id_width)
        .is_none()
    {
        return Err("VIN decoding currently requires CAN.".into());
    }
    let mut vins: Vec<_> = read::vin(&mut link.adapter)
        .map_err(|err| err.to_string())?
        .into_iter()
        .filter_map(|reply| reply.value.ok())
        .collect();
    vins.sort();
    vins.dedup();
    match vins.len() {
        0 => Err("No valid VIN reply (Mode 09 PID 02). Select a profile manually.".into()),
        1 => Ok(vins.remove(0)),
        _ => Err(
            "ECUs reported different VINs; verify the vehicle and select a profile manually."
                .into(),
        ),
    }
}

fn dtcs(link: &mut Session) -> Answer<Vec<DtcRow>> {
    read_dtcs(link, None)
}

fn read_dtcs(link: &mut Session, selected: Option<usize>) -> Answer<Vec<DtcRow>> {
    let categories = selected.map_or(&DTC_CATEGORIES[..], |index| &DTC_CATEGORIES[index..=index]);
    read::faults(
        &mut link.adapter,
        link.protocol.ok_or("Standard OBD is unavailable.")?,
        categories,
    )
    .map_err(|err| err.to_string())
}

pub(crate) fn format_pid(pid: u8, value: Result<Vec<u8>, String>) -> String {
    match value {
        Ok(bytes) => match generic().pid(pid) {
            Some(definition) => definition.decode(&bytes).map_or_else(
                || "Reply too short for definition".into(),
                |values| {
                    values
                        .iter()
                        .map(|value| format!("{} = {:.2} {}", value.label, value.value, value.unit))
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            ),
            None => format!("{bytes:02X?} (no generic definition)"),
        },
        Err(err) => err,
    }
}

fn serial_hint(path: &Path, kind: Kind, err: &io::Error) -> String {
    let mut details = format!("Could not open {}: {err}.", path.display());
    if err.kind() == io::ErrorKind::PermissionDenied {
        let groups = Command::new("id")
            .arg("-Gn")
            .output()
            .ok()
            .filter(|out| out.status.success());
        let missing_dialout = groups.is_some_and(|out| {
            !String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .any(|group| group == "dialout")
        });
        if missing_dialout {
            details.push_str(" This session is not in dialout. If the device is owned by dialout, run sudo usermod -aG dialout \"$USER\", then log out and back in.");
        } else {
            details.push_str(
                " Check the owner and group shown by ls -l and the adapter's Ubuntu device rules.",
            );
        }
    }
    if let Some(holder) = port_service(path) {
        details.push_str(&format!(" {holder} currently holds this port. Follow the adapter guide to release the interface safely."));
    } else {
        details.push_str(" Close other diagnostics apps, check the cable, then scan again. A busy service may not be visible to your user.");
    }
    if kind == Kind::Bluetooth {
        details.push_str(&format!(" {}", bluetooth_hint()));
    }
    details
}

fn port_service(path: &Path) -> Option<&'static str> {
    let path = path.canonicalize().ok()?;
    let holders = Command::new("fuser").arg(path).output().ok()?;
    for pid in String::from_utf8_lossy(&holders.stdout)
        .split_whitespace()
        .filter(|pid| pid.bytes().all(|b| b.is_ascii_digit()))
    {
        let Ok(name) = std::fs::read_to_string(format!("/proc/{pid}/comm")) else {
            continue;
        };
        match name.trim() {
            "ModemManager" => return Some("ModemManager"),
            "brltty" => return Some("brltty"),
            _ => {}
        }
    }
    None
}

fn bluetooth_hint() -> String {
    let paired = Command::new("bluetoothctl")
        .args(["devices", "Paired"])
        .output()
        .ok()
        .filter(|out| out.status.success());
    if paired.is_some_and(|out| {
        !String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|line| line.starts_with("Device "))
    }) {
        return "BlueZ reports no paired devices. 1. Pair the SPP adapter in Ubuntu Bluetooth Settings. 2. Follow the vendor instructions to expose a serial device. 3. Scan again.".into();
    }
    "No usable RFCOMM connection. 1. Verify the adapter is paired in Ubuntu Bluetooth Settings. 2. Expose its SPP serial port using vendor instructions. 3. Scan again or use USB.".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn oem_keeps_explicit_250_kbit_when_functional_detection_fails() {
        let commands = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&commands);
        let mut vehicle = cd_sim::Vehicle::default();
        let transport = cd_transport::MemoryTransport::new(move |command: &[u8]| {
            seen.lock().unwrap().push(command.to_vec());
            if command == b"0100" {
                Ok(b"NO DATA\r>".to_vec())
            } else {
                vehicle.respond(command)
            }
        });
        let endpoint =
            Endpoint::FixedProtocol(Box::new(Endpoint::Simulator), Protocol::Can11Bit250);
        let mut session =
            Some(test_connection(Box::new(transport), &endpoint, None, &mut Vec::new()).unwrap());
        assert!(session.as_ref().unwrap().protocol.is_none());
        let action = crate::oem::Action::Overlay {
            selector: concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../cd-diag/tests/addressing-overlay.json"
            )
            .into(),
            ecu: "can29".into(),
            did: 0xf1a0,
        };
        assert!(matches!(
            execute(&mut session, Job::Oem(action, true)),
            Ok(Data::Oem { result: Ok(()), .. })
        ));
        let commands = commands.lock().unwrap();
        assert!(commands.iter().any(|command| command == b"ATTP9"));
        assert!(!commands.iter().any(|command| command == b"ATTP7"));
    }

    #[test]
    fn stopping_during_a_batch_read_logs_only_through_that_read() {
        let path = std::env::temp_dir().join(format!(
            "car-diag-batch-stop-{}-{}.jsonl",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let stop_from_gui = Arc::clone(&stop);
        let mut vehicle = cd_sim::Vehicle::default();
        let mut reads = 0;
        let transport = cd_transport::MemoryTransport::new(move |command: &[u8]| {
            if command == b"010D" {
                reads += 1;
                if reads == 2 {
                    stop_from_gui.store(true, Ordering::Relaxed);
                }
            }
            vehicle.respond(command)
        });
        let mut session = Some(
            test_connection(
                Box::new(transport),
                &Endpoint::Simulator,
                None,
                &mut Vec::new(),
            )
            .unwrap(),
        );
        execute(&mut session, Job::StartPidLog(path.clone(), stop)).unwrap();
        let batch = execute(
            &mut session,
            Job::LiveBatch(crate::live::Request {
                pids: vec![0x0d],
                samples: 4,
                interval_ms: 0,
                speed_path: None,
            }),
        )
        .unwrap();
        assert!(
            matches!(batch, Data::Live(rows) if rows.iter().any(|row| row.starts_with("Sample 4")))
        );
        execute(&mut session, Job::StopPidLog).unwrap();
        let log = crate::dashboard::import(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(log.len(), 2);
    }

    #[test]
    fn recording_contains_batch_samples_and_subsequent_polls() {
        let path = std::env::temp_dir().join(format!(
            "car-diag-batch-{}-{}.jsonl",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut session = None;
        execute(&mut session, Job::Connect(Endpoint::Simulator, None)).unwrap();
        execute(
            &mut session,
            Job::StartPidLog(path.clone(), Arc::new(AtomicBool::new(false))),
        )
        .unwrap();
        execute(
            &mut session,
            Job::LiveBatch(crate::live::Request {
                pids: vec![0x0d],
                samples: 2,
                interval_ms: 0,
                speed_path: None,
            }),
        )
        .unwrap();
        execute(&mut session, Job::Dashboard(vec![0x0c])).unwrap();
        execute(&mut session, Job::StopPidLog).unwrap();
        let log = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(log.lines().count(), 4);
        assert_eq!(log.matches("\"pid\":13").count(), 2);
        assert_eq!(log.matches("\"pid\":12").count(), 1);
    }

    #[test]
    fn replay_consumes_the_recorded_startup_and_leaves_the_live_request() {
        for option in [None, Some(None), Some(Some(Protocol::Can11Bit500))] {
            let mut trace = Vec::new();
            let mut recorded = Adapter::new(
                RecordingTransport::new(cd_sim::Vehicle::default().transport(), &mut trace),
                COMMAND_TIMEOUT,
            );
            recorded.initialize().unwrap();
            if let Some(protocol) = option {
                recorded.voltage().unwrap();
                if let Some(protocol) = protocol {
                    recorded.select_standard_protocol(protocol).unwrap();
                }
            }
            let protocol = recorded.detect_protocol().unwrap().protocol;
            if option.is_some() {
                let profile = VehicleProfile::load_named("simulator").unwrap();
                let targets: Vec<_> = profile
                    .ecus
                    .iter()
                    .map(|ecu| EcuTarget::from_profile(ecu, CanBus::HsCan))
                    .collect();
                read::probe(&mut recorded, protocol, &targets, |_| {}).unwrap();
            }
            assert!(!read::pid(&mut recorded, 0x0c).unwrap().is_empty());
            drop(recorded);
            let (transport, commands) = replay_with_commands(trace.as_slice()).unwrap();
            let mut session =
                Some(start_replay(Box::new(transport), &commands, &mut Vec::new()).unwrap());
            assert!(
                matches!(execute(&mut session, Job::Dashboard(vec![0x0c])), Ok(Data::Dashboard(samples)) if samples[0].rows.iter().any(|row| row.contains("rpm")))
            );
        }
    }

    #[test]
    fn simulator_oem_recipe_keeps_standard_obd_usable() {
        let mut session = None;
        execute(&mut session, Job::Connect(Endpoint::Simulator, None)).unwrap();
        let action = crate::oem::Action::Recipe {
            selector: "vw-golf-2015".into(),
            name: "lambda-fuel-use".into(),
            samples: 1,
            interval_ms: 0,
        };
        let report = execute(&mut session, Job::Oem(action, true)).unwrap();
        assert!(
            matches!(report, Data::Oem { rows, result: Ok(()), reconnected: true, .. }
            if rows.iter().any(|row| row.contains("outside range"))
            && rows.iter().any(|row| row.contains("unverified")))
        );
        assert!(matches!(
            execute(&mut session, Job::Dtcs),
            Ok(Data::Dtcs(_))
        ));
    }

    #[test]
    fn failed_protocol_detection_preserves_initialized_adapter_details() {
        let mut vehicle = cd_sim::Vehicle::default();
        let transport = cd_transport::MemoryTransport::new(move |command: &[u8]| {
            if command == b"0100" {
                Ok(b"NO DATA\r>".to_vec())
            } else {
                vehicle.respond(command)
            }
        });
        let mut details = Vec::new();
        let result = test_connection(
            Box::new(transport),
            &Endpoint::Simulator,
            None,
            &mut details,
        );
        let mut session = Some(result.unwrap());
        assert!(session.as_ref().unwrap().protocol.is_none());
        assert!(
            matches!(execute(&mut session, Job::Dtcs), Err(error) if error.contains("Standard OBD is unavailable"))
        );
        let action = crate::oem::Action::Direct {
            target: cd_adapter::UdsTarget {
                bus: CanBus::HsCan,
                request_id: 0x7e0,
                response_id: 0x7e8,
                addressing: Default::default(),
            },
            did: 0xf190,
        };
        assert!(matches!(
            execute(&mut session, Job::Oem(action, true)),
            Ok(Data::Oem {
                result: Ok(()),
                reconnected: true,
                protocol: None,
                ..
            })
        ));
        assert!(details.iter().any(|line| line.starts_with("Adapter:")));
        assert!(details
            .iter()
            .any(|line| line.starts_with("Adapter supply:")));
        assert!(!details
            .iter()
            .any(|line| line.starts_with("Vehicle protocol:")));
    }

    #[test]
    fn simulator_worker_keeps_refused_session_and_verifies_clear_with_evidence() {
        let worker = Worker::start(|| {}).unwrap();
        let run = |job| {
            worker.jobs.send(job).unwrap();
            worker
                .results
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap()
        };
        assert!(matches!(
            run(Job::Connect(Endpoint::Simulator, None)),
            Data::Connected(..)
        ));

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let backup =
            std::env::temp_dir().join(format!("car-diag-gui-{}-{stamp}.txt", std::process::id()));
        std::fs::write(&backup, "existing evidence").unwrap();
        let Data::Clear(refused) = run(Job::Clear {
            backup: backup.clone(),
        }) else {
            panic!("Expected a refused clear report");
        };
        let existing = std::fs::read_to_string(&backup).unwrap();
        std::fs::remove_file(&backup).unwrap();
        assert_eq!(existing, "existing evidence");
        assert!(refused.result.is_err() && !refused.reconnect_required && !refused.verified);
        assert!(
            matches!(run(Job::Dtcs), Data::Dtcs(rows) if rows.iter().any(|row| row.code.as_deref() == Some("P0300")))
        );

        let Data::Clear(cleared) = run(Job::Clear {
            backup: backup.clone(),
        }) else {
            panic!("Expected a successful clear report");
        };
        let evidence = std::fs::read_to_string(&backup).unwrap();
        std::fs::remove_file(&backup).unwrap();
        assert!(cleared.result.is_ok() && cleared.verified && !cleared.reconnect_required);
        assert!(evidence.contains("P0300") && evidence.contains("P0133"));
        for ecu in ["7E8", "7E9"] {
            for mode in ["Stored", "Pending"] {
                assert!(
                    evidence.contains(&format!("Verified no {mode} emissions DTCs on ECU {ecu}"))
                );
            }
        }
        assert!(matches!(run(Job::Dtcs), Data::Dtcs(rows)
            if rows.iter().any(|row| row.permanent && row.code.as_deref() == Some("P0420"))
                && rows.iter().filter(|row| !row.permanent).all(|row| row.description == "No codes reported")));
    }

    #[test]
    fn freeze_frame_requires_a_matching_trigger_and_export_does_not_clear() {
        let mut session = None;
        execute(&mut session, Job::Connect(Endpoint::Simulator, None)).unwrap();
        for (source, code, expected) in [
            (0x7e8, "P0171", "2200.00 rpm"),
            (0x7e8, "P0300", "no attributable"),
            (0x7e9, "P0171", "no attributable"),
        ] {
            assert!(matches!(
                execute(&mut session, Job::FreezeFrame { index: 0, pid: 0x0c, filter: Some((source, code.into())) }),
                Ok(Data::FreezeFrame(rows)) if rows.iter().any(|row| row.contains(expected))
            ));
        }
        let Data::Dtcs(rows) = execute(&mut session, Job::Dtcs).unwrap() else {
            panic!("Expected faults")
        };
        let path =
            std::env::temp_dir().join(format!("car-diag-fault-report-{}.txt", std::process::id()));
        execute(&mut session, Job::ExportFaults(path.clone(), rows.clone())).unwrap();
        assert!(execute(&mut session, Job::ExportFaults(path.clone(), rows)).is_err());
        assert!(std::fs::read_to_string(&path).unwrap().contains("P0171"));
        std::fs::remove_file(path).unwrap();
        assert!(
            matches!(execute(&mut session, Job::Dtcs), Ok(Data::Dtcs(rows)) if rows.iter().any(|row| row.code.as_deref() == Some("P0171")))
        );
    }

    #[test]
    fn replays_cli_oem_trace_with_and_without_explicit_bitrate() {
        let selector = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cd-diag/tests/addressing-overlay.json"
        );
        let overlay = cd_diag::oem::load_overlay(selector, true).unwrap();
        let (target, _) = cd_diag::oem::read_target(&overlay, "can29", 0xf1a0, true).unwrap();
        for fixed in [
            Some(Protocol::Can11Bit250),
            Some(Protocol::Can11Bit500),
            None,
        ] {
            let mut trace = Vec::new();
            let mut recorded = Adapter::new(
                RecordingTransport::new(cd_sim::Vehicle::default().transport(), &mut trace),
                COMMAND_TIMEOUT,
            );
            recorded.initialize().unwrap();
            if let Some(protocol) = fixed {
                recorded.select_standard_protocol(protocol).unwrap();
            }
            assert_eq!(
                recorded.uds(target).unwrap().read_did(0xf1a0).unwrap(),
                [1, 2, 3, 4]
            );
            drop(recorded);

            let (transport, commands) = replay_with_commands(trace.as_slice()).unwrap();
            assert!(!commands
                .iter()
                .any(|command| command == b"ATRV" || command == b"0100"));
            let mut session =
                Some(start_replay(Box::new(transport), &commands, &mut Vec::new()).unwrap());
            let action = crate::oem::Action::Overlay {
                selector: selector.into(),
                ecu: "can29".into(),
                did: 0xf1a0,
            };
            let report = execute(&mut session, Job::Oem(action, true)).unwrap();
            let Data::Oem { result, rows, .. } = report else {
                panic!("Expected OEM report");
            };
            assert_eq!(result, Ok(()), "{fixed:?}");
            assert!(rows.iter().any(|row| row == "Synthetic value: 772 V"));
        }
    }

    #[test]
    fn replays_standalone_cli_freeze_frame_without_any_dtc_reads() {
        let mut trace = Vec::new();
        let mut recorded = Adapter::new(
            RecordingTransport::new(cd_sim::Vehicle::default().transport(), &mut trace),
            COMMAND_TIMEOUT,
        );
        recorded.initialize().unwrap();
        recorded.detect_protocol().unwrap();
        read::freeze_frames(&mut recorded, 0, 0x0c).unwrap();
        drop(recorded);

        let (transport, commands) = replay_with_commands(trace.as_slice()).unwrap();
        let mut session =
            Some(start_replay(Box::new(transport), &commands, &mut Vec::new()).unwrap());
        assert!(matches!(
            execute(&mut session, Job::FreezeFrame { index: 0, pid: 0x0c, filter: None }),
            Ok(Data::FreezeFrame(rows)) if rows.iter().any(|row| row.contains("P0171 · Engine speed: 2200.00 rpm"))
        ));
    }

    #[test]
    fn simulator_jobs_probe_named_ecus_and_read_vin_codes_and_live_pid() {
        let mut session = None;
        let ready = execute(
            &mut session,
            Job::Connect(Endpoint::Simulator, Some("simulator".into())),
        )
        .unwrap();
        let Data::Connected(rows, info) = ready else {
            panic!("Expected a connected simulator")
        };
        assert_eq!(info.modules.len(), 3);
        assert!(info
            .modules
            .iter()
            .all(|module| module.status == "Responding"));
        for ecu in ["PCM", "TCM", "ABS"] {
            assert!(
                rows.iter()
                    .any(|row| row.starts_with("Responded:") && row.contains(ecu)),
                "{rows:?}"
            );
        }
        assert!(
            matches!(execute(&mut session, Job::Vin), Ok(Data::Vin(vin)) if vin == "JTJHY7AX0D4100001")
        );
        assert!(
            matches!(execute(&mut session, Job::Dtcs), Ok(Data::Dtcs(rows)) if rows.iter().any(|row| row.code.as_deref() == Some("P0300")))
        );
        assert!(
            matches!(execute(&mut session, Job::Dashboard(vec![0x0c])), Ok(Data::Dashboard(samples)) if samples.iter().any(|sample| sample.rows.iter().any(|row| row.contains("rpm"))))
        );
    }
}
