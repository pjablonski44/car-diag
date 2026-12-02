use crate::worker::{Data, Endpoint, Job, Kind, Worker};
use cd_db::vehicle::VehicleProfile;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Screen {
    #[default]
    Connection,
    Vehicle,
    Dtcs,
    Live,
    Help,
    Tpms,
    Coding,
    Oem,
}

impl Screen {
    pub const ALL: [Self; 8] = [
        Self::Connection,
        Self::Vehicle,
        Self::Dtcs,
        Self::Live,
        Self::Help,
        Self::Tpms,
        Self::Coding,
        Self::Oem,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Connection => "Connection wizard",
            Self::Vehicle => "Vehicle selection",
            Self::Dtcs => "Diagnostic trouble codes",
            Self::Live => "Live PIDs",
            Self::Help => "Help & user guide",
            Self::Tpms => "TPMS radio",
            Self::Coding => "Simulator coding",
            Self::Oem => "OEM diagnostics",
        }
    }

    pub fn tab(self) -> &'static str {
        match self {
            Self::Connection => "Connection",
            Self::Vehicle => "Vehicle",
            Self::Dtcs => "DTCs",
            Self::Live => "Live PIDs",
            Self::Help => "Help",
            Self::Tpms => "TPMS",
            Self::Coding => "Coding",
            Self::Oem => "OEM",
        }
    }
}

pub(crate) struct Model {
    worker: Worker,
    pub tpms: crate::tpms::Model,
    pub coding: crate::coding::Form,
    pub oem: crate::oem::Form,
    startup_scan: bool,
    pub screen: Screen,
    pub sim: bool,
    pub kind: Kind,
    pub serial: String,
    pub baud: u32,
    pub manual: bool,
    pub bluetooth_mac: String,
    pub bluetooth_channel: u8,
    pub can_interface: String,
    pub can_bitrate: u32,
    pub protocol: Option<cd_adapter::Protocol>,
    pub stn_bus: Option<cd_adapter::CanBus>,
    pub tcp_port: String,
    pub tcp: String,
    pub replay: String,
    pub trace: String,
    pub ports: Vec<String>,
    pub hints: Vec<String>,
    pub profiles: Vec<VehicleProfile>,
    pub profile: Option<String>,
    pub validate_path: String,
    pub validation: String,
    pub connected: bool,
    pub adapter_ready: bool,
    pub connection_info: Option<crate::worker::ConnectionInfo>,
    pub busy: Option<&'static str>,
    pub error: Option<String>,
    pub details: Vec<String>,
    pub vin: Option<String>,
    pub dtcs: Vec<crate::worker::DtcRow>,
    pub dtc_source: Option<u32>,
    pub selected_dtc: Option<usize>,
    pub freeze_index: u8,
    pub freeze_pid: u8,
    pub freeze_rows: Vec<String>,
    pub fault_report: String,
    pub fault_report_status: String,
    pub dtc_category: Option<usize>,
    pub clear_details: Vec<String>,
    pub backup: String,
    pub confirm_clear: bool,
    pub clearing: bool,
    pub dashboard: crate::dashboard::Dashboard,
    pub live: Vec<String>,
    pub live_batch: crate::live::Form,
    pub auto_live: bool,
    pub pid_stop_pending: bool,
    pid_log_stop: Option<Arc<AtomicBool>>,
    next_live: f64,
}

impl Model {
    pub fn new(worker: Worker) -> Self {
        let mut model = Self::idle(worker);
        model.startup_scan = true;
        model.send(Job::Profiles, "Loading vehicle profiles");
        model
    }

    pub(crate) fn idle(worker: Worker) -> Self {
        Self {
            worker,
            tpms: crate::tpms::Model::default(),
            coding: crate::coding::Form::default(),
            oem: crate::oem::Form::default(),
            startup_scan: false,
            screen: Screen::default(),
            sim: false,
            kind: Kind::Usb,
            serial: String::new(),
            baud: 38400,
            manual: false,
            bluetooth_mac: String::new(),
            bluetooth_channel: 1,
            can_interface: "can0".into(),
            can_bitrate: 500_000,
            protocol: None,
            stn_bus: None,
            tcp_port: String::new(),
            tcp: String::new(),
            replay: String::new(),
            trace: String::new(),
            ports: Vec::new(),
            hints: Vec::new(),
            profiles: Vec::new(),
            profile: None,
            validate_path: String::new(),
            validation: String::new(),
            connected: false,
            adapter_ready: false,
            connection_info: None,
            busy: None,
            error: None,
            details: Vec::new(),
            vin: None,
            dtcs: Vec::new(),
            dtc_source: None,
            selected_dtc: None,
            freeze_index: 0,
            freeze_pid: 0x0c,
            freeze_rows: Vec::new(),
            fault_report: String::new(),
            fault_report_status: String::new(),
            dtc_category: None,
            clear_details: Vec::new(),
            backup: String::new(),
            confirm_clear: false,
            clearing: false,
            dashboard: crate::dashboard::Dashboard::default(),
            live: Vec::new(),
            live_batch: crate::live::Form::default(),
            auto_live: false,
            pid_stop_pending: false,
            pid_log_stop: None,
            next_live: 0.0,
        }
    }

    pub fn send(&mut self, job: Job, label: &'static str) -> bool {
        if self.busy.is_some() {
            return false;
        }
        if self.worker.jobs.try_send(job).is_err() {
            self.error = Some("The connection worker is unavailable.".into());
            return false;
        }
        self.busy = Some(label);
        self.error = None;
        true
    }

    pub fn update(&mut self, time: f64) {
        self.tpms.update();
        loop {
            match self.worker.results.try_recv() {
                Ok(result) => {
                    self.busy = None;
                    self.clearing = false;
                    self.coding.applying = false;
                    match result {
                        Ok(Data::Dashboard(samples)) => self.dashboard.apply_live(samples, time),
                        Ok(data) => self.apply(data),
                        Err(err) => {
                            self.auto_live = false;
                            self.error = Some(err);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.busy = None;
                    self.clearing = false;
                    self.coding.applying = false;
                    self.connected = false;
                    self.adapter_ready = false;
                    self.error =
                        Some("The connection worker stopped. Restart the application.".into());
                    return;
                }
            }
        }
        if self.pid_stop_pending && self.busy.is_none() {
            self.pid_stop_pending = false;
            self.send(Job::StopPidLog, "Stopping PID recording");
            return;
        }
        if self.startup_scan && self.busy.is_none() {
            self.startup_scan = false;
            self.scan();
        }
        let next = (self.polling() && time >= self.next_live)
            .then(|| self.dashboard.next_pid())
            .flatten();
        if next.is_some_and(|pid| self.send(Job::Dashboard(vec![pid]), "Reading live PID")) {
            self.dashboard.advance();
            self.next_live = time + 0.2;
        }
    }

    fn apply(&mut self, data: Data) {
        match data {
            Data::Ports(ports, hints) => {
                self.ports = ports;
                self.hints = hints;
                if self.serial.is_empty() {
                    let first = self.visible_ports().next().cloned();
                    self.serial = first.unwrap_or_default();
                }
            }
            Data::Profiles(profiles) => {
                self.profiles = profiles;
                if self
                    .profile
                    .as_ref()
                    .is_some_and(|id| !self.profiles.iter().any(|profile| &profile.id == id))
                {
                    if !self.sim {
                        self.set_profile(None);
                    } else {
                        self.profile = None;
                    }
                }
            }
            Data::Connected(details, info) => {
                self.connected = true;
                self.adapter_ready = true;
                self.details = details;
                self.connection_info = Some(info);
            }
            Data::AdapterReady(details, info) => {
                self.adapter_ready = true;
                self.connected = false;
                self.details = details;
                self.connection_info = Some(info);
            }
            Data::ConnectionFailed(details, error) => {
                self.connected = false;
                self.details = details;
                self.error = Some(error);
            }
            Data::Disconnected => (),
            Data::Vin(vin) => self.vin = Some(vin),
            Data::Validated(message) => self.validation = message,
            Data::Dtcs(codes) => {
                self.dtcs = codes;
                self.dtc_source = None;
                self.selected_dtc = None;
                self.freeze_rows.clear();
            }
            Data::FreezeFrame(rows) => self.freeze_rows = rows,
            Data::FaultReportSaved(path) => {
                self.fault_report_status = format!("Saved report: {}", path.display())
            }
            Data::Live(rows) => self.live = rows,
            Data::Dashboard(samples) => self.dashboard.apply(samples, 0.0),
            Data::PidRecording(recording) => {
                self.dashboard.recording = recording;
                if recording {
                    self.dashboard.reset();
                } else {
                    self.pid_log_stop = None;
                }
                self.auto_live = recording;
            }
            Data::PidLog(entries) => {
                self.auto_live = false;
                self.dashboard.load(entries);
            }
            Data::Coding(output) => self.coding.apply(output),
            Data::Oem {
                rows,
                result,
                reconnected,
                protocol,
            } => {
                self.oem.rows = rows;
                self.error = result.err();
                self.adapter_ready = reconnected;
                self.connected = protocol.is_some();
                if let Some(info) = &mut self.connection_info {
                    info.protocol = protocol;
                }
            }
            Data::Clear(report) => {
                self.clear_details = report.details;
                if report.verified || report.reconnect_required {
                    self.dtcs.retain(|row| row.permanent);
                    self.selected_dtc = None;
                    self.freeze_rows.clear();
                    self.dtc_source = None;
                }
                if let Err(err) = report.result {
                    self.error = Some(if report.reconnect_required {
                        self.connected = false;
                        self.adapter_ready = false;
                        format!("{err}. Reconnect and read the codes before retrying.")
                    } else {
                        err
                    });
                }
            }
        }
    }

    pub fn visible_ports(&self) -> impl Iterator<Item = &String> {
        self.ports.iter().filter(|port| match self.kind {
            Kind::Bluetooth => port.starts_with("/dev/rfcomm"),
            Kind::Usb => {
                port.starts_with("/dev/serial/by-id/")
                    || port.starts_with("/dev/ttyUSB")
                    || port.starts_with("/dev/ttyACM")
            }
            Kind::Tcp | Kind::SocketCan => false,
        })
    }

    pub fn scan(&mut self) {
        self.send(Job::Scan(self.kind), "Looking for serial ports");
    }

    pub fn disconnect(&mut self) {
        if self.busy.is_none() {
            let had_connection = self.connected || self.adapter_ready;
            self.connected = false;
            self.adapter_ready = false;
            self.auto_live = false;
            self.confirm_clear = false;
            self.details.clear();
            self.vin = None;
            self.dtcs.clear();
            self.dtc_source = None;
            self.selected_dtc = None;
            self.freeze_rows.clear();
            self.live.clear();
            self.dashboard.reset();
            self.dashboard.recording = false;
            self.pid_stop_pending = false;
            self.pid_log_stop = None;
            self.clear_details.clear();
            self.oem.rows.clear();
            self.backup.clear();
            if had_connection {
                self.send(Job::Disconnect, "Disconnecting");
            }
        }
    }

    pub fn set_mode(&mut self, sim: bool) {
        if self.sim != sim && self.busy.is_none() && !self.tpms.busy {
            self.disconnect();
            self.sim = sim;
            self.coding.pending = None;
        }
    }

    pub fn set_profile(&mut self, profile: Option<String>) {
        if self.profile != profile && self.busy.is_none() {
            self.disconnect();
            self.profile = profile;
        }
    }

    pub fn select_kind(&mut self, kind: Kind) {
        if !self.connected && self.busy.is_none() && self.kind != kind {
            self.kind = kind;
            if kind == Kind::SocketCan {
                self.manual = true;
            }
            self.serial.clear();
            self.hints.clear();
            if matches!(kind, Kind::Usb | Kind::Bluetooth) {
                self.scan();
            }
        }
    }

    pub fn selected_profile(&self) -> Option<&VehicleProfile> {
        let id = if self.sim {
            "simulator"
        } else {
            self.profile.as_deref()?
        };
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub fn module_status(&self, target: cd_adapter::UdsTarget) -> &'static str {
        let Some(info) = self.connection_info.as_ref().filter(|_| self.adapter_ready) else {
            return "Not tested";
        };
        if let Some(observation) = info.modules.iter().find(|observation| {
            observation.target.bus == target.bus
                && observation.target.request_id == target.request_id
                && observation.target.response_id == target.response_id
        }) {
            return observation.status;
        }
        if info
            .protocol
            .is_some_and(|protocol| protocol.standard_can_id_width() != Some(3))
        {
            "Unsupported by connection test"
        } else {
            "Not tested"
        }
    }

    pub fn connect(&mut self) {
        if self.adapter_ready || self.connected || self.busy.is_some() {
            return;
        }
        let endpoint = match self.endpoint() {
            Ok(endpoint) => endpoint,
            Err(error) => {
                self.error = Some(error.into());
                return;
            }
        };
        let profile = if self.sim {
            Some("simulator".into())
        } else {
            self.profile.clone()
        };
        self.disconnect();
        self.send(
            Job::Connect(endpoint, profile),
            "Running the read-only connection test",
        );
    }

    fn endpoint(&self) -> Result<Endpoint, &'static str> {
        let mut endpoint = if self.sim {
            Endpoint::Simulator
        } else if self.replaying() {
            Endpoint::Replay(PathBuf::from(self.replay.trim()))
        } else {
            match self.kind {
                Kind::SocketCan => {
                    let interface = self.can_interface.trim();
                    if interface.is_empty()
                        || interface.len() > 15
                        || interface == "."
                        || interface == ".."
                        || !interface
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
                    {
                        return Err("Enter a valid Linux SocketCAN interface name, such as can0.");
                    }
                    if !(1..=1_000_000).contains(&self.can_bitrate) {
                        return Err("Enter a classic CAN bitrate between 1 and 1000000 bit/s.");
                    }
                    Endpoint::SocketCan(interface.into(), self.can_bitrate)
                }
                Kind::Bluetooth if self.manual => {
                    let mut parts = self.bluetooth_mac.trim().split(':');
                    let mut mac = [0; 6];
                    for byte in &mut mac {
                        *byte = parts
                            .next()
                            .filter(|part| {
                                part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_hexdigit())
                            })
                            .and_then(|part| u8::from_str_radix(part, 16).ok())
                            .ok_or(
                                "Enter a Bluetooth MAC address as six colon-separated hex pairs.",
                            )?;
                    }
                    if parts.next().is_some() {
                        return Err(
                            "Enter a Bluetooth MAC address as six colon-separated hex pairs.",
                        );
                    }
                    if !(1..=30).contains(&self.bluetooth_channel) {
                        return Err("Enter a Bluetooth RFCOMM channel between 1 and 30.");
                    }
                    Endpoint::Bluetooth(mac, self.bluetooth_channel)
                }
                Kind::Tcp => {
                    let host = self.tcp.trim();
                    let port = self
                        .tcp_port
                        .trim()
                        .parse::<std::num::NonZeroU16>()
                        .map_err(|_| "Enter the TCP port (1–65535) shown in the adapter manual.")?;
                    if host.is_empty() || host.chars().any(char::is_whitespace) {
                        return Err("Enter the adapter IP address or hostname.");
                    }
                    let address = if let Ok(ip) = host.parse::<std::net::IpAddr>() {
                        std::net::SocketAddr::new(ip, port.get()).to_string()
                    } else if host
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
                    {
                        format!("{host}:{port}")
                    } else {
                        return Err("Enter a valid adapter IP address or hostname.");
                    };
                    Endpoint::Tcp(address)
                }
                _ => {
                    let port = if self.manual || !self.serial.is_empty() {
                        self.serial.trim()
                    } else {
                        self.visible_ports().next().map_or("", String::as_str)
                    };
                    if !port.starts_with("/dev/") {
                        return Err("Choose a detected port or enter a /dev/ device path.");
                    }
                    if self.manual && !(1200..=1_000_000).contains(&self.baud) {
                        return Err("Enter a baud rate between 1200 and 1000000.");
                    }
                    Endpoint::Serial(
                        PathBuf::from(port),
                        if self.manual { self.baud } else { 38400 },
                        self.kind,
                        !self.manual,
                    )
                }
            }
        };
        if let Some(protocol) = self.protocol.filter(|_| {
            !self.sim && !self.replaying() && self.manual && self.kind != Kind::SocketCan
        }) {
            endpoint = Endpoint::FixedProtocol(Box::new(endpoint), protocol);
        }
        if let Some(bus) = self.configured_stn_bus() {
            endpoint = Endpoint::DefaultBus(Box::new(endpoint), bus);
        }
        if !self.replaying() && !self.socket_can() && !self.trace.trim().is_empty() {
            endpoint = Endpoint::Record(Box::new(endpoint), PathBuf::from(self.trace.trim()));
        }
        Ok(endpoint)
    }

    pub fn confirm_and_clear(&mut self) {
        if self.connected
            && self.can_clear_dtcs()
            && self.confirm_clear
            && !self.backup.trim().is_empty()
        {
            let backup = PathBuf::from(self.backup.trim());
            if self.send(
                Job::Clear { backup },
                "Checking preconditions and clearing emissions codes",
            ) {
                self.confirm_clear = false;
                self.clear_details.clear();
                self.clearing = true;
            }
        }
    }

    pub fn polling(&self) -> bool {
        self.connected
            && self.auto_live
            && (self.screen == Screen::Live || self.dashboard.recording)
    }

    pub fn start_pid_recording(&mut self, path: PathBuf) {
        let stop = Arc::new(AtomicBool::new(false));
        if self.send(Job::StartPidLog(path, Arc::clone(&stop)), "Opening PID log") {
            self.pid_log_stop = Some(stop);
        }
    }

    pub fn stop_pid_recording(&mut self) {
        if self.dashboard.recording && !self.pid_stop_pending {
            self.auto_live = false;
            if let Some(stop) = &self.pid_log_stop {
                stop.store(true, Ordering::Relaxed);
            }
            if self.busy.is_some() {
                self.pid_stop_pending = true;
            } else {
                self.send(Job::StopPidLog, "Stopping PID recording");
            }
        }
    }

    pub fn request_live(&mut self) -> bool {
        let pids = self.dashboard.pids();
        self.connected
            && !pids.is_empty()
            && self.send(Job::Dashboard(pids), "Reading selected live PIDs")
    }

    pub fn replaying(&self) -> bool {
        !self.sim && !self.replay.trim().is_empty()
    }

    pub fn socket_can(&self) -> bool {
        !self.sim && !self.replaying() && self.kind == Kind::SocketCan
    }

    fn configured_stn_bus(&self) -> Option<cd_adapter::CanBus> {
        self.stn_bus
            .filter(|_| self.manual && !self.sim && !self.replaying() && !self.socket_can())
    }

    pub fn default_bus(&self) -> cd_adapter::CanBus {
        self.configured_stn_bus()
            .unwrap_or(cd_adapter::CanBus::HsCan)
    }

    pub fn can_clear_dtcs(&self) -> bool {
        !self.replaying() && !self.socket_can()
    }

    pub fn navigate(&mut self, screen: Screen) {
        if self.screen != screen {
            self.confirm_clear = false;
            self.auto_live = self.dashboard.recording;
            self.screen = screen;
        }
    }

    pub fn request_oem(&mut self, action: crate::oem::Action) {
        if self.adapter_ready
            && self.send(Job::Oem(action, self.sim), "Running read-only diagnostics")
        {
            self.oem.rows.clear();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn stop_recording_waits_for_a_slow_read_and_wins_over_the_next_poll() {
        let (mut model, jobs, replies) = fixture();
        model.connected = true;
        model.screen = Screen::Live;
        model.start_pid_recording("test.jsonl".into());
        let Ok(Job::StartPidLog(_, stop)) = jobs.try_recv() else {
            panic!("Expected a start-recording job");
        };
        replies.send(Ok(Data::PidRecording(true))).unwrap();
        model.update(1.0);
        assert!(matches!(jobs.try_recv(), Ok(Job::Dashboard(_))));
        model.stop_pid_recording();
        assert!(stop.load(Ordering::Relaxed));
        assert!(jobs.try_recv().is_err());
        replies.send(Ok(Data::Dashboard(Vec::new()))).unwrap();
        model.update(5.0);
        assert!(matches!(jobs.try_recv(), Ok(Job::StopPidLog)));
        replies.send(Ok(Data::PidRecording(false))).unwrap();
        model.update(6.0);
        assert!(!model.dashboard.recording);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn manual_connection_validates_transport_parameters_before_dispatch() {
        let (mut model, jobs, _) = fixture();
        model.manual = true;
        model.serial = "/dev/ttyUSB0".into();
        model.baud = 0;
        model.connect();
        assert!(jobs.try_recv().is_err());
        assert!(model.error.as_deref().unwrap().contains("baud rate"));
        model.kind = Kind::Tcp;
        model.tcp = "::1".into();
        model.tcp_port = "35000".into();
        assert!(matches!(model.endpoint(), Ok(Endpoint::Tcp(address)) if address == "[::1]:35000"));
        model.tcp_port = "0".into();
        assert!(model.endpoint().is_err());
    }

    #[test]
    fn manual_bluetooth_validates_and_dispatches_address_and_channel() {
        let (mut model, jobs, _) = fixture();
        model.kind = Kind::Bluetooth;
        model.manual = true;
        for invalid in [
            "00:11:22:33:44",
            "00:11:22:33:44:ZZ",
            "00:11:22:33:44:55:66",
            "+1:11:22:33:44:55",
        ] {
            model.bluetooth_mac = invalid.into();
            assert!(model.endpoint().is_err(), "{invalid}");
        }
        model.bluetooth_mac = "01:aB:23:45:67:89".into();
        model.bluetooth_channel = 31;
        assert!(model.endpoint().is_err());
        model.bluetooth_channel = 3;
        model.connect();
        assert!(matches!(
            jobs.try_recv(),
            Ok(Job::Connect(
                Endpoint::Bluetooth([1, 0xab, 0x23, 0x45, 0x67, 0x89], 3),
                None
            ))
        ));
    }

    #[test]
    fn socketcan_validates_manual_settings_and_disables_clear() {
        let (mut model, jobs, _) = fixture();
        model.select_kind(Kind::SocketCan);
        assert!(model.manual);
        model.can_interface = "vcan0".into();
        model.can_bitrate = 0;
        assert!(model.endpoint().is_err());
        model.can_bitrate = 500_000;
        model.can_interface = "invalid/name".into();
        assert!(model.endpoint().is_err());
        model.can_interface = "vcan0".into();
        model.connect();
        assert!(
            matches!(jobs.try_recv(), Ok(Job::Connect(Endpoint::SocketCan(name, 500_000), None)) if name == "vcan0")
        );
        assert!(!model.can_clear_dtcs());
    }

    pub(crate) fn fixture() -> (
        Model,
        mpsc::Receiver<Job>,
        mpsc::Sender<Result<Data, String>>,
    ) {
        let (jobs, input) = mpsc::sync_channel(1);
        let (output, results) = mpsc::channel();
        (Model::idle(Worker { jobs, results }), input, output)
    }

    #[test]
    fn clear_requires_both_confirmation_and_evidence_path() {
        let (mut model, jobs, results) = fixture();
        model.connected = true;
        model.confirm_and_clear();
        model.confirm_clear = true;
        model.confirm_and_clear();
        assert!(jobs.try_recv().is_err());
        model.backup = "evidence.txt".into();
        model.confirm_and_clear();
        assert!(
            matches!(jobs.try_recv(), Ok(Job::Clear { backup }) if backup == std::path::Path::new("evidence.txt"))
        );
        assert!(!model.confirm_clear);
        assert!(model.clearing);
        results.send(Err("clear completed".into())).unwrap();
        model.update(0.0);
        assert!(!model.clearing);
    }

    #[test]
    fn clear_no_targets_keeps_all_rows_and_verified_clear_keeps_permanent_rows() {
        let (mut model, _jobs, _results) = fixture();
        model.dtcs = vec![
            crate::worker::DtcRow {
                category: "Stored",
                source: Some(0x7e8),
                code: Some("P0300".into()),
                description: String::new(),
                permanent: false,
            },
            crate::worker::DtcRow {
                category: "Permanent",
                source: Some(0x7e8),
                code: Some("P0420".into()),
                description: String::new(),
                permanent: true,
            },
        ];
        for verified in [false, true] {
            model.apply(Data::Clear(crate::worker::ClearReport {
                details: Vec::new(),
                result: Ok(()),
                reconnect_required: false,
                verified,
            }));
            assert_eq!(model.dtcs.len(), if verified { 1 } else { 2 });
            assert!(model
                .dtcs
                .iter()
                .any(|row| row.permanent && row.code.as_deref() == Some("P0420")));
        }
    }

    #[test]
    fn refreshing_removed_profile_connects_with_generic_obd() {
        let (mut model, jobs, results) = fixture();
        model.profile = Some("removed".into());
        model.serial = "/dev/ttyUSB0".into();
        assert!(model.send(Job::Profiles, "Refreshing profiles"));
        assert!(matches!(jobs.try_recv(), Ok(Job::Profiles)));
        results.send(Ok(Data::Profiles(Vec::new()))).unwrap();
        model.update(0.0);
        assert!(model.profile.is_none());
        model.connect();
        assert!(matches!(jobs.try_recv(), Ok(Job::Connect(_, None))));
    }

    #[test]
    fn switching_mode_releases_session_and_disarms_clear() {
        let (mut model, jobs, _) = fixture();
        model.connected = true;
        model.confirm_clear = true;
        model.set_mode(true);
        assert!(matches!(jobs.try_recv(), Ok(Job::Disconnect)));
        assert!(model.sim && !model.connected && !model.confirm_clear);
        model.connect();
        assert!(jobs.try_recv().is_err());
    }
}
