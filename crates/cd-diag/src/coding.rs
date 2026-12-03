mod layout;

use crate::{new_private_file, open_evidence_parent, Result};
use cd_adapter::{CanBus, ReadRequest, SimulatedCoding, UdsTarget};
use cd_db::{coding::Procedure, overlay, vehicle::Bus};
use cd_protocol::obd;
use cd_sim::{coding::State, Vehicle};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub use layout::{ids_from_export, Change, Value};

pub struct Target {
    overlay: &'static str,
    procedure: &'static Procedure,
    address: UdsTarget,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Backup {
    version: u32,
    pub vin: String,
    pub overlay: String,
    pub procedure: String,
    pub ecu: String,
    pub bus: String,
    pub request_id: u32,
    pub response_id: u32,
    pub did: u16,
    pub raw: Vec<u8>,
    pub timestamp_unix_seconds: u64,
    #[serde(default = "restorable_by_default")]
    pub restorable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn restorable_by_default() -> bool {
    true
}

#[derive(Clone, Copy)]
pub struct Evidence<'a> {
    pub backup: &'a Path,
    pub trace: &'a Path,
}

pub struct CodingPaths {
    pub state: Option<SimulatorStateFile>,
    pub backup: Option<PathBuf>,
    pub trace: Option<PathBuf>,
}

#[derive(Clone, Copy)]
pub enum Update<'a> {
    Write(Change<'a>),
    Restore(&'a Backup),
}

impl Update<'_> {
    pub fn validate(self, target: &Target) -> Result<()> {
        match self {
            Self::Write(change) => target.validate(change),
            Self::Restore(saved) => target.validate_backup(saved),
        }
    }
}

impl CodingPaths {
    pub fn update(
        &self,
        target: &Target,
        change: Update<'_>,
        confirm: impl FnOnce(&Backup, &[u8]) -> bool,
    ) -> Result<Outcome> {
        let backup = self
            .backup
            .as_deref()
            .ok_or("coding requires --backup PATH")?;
        let trace = self
            .trace
            .as_deref()
            .ok_or("coding requires --trace PATH")?;
        let state = self.state.as_ref().ok_or("coding requires --state PATH")?;
        let evidence = Evidence { backup, trace };
        let mut vehicle = Vehicle::default()
            .stationary(true)
            .with_coding_state(state.state.clone());
        let result = match change {
            Update::Write(change) => target.write(&mut vehicle, change, evidence, confirm),
            Update::Restore(saved) => target.restore(&mut vehicle, saved, evidence, confirm),
        };
        if vehicle.coding_state() != &state.state {
            state.save(vehicle.coding_state())?;
        }
        result
    }
}

pub struct SimulatorStateFile {
    path: PathBuf,
    pub state: State,
}

impl SimulatorStateFile {
    pub fn save(&self, state: &State) -> Result<()> {
        save_state_at(&self.path, state)
    }
}

pub fn preflight_paths(
    state: Option<&Path>,
    backup: Option<&Path>,
    trace: Option<&Path>,
) -> Result<CodingPaths> {
    let backup = backup.map(file_destination).transpose()?;
    let trace = trace.map(file_destination).transpose()?;
    if backup.is_some() && backup == trace {
        return Err("--backup and --trace must be distinct paths".into());
    }
    let state = state
        .map(|path| -> Result<_> {
            let path = state_destination(&file_destination(path)?)?;
            for output in [backup.as_deref(), trace.as_deref()].into_iter().flatten() {
                reject_state_evidence_alias(&path, output)?;
            }
            let state = read_state_at(&path)?;
            Ok(SimulatorStateFile { path, state })
        })
        .transpose()?;
    for output in [backup.as_deref(), trace.as_deref()].into_iter().flatten() {
        match fs::symlink_metadata(output) {
            Ok(_) => {
                return Err(format!("evidence path already exists: {}", output.display()).into())
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(CodingPaths {
        state,
        backup,
        trace,
    })
}

fn file_destination(path: &Path) -> Result<PathBuf> {
    let raw = path.as_os_str().as_encoded_bytes();
    if raw.ends_with(b"/") || raw.ends_with(b"/.") {
        return Err(format!(
            "expected a file path without a trailing slash or /.: {}",
            path.display()
        )
        .into());
    }
    let name = path.file_name().ok_or("expected a file path")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = parent
        .canonicalize()
        .map_err(|err| format!("cannot resolve parent of {}: {err}", path.display()))?;
    if !parent.is_dir() {
        return Err(format!("path parent is not a directory: {}", parent.display()).into());
    }
    Ok(parent.join(name))
}

#[derive(Debug, Eq, PartialEq)]
pub enum Outcome {
    Unchanged(Value),
    Verified(Value),
}

impl Target {
    pub fn lookup(overlay_id: &str, procedure_id: &str) -> Result<Self> {
        let overlay = overlay::bundled()
            .iter()
            .find(|overlay| overlay.id == overlay_id)
            .ok_or("unknown bundled overlay")?;
        let procedure = overlay
            .coding
            .iter()
            .find(|procedure| procedure.id == procedure_id)
            .ok_or("unknown coding procedure in the selected overlay")?;
        let ecu = overlay.ecu(&procedure.ecu).ok_or("missing coding ECU")?;
        let address = UdsTarget {
            bus: match ecu.bus {
                Bus::HsCan => CanBus::HsCan,
                Bus::MsCan => CanBus::MsCan,
            },
            request_id: ecu.request_id,
            response_id: ecu.response_id,
            addressing: Default::default(),
        };
        Ok(Self {
            overlay: &overlay.id,
            procedure,
            address,
        })
    }

    pub fn procedure(&self) -> &Procedure {
        self.procedure
    }

    pub fn address(&self) -> UdsTarget {
        self.address
    }

    pub fn overlay_id(&self) -> &str {
        self.overlay
    }

    pub fn validate(&self, change: Change<'_>) -> Result<()> {
        layout::validate(self.procedure, change)
    }

    pub fn read(&self, vehicle: &mut Vehicle) -> Result<Value> {
        let mut link = SimulatedCoding::open(vehicle, None)?;
        layout::decode(
            self.procedure,
            &link.read(self.address, self.procedure.did)?,
        )
    }

    pub fn write(
        &self,
        vehicle: &mut Vehicle,
        change: Change<'_>,
        evidence: Evidence<'_>,
        confirm: impl FnOnce(&Backup, &[u8]) -> bool,
    ) -> Result<Outcome> {
        self.validate(change)?;
        self.execute(vehicle, evidence, confirm, false, |backup| {
            layout::apply(self.procedure, &backup.raw, change)
        })
    }

    pub fn validate_backup(&self, backup: &Backup) -> Result<()> {
        if backup.version != 1
            || backup.overlay != self.overlay
            || backup.procedure != self.procedure.id
            || backup.ecu != self.procedure.ecu
            || backup.bus != self.address.bus.to_string()
            || backup.request_id != self.address.request_id
            || backup.response_id != self.address.response_id
            || backup.did != self.procedure.did
        {
            return Err("backup does not match the selected coding procedure and ECU".into());
        }
        if !backup.restorable {
            let reason = backup.reason.as_deref().unwrap_or("no reason recorded");
            return Err(format!("backup is not restorable: {reason}").into());
        }
        layout::decode(self.procedure, &backup.raw)?;
        Ok(())
    }

    pub fn restore(
        &self,
        vehicle: &mut Vehicle,
        saved: &Backup,
        evidence: Evidence<'_>,
        confirm: impl FnOnce(&Backup, &[u8]) -> bool,
    ) -> Result<Outcome> {
        self.validate_backup(saved)?;
        self.execute(vehicle, evidence, confirm, true, |current| {
            if saved.vin != current.vin {
                return Err("backup VIN does not match the current vehicle".into());
            }
            Ok(saved.raw.clone())
        })
    }

    fn execute(
        &self,
        vehicle: &mut Vehicle,
        evidence: Evidence<'_>,
        confirm: impl FnOnce(&Backup, &[u8]) -> bool,
        allow_undecodable_current: bool,
        desired: impl FnOnce(&Backup) -> Result<Vec<u8>>,
    ) -> Result<Outcome> {
        let trace_parent = open_evidence_parent(evidence.trace)?;
        let trace = new_private_file(evidence.trace)?;
        trace_parent.sync_all()?;
        let mut link = SimulatedCoding::open(vehicle, Some(trace))?;
        let vin = check_preconditions(&mut link)?;
        let raw = link.read(self.address, self.procedure.did)?;
        let decode_warning = match layout::decode(self.procedure, &raw) {
            Ok(_) => None,
            Err(err) if allow_undecodable_current => Some(err.to_string()),
            Err(err) => return Err(err),
        };
        let saved = Backup {
            version: 1,
            vin,
            overlay: self.overlay.into(),
            procedure: self.procedure.id.clone(),
            ecu: self.procedure.ecu.clone(),
            bus: self.address.bus.to_string(),
            request_id: self.address.request_id,
            response_id: self.address.response_id,
            did: self.procedure.did,
            raw,
            timestamp_unix_seconds: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            restorable: decode_warning.is_none(),
            reason: decode_warning,
        };
        let desired = desired(&saved)?;
        let backup_parent = open_evidence_parent(evidence.backup)?;
        let mut file = new_private_file(evidence.backup)?;
        serde_json::to_writer_pretty(&mut file, &saved)?;
        file.sync_all()?;
        backup_parent.sync_all()?;
        if !confirm(&saved, &desired) {
            return Err("coding cancelled after backup; no write sent".into());
        }
        if desired == saved.raw {
            return Ok(Outcome::Unchanged(layout::decode(
                self.procedure,
                &desired,
            )?));
        }
        if check_preconditions(&mut link)? != saved.vin
            || link.read(self.address, self.procedure.did)? != saved.raw
        {
            return Err("vehicle or coding value changed after backup; no write sent".into());
        }
        let mut write = link.write_session(self.address, true)?;
        write.write_did(self.procedure.did, &desired).map_err(|error| {
            format!("coding write did not complete: {error}; inspect backup and trace, then read the current value before attempting restore")
        })?;
        let actual = write.read_did(self.procedure.did).map_err(|error| {
            format!("coding readback failed: {error}; inspect backup and trace before attempting restore")
        })?;
        if actual != desired {
            return Err(
                "coding readback mismatch; inspect backup and trace before attempting restore"
                    .into(),
            );
        }
        Ok(Outcome::Verified(layout::decode(self.procedure, &actual)?))
    }
}

fn check_preconditions(link: &mut SimulatedCoding<'_>) -> Result<String> {
    if !link.reset_obd()?.reports_stn {
        return Err("coding requires simulated STN segmentation support".into());
    }
    if link.ignition_on()? != Some(true) {
        return Err("ignition is not on or cannot be verified".into());
    }
    let voltage = link.voltage()?;
    if !voltage.is_finite() || voltage < 12.2 {
        return Err(format!("adapter voltage is {voltage:.1} V; minimum is 12.2 V").into());
    }
    if link.detect_protocol()?.standard_can_id_width() != Some(3) {
        return Err("coding requires 11-bit CAN".into());
    }
    for (pid, zero, label) in [
        (0x0c, &[0, 0][..], "engine speed"),
        (0x0d, &[0][..], "vehicle speed"),
    ] {
        let replies = link.read_obd(ReadRequest::Live(pid))?;
        if replies.is_empty()
            || replies
                .iter()
                .any(|r| obd::pid_response(&obd::live(pid), &r.data) != Ok(zero))
        {
            return Err(format!("{label} must be confirmed zero").into());
        }
    }
    let replies = link.read_obd(ReadRequest::VehicleInfo(2))?;
    let mut vin = None;
    for response in &replies {
        let current = obd::can_vin(&response.data)?;
        if vin.is_some_and(|previous| previous != current) {
            return Err("conflicting VIN replies".into());
        }
        vin = Some(current);
    }
    vin.map(str::to_owned)
        .ok_or_else(|| "no VIN response".into())
}

impl Backup {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(serde_json::from_reader(File::open(path)?)?)
    }
}

fn read_state_at(path: &Path) -> Result<State> {
    match File::open(path) {
        Ok(file) => Ok(serde_json::from_reader(file)?),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Err(format!(
            "simulator state does not exist: {}; create it explicitly with --sim coding init --state PATH",
            path.display()
        ).into()),
        Err(err) => Err(err.into()),
    }
}

pub fn init_simulator_state(path: &Path) -> Result<()> {
    let path = &state_destination(&file_destination(path)?)?;
    let state = State::new()?;
    let parent = open_evidence_parent(path)?;
    let mut file = new_private_file(path)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer(&mut file, &state)?;
        file.sync_all()?;
        parent.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    result
}

fn reject_state_evidence_alias(state: &Path, output: &Path) -> Result<()> {
    match same_file(state, output) {
        Ok(true) => {
            return Err("--state must not name the same file as --backup or --trace".into());
        }
        Ok(false) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

#[cfg(unix)]
fn same_file(left: &Path, right: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let left = fs::metadata(left)?;
    let right = fs::metadata(right)?;
    Ok((left.dev(), left.ino()) == (right.dev(), right.ino()))
}

#[cfg(not(unix))]
fn same_file(left: &Path, right: &Path) -> io::Result<bool> {
    Ok(left.canonicalize()? == right.canonicalize()?)
}

fn save_state_at(path: &Path, state: &State) -> Result<()> {
    let parent = open_evidence_parent(path)?;
    let temp = path.with_extension(format!(
        "car-diag-{}-{}.tmp",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    let mut file = new_private_file(&temp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer(&mut file, state)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        parent.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn state_destination(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        match fs::canonicalize(&path) {
            Ok(resolved) => return Ok(resolved),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        match fs::read_link(&path) {
            Ok(target) => path.set_file_name(target),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(path),
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "too many state symlinks",
    ))
}
