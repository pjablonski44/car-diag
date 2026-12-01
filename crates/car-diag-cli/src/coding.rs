use crate::Result;
use cd_db::coding::Layout;
use cd_diag::coding::{self, Backup, Change, Evidence, Outcome, Target, Value};
use cd_sim::Vehicle;
use clap::{Args, Subcommand, ValueEnum};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

#[derive(Subcommand)]
pub(crate) enum Action {
    List,
    /// Create a new simulated vehicle state without overwriting an existing one.
    Init {
        #[arg(long)]
        state: PathBuf,
    },
    Read {
        #[command(flatten)]
        target: Selection,
        /// Load an optional saved simulator state.
        #[arg(long)]
        state: Option<PathBuf>,
    },
    Write {
        #[command(flatten)]
        target: Selection,
        #[arg(long)]
        value: String,
        #[command(flatten)]
        options: WriteOptions,
    },
    Restore {
        /// Backup JSON from a previous coding write or restore.
        from: PathBuf,
        #[command(flatten)]
        options: WriteOptions,
    },
}

#[derive(Args)]
pub(crate) struct Selection {
    procedure: String,
    #[arg(long)]
    overlay: String,
}

#[derive(Args)]
pub(crate) struct WriteOptions {
    /// Validate the proposed change offline; do not even open a transport.
    #[arg(long, conflicts_with = "confirm")]
    dry_run: bool,
    /// Explicitly authorize the coding change after a backup is saved.
    #[arg(long)]
    confirm: bool,
    /// Write the old value to this new JSON file.
    #[arg(long)]
    backup: Option<PathBuf>,
    /// Use an existing simulated vehicle state created by coding init.
    #[arg(long)]
    state: Option<PathBuf>,
}

#[derive(Subcommand)]
pub(crate) enum IdsAction {
    Read {
        #[command(flatten)]
        target: IdSelection,
        #[arg(long)]
        state: Option<PathBuf>,
    },
    Write {
        #[command(flatten)]
        target: IdSelection,
        /// Take IDs from the M2 ranking CSV export.
        #[arg(long)]
        from: PathBuf,
        #[command(flatten)]
        options: WriteOptions,
    },
}

#[derive(Args)]
pub(crate) struct IdSelection {
    #[arg(long, value_enum)]
    set: IdSet,
    #[arg(long, default_value = "lexus-lx570-2013")]
    overlay: String,
}

impl IdSelection {
    fn lookup(&self) -> Result<Target> {
        let procedure = match self.set {
            IdSet::Main => "tpms-main",
            IdSet::Alternate => "tpms-alternate",
        };
        service(Target::lookup(&self.overlay, procedure))
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum IdSet {
    Main,
    Alternate,
}

enum Update<'a> {
    Write(Change<'a>),
    Restore(&'a Backup),
}

pub(crate) fn run(action: Action, sim: bool, trace: Option<&Path>) -> Result<()> {
    match action {
        Action::Init { state } => {
            require_sim(sim)?;
            if trace.is_some() {
                return Err("coding init does not take --trace".into());
            }
            service(coding::init_simulator_state(&state))?;
            println!("Created simulator state: {}", state.display());
        }
        Action::List => {
            for overlay in cd_db::overlay::bundled() {
                for procedure in &overlay.coding {
                    let target = service(Target::lookup(&overlay.id, &procedure.id))?;
                    describe(&target);
                    match &procedure.layout {
                        Layout::Choice { values, .. } => {
                            for choice in values {
                                println!("  {}", choice.label);
                            }
                        }
                        Layout::TpmsIds { min_ids, slots, .. } => {
                            println!("  {min_ids}–{slots} IDs")
                        }
                    }
                }
            }
        }
        Action::Read { target, state } => read(
            service(Target::lookup(&target.overlay, &target.procedure))?,
            sim,
            state.as_deref(),
            trace,
        )?,
        Action::Write {
            target,
            value,
            options,
        } => update(
            service(Target::lookup(&target.overlay, &target.procedure))?,
            Update::Write(Change::Choice(&value)),
            options,
            sim,
            trace,
        )?,
        Action::Restore { from, options } => {
            let backup = service(Backup::load(&from))?;
            let target = service(Target::lookup(&backup.overlay, &backup.procedure))?;
            update(target, Update::Restore(&backup), options, sim, trace)?;
        }
    }
    Ok(())
}

pub(crate) fn run_ids(action: IdsAction, sim: bool, trace: Option<&Path>) -> Result<()> {
    match action {
        IdsAction::Read { target, state } => read(target.lookup()?, sim, state.as_deref(), trace),
        IdsAction::Write {
            target,
            from,
            options,
        } => {
            let ids = service(coding::ids_from_export(File::open(from)?))?;
            update(
                target.lookup()?,
                Update::Write(Change::TpmsIds(&ids)),
                options,
                sim,
                trace,
            )
        }
    }
}

fn describe(target: &Target) {
    let p = target.procedure();
    let address = target.address();
    let verified = if p.verified {
        "verified metadata"
    } else {
        "unverified"
    };
    println!(
        "{}/{} — {verified}; simulator only; {} {} {:03X}/{:03X}, DID {:04X}; source: {}",
        target.overlay_id(),
        p.id,
        p.ecu,
        address.bus,
        address.request_id,
        address.response_id,
        p.did,
        p.source
    );
}

fn read(target: Target, sim: bool, state: Option<&Path>, trace: Option<&Path>) -> Result<()> {
    require_sim(sim)?;
    if trace.is_some() {
        return Err(
            "coding read does not take --trace; traces are recorded for writes and restores".into(),
        );
    }
    let mut vehicle = Vehicle::default();
    if let Some(state) = state {
        vehicle = vehicle.with_coding_state(service(coding::load_simulator_state(state, None))?);
    }
    describe(&target);
    print_value(&service(target.read(&mut vehicle))?);
    Ok(())
}

fn update(
    target: Target,
    change: Update<'_>,
    options: WriteOptions,
    sim: bool,
    trace: Option<&Path>,
) -> Result<()> {
    match change {
        Update::Write(change) => service(target.validate(change))?,
        Update::Restore(saved) => service(target.validate_backup(saved))?,
    }
    describe(&target);
    if options.dry_run {
        match change {
            Update::Write(Change::Choice(label)) => println!("Requested value: {label}"),
            Update::Write(Change::TpmsIds(ids)) => print_ids(ids),
            Update::Restore(saved) => println!("Requested restore bytes: {:02X?}", saved.raw),
        }
        println!("Dry run: no transport opened, no commands sent, and no files written.");
        return Ok(());
    }
    require_sim(sim)?;
    let backup = options
        .backup
        .as_deref()
        .ok_or("coding requires --backup PATH")?;
    let trace = trace.ok_or("coding requires --trace PATH")?;
    let state = options
        .state
        .as_deref()
        .ok_or("coding requires --state PATH")?;
    if absolute_file(backup)? == absolute_file(trace)? {
        return Err("--backup and --trace must be distinct paths".into());
    }
    let evidence = Evidence { backup, trace };
    let previous = service(coding::load_simulator_state(state, Some(evidence)))?;
    let mut vehicle = Vehicle::default()
        .stationary(true)
        .with_coding_state(previous.clone());
    let confirm = |saved: &Backup, desired: &[u8]| {
        if let Some(reason) = &saved.reason {
            eprintln!("Warning: current value could not be decoded ({reason}); exact raw bytes were backed up.");
        }
        println!(
            "Backup saved to {}. Current: {:02X?}; requested: {:02X?}.",
            backup.display(),
            saved.raw,
            desired
        );
        options.confirm
    };
    let result = match change {
        Update::Write(change) => target.write(&mut vehicle, change, evidence, confirm),
        Update::Restore(saved) => target.restore(&mut vehicle, saved, evidence, confirm),
    };
    if vehicle.coding_state() != &previous {
        service(coding::save_simulator_state(state, vehicle.coding_state()))?;
    }
    match service(result)? {
        Outcome::Unchanged(value) => {
            print_value(&value);
            println!("Already set; no write sent. Trace: {}", trace.display());
        }
        Outcome::Verified(value) => {
            print_value(&value);
            println!("Readback verified. Trace: {}", trace.display());
        }
    }
    Ok(())
}

fn absolute_file(path: &Path) -> Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Ok(parent
        .canonicalize()?
        .join(path.file_name().ok_or("expected a file path")?))
}

fn print_value(value: &Value) {
    match value {
        Value::Choice(label) => println!("Value: {label}"),
        Value::TpmsIds(ids) => print_ids(ids),
    }
}

fn print_ids(ids: &[u32]) {
    for id in ids {
        println!("{id:08X} (decimal {id})");
    }
}

fn require_sim(sim: bool) -> Result<()> {
    if sim {
        Ok(())
    } else {
        Err("Coding on real hardware is disabled. Use --sim or an offline --dry-run.".into())
    }
}

fn service<T>(
    result: std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>,
) -> Result<T> {
    result.map_err(|err| -> Box<dyn std::error::Error> { err })
}
