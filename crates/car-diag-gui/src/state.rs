use crate::worker::{Data, Endpoint, Job, Kind, Worker};
use cd_db::vehicle::VehicleProfile;
use std::{path::PathBuf, sync::mpsc};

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
    pub busy: Option<&'static str>,
    pub error: Option<String>,
    pub details: Vec<String>,
    pub vin: Option<String>,
    pub dtcs: Vec<crate::worker::DtcRow>,
    pub dtc_category: Option<usize>,
    pub clear_details: Vec<String>,
    pub backup: String,
    pub confirm_clear: bool,
    pub clearing: bool,
    pub pid: u8,
    pub live: Vec<String>,
    pub live_batch: crate::live::Form,
    pub auto_live: bool,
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
            busy: None,
            error: None,
            details: Vec::new(),
            vin: None,
            dtcs: Vec::new(),
            dtc_category: None,
            clear_details: Vec::new(),
            backup: String::new(),
            confirm_clear: false,
            clearing: false,
            pid: 0x0c,
            live: Vec::new(),
            live_batch: crate::live::Form::default(),
            auto_live: false,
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
                    self.error =
                        Some("The connection worker stopped. Restart the application.".into());
                    return;
                }
            }
        }
        if self.startup_scan && self.busy.is_none() {
            self.startup_scan = false;
            self.scan();
        }
        if self.polling() && time >= self.next_live && self.request_live() {
            self.next_live = time + 1.0;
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
            Data::Connected(details) => {
                self.connected = true;
                self.details = details;
            }
            Data::ConnectionFailed(details, error) => {
                self.connected = false;
                self.details = details;
                self.error = Some(error);
            }
            Data::Disconnected => (),
            Data::Vin(vin) => self.vin = Some(vin),
            Data::Validated(message) => self.validation = message,
            Data::Dtcs(codes) => self.dtcs = codes,
            Data::Live(rows) => self.live = rows,
            Data::Coding(output) => self.coding.apply(output),
            Data::Oem {
                rows,
                result,
                reconnected,
            } => {
                self.oem.rows = rows;
                self.error = result.err();
                self.connected = reconnected;
            }
            Data::Clear(report) => {
                self.clear_details = report.details;
                if report.verified || report.reconnect_required {
                    self.dtcs.retain(|row| row.permanent);
                }
                if let Err(err) = report.result {
                    self.error = Some(if report.reconnect_required {
                        self.connected = false;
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
            Kind::Tcp => false,
        })
    }

    pub fn scan(&mut self) {
        self.send(Job::Scan(self.kind), "Looking for serial ports");
    }

    pub fn disconnect(&mut self) {
        if self.busy.is_none() {
            let had_connection = self.connected;
            self.connected = false;
            self.auto_live = false;
            self.confirm_clear = false;
            self.details.clear();
            self.vin = None;
            self.dtcs.clear();
            self.live.clear();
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
            self.serial.clear();
            self.hints.clear();
            if kind != Kind::Tcp {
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

    pub fn connect(&mut self) {
        if self.connected || self.busy.is_some() {
            return;
        }
        let endpoint = if self.sim {
            Endpoint::Simulator
        } else if self.replaying() {
            Endpoint::Replay(PathBuf::from(self.replay.trim()))
        } else {
            match self.kind {
                Kind::Tcp if !self.tcp.trim().is_empty() => {
                    Endpoint::Tcp(self.tcp.trim().to_owned())
                }
                Kind::Tcp => {
                    self.error =
                        Some("Enter the host and port shown in the adapter's manual.".into());
                    return;
                }
                _ if !self.serial.trim().is_empty() => {
                    Endpoint::Serial(PathBuf::from(self.serial.trim()), self.baud, self.kind)
                }
                _ => {
                    self.error = Some("Choose a detected port or enter its device path. Open Help for setup steps.".into());
                    return;
                }
            }
        };
        let endpoint = if !self.replaying() && !self.trace.trim().is_empty() {
            Endpoint::Record(Box::new(endpoint), PathBuf::from(self.trace.trim()))
        } else {
            endpoint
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

    pub fn confirm_and_clear(&mut self) {
        if self.connected
            && !self.replaying()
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
        self.connected && self.auto_live && self.screen == Screen::Live
    }

    pub fn request_live(&mut self) -> bool {
        self.connected && self.send(Job::Live(self.pid), "Reading live PID")
    }

    pub fn replaying(&self) -> bool {
        !self.sim && !self.replay.trim().is_empty()
    }

    pub fn navigate(&mut self, screen: Screen) {
        if self.screen != screen {
            self.confirm_clear = false;
            self.auto_live = false;
            self.screen = screen;
        }
    }

    pub fn request_oem(&mut self, action: crate::oem::Action) {
        if self.connected && self.send(Job::Oem(action, self.sim), "Running read-only diagnostics")
        {
            self.oem.rows.clear();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
                text: "Stored P0300".into(),
                permanent: false,
            },
            crate::worker::DtcRow {
                text: "Permanent P0420".into(),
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
            assert!(model.dtcs.iter().any(|row| row.text == "Permanent P0420"));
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
