use crate::{state::Model, worker::Job};
use cd_db::{coding::Layout, overlay};
use cd_diag::coding::{self, Backup, Change, Outcome, Target, Update, Value};
use cd_sim::Vehicle;
use eframe::egui;
use std::{fs::File, path::PathBuf};

#[derive(Debug, Clone)]
pub(crate) enum Input {
    Choice(String),
    Ids(Vec<u32>),
    Csv(PathBuf),
    Restore(PathBuf),
    Saved(Box<Backup>),
}

#[derive(Debug, Clone)]
pub(crate) struct Draft {
    pub selection: (String, String),
    pub state: Option<PathBuf>,
    pub backup: Option<PathBuf>,
    pub trace: Option<PathBuf>,
    pub input: Input,
}

#[derive(Debug)]
pub(crate) enum Action {
    Init(PathBuf),
    Read((String, String), Option<PathBuf>),
    Preview(Draft),
    Apply(Draft),
}

#[derive(Debug)]
pub(crate) enum Output {
    Message(String),
    Read(String),
    Preview(Draft, String),
    Applied(String, Option<PathBuf>, String),
}

#[derive(Default)]
pub(crate) struct Form {
    selection: (String, String),
    choice: String,
    state: String,
    backup: String,
    trace: String,
    csv: String,
    restore: String,
    use_ranking: bool,
    pub message: String,
    current: Option<String>,
    evidence: String,
    pub pending: Option<Draft>,
    pub applying: bool,
}

impl Form {
    pub fn apply(&mut self, output: Output) {
        match output {
            Output::Message(message) => self.message = message,
            Output::Read(value) => {
                self.current = Some(value);
                self.message.clear();
            }
            Output::Preview(draft, message) => {
                self.pending = Some(draft);
                self.message = message;
            }
            Output::Applied(message, backup, evidence) => {
                self.message = message;
                self.current = None;
                self.evidence = evidence;
                if let Some(backup) = backup {
                    self.restore = backup.display().to_string();
                    self.backup.clear();
                    self.trace.clear();
                }
            }
        }
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub(crate) fn execute(action: Action) -> Result<Output> {
    match action {
        Action::Init(path) => {
            coding::init_simulator_state(&path)?;
            Ok(Output::Message(format!(
                "Created simulator state: {}",
                path.display()
            )))
        }
        Action::Read((overlay, procedure), path) => {
            let mut vehicle = Vehicle::default();
            if let Some(path) = path {
                let state = coding::preflight_paths(Some(&path), None, None)?
                    .state
                    .ok_or("Missing simulator state")?;
                vehicle = vehicle.with_coding_state(state.state);
            }
            Ok(Output::Read(display(
                &Target::lookup(&overlay, &procedure)?.read(&mut vehicle)?,
            )))
        }
        Action::Preview(draft) => update(draft, false),
        Action::Apply(draft) => update(draft, true),
    }
}

fn update(mut draft: Draft, apply: bool) -> Result<Output> {
    if let Input::Csv(path) = &draft.input {
        draft.input = Input::Ids(coding::ids_from_export(File::open(path)?)?);
    }
    if let Input::Restore(path) = &draft.input {
        draft.input = Input::Saved(Box::new(Backup::load(path)?));
    }
    let saved = match &draft.input {
        Input::Saved(saved) => Some(saved),
        _ => None,
    };
    let target = match &saved {
        Some(saved) => Target::lookup(&saved.overlay, &saved.procedure)?,
        None => Target::lookup(&draft.selection.0, &draft.selection.1)?,
    };
    let change = match &draft.input {
        Input::Choice(choice) => Update::Write(Change::Choice(choice)),
        Input::Ids(ids) => Update::Write(Change::TpmsIds(ids)),
        _ => Update::Restore(saved.ok_or("Missing restore backup")?),
    };
    change.validate(&target)?;
    let paths = coding::preflight_paths(
        draft.state.as_deref(),
        draft.backup.as_deref(),
        draft.trace.as_deref(),
    )?;
    if !apply {
        let requested = match change {
            Update::Write(Change::Choice(choice)) => choice.to_owned(),
            Update::Write(Change::TpmsIds(ids)) => display(&Value::TpmsIds(ids.to_vec())),
            Update::Restore(_) => "restore the saved value".into(),
        };
        let message = format!(
            "{}/{}: {requested}. Dry run: no transport opened and no files written.",
            target.overlay_id(),
            target.procedure().id,
        );
        return Ok(Output::Preview(draft, message));
    }
    let backup = paths.backup.as_deref().ok_or("Missing backup path")?;
    let trace = paths.trace.as_deref().ok_or("Missing trace path")?;
    let mut evidence = String::new();
    let outcome = paths.update(&target, change, |saved, desired| {
        evidence = format!(
            "Backup: {}\nTrace: {}\nPrevious bytes: {:02X?} → {:02X?}",
            backup.display(),
            trace.display(),
            saved.raw,
            desired,
        );
        if let Some(reason) = &saved.reason {
            evidence.push_str(&format!(
                "\nWarning: {reason}; exact raw bytes were backed up."
            ));
        }
        true
    });
    let (result, value, saved) = match outcome {
        Ok(Outcome::Verified(value)) => ("Readback verified", value, paths.backup),
        Ok(Outcome::Unchanged(value)) => ("Already set; no write sent", value, paths.backup),
        Err(err) => return Err(format!("{err}\n{evidence}").into()),
    };
    Ok(Output::Applied(
        format!("{result}: {}", display(&value)),
        saved,
        evidence,
    ))
}

fn display(value: &Value) -> String {
    match value {
        Value::Choice(choice) => choice.clone(),
        Value::TpmsIds(ids) => ids
            .iter()
            .map(|id| format!("{id:08X} ({id})"))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn path(value: &str) -> Option<PathBuf> {
    (!value.trim().is_empty()).then(|| PathBuf::from(value.trim()))
}

fn input(ui: &mut egui::Ui, label: &str, value: &mut String) -> bool {
    ui.horizontal(|ui| {
        let label = ui.label(label);
        ui.text_edit_singleline(value)
            .labelled_by(label.id)
            .changed()
    })
    .inner
}

pub(crate) fn show(ui: &mut egui::Ui, model: &mut Model) {
    ui.label("Simulator only. Vehicle coding is disabled because the bundled procedures and mappings are synthetic.");
    if !model.sim {
        ui.label(
            "Enable Simulator mode to initialize, read, write or restore a simulated vehicle.",
        );
    }
    let mut job = None;
    let form = &mut model.coding;
    ui.strong("1. Select a simulator procedure");
    let mut selection = form.selection.clone();
    ui.add_enabled_ui(model.busy.is_none() && form.pending.is_none(), |ui| {
        egui::ComboBox::from_label("Procedure")
            .selected_text(if selection.1.is_empty() {
                "Choose procedure".into()
            } else {
                format!("{}/{}", selection.0, selection.1)
            })
            .show_ui(ui, |ui| {
                for overlay in overlay::bundled() {
                    for procedure in &overlay.coding {
                        ui.selectable_value(
                            &mut selection,
                            (overlay.id.clone(), procedure.id.clone()),
                            format!("{}/{}", overlay.id, procedure.id),
                        );
                    }
                }
            })
    });
    if selection != form.selection {
        form.selection = selection;
        form.choice.clear();
        form.message.clear();
        form.current = None;
        form.pending = None;
    }
    ui.add_enabled_ui(
        model.sim && model.busy.is_none() && form.pending.is_none(),
        |ui| {
            if input(ui, "Simulator state path", &mut form.state) {
                form.current = None;
            }
            let state = path(&form.state);
            if let Some(state) = state.clone() {
                if ui.button("Initialize new state").clicked() {
                    job = Some(Action::Init(state));
                }
            }
            if let Ok(target) = Target::lookup(&form.selection.0, &form.selection.1) {
                let procedure = target.procedure();
                ui.label(format!(
                    "{} · {} · DID {:04X} · {}",
                    procedure.ecu,
                    target.address().bus,
                    procedure.did,
                    procedure.source
                ));
                ui.label(if procedure.verified {
                    "Verified procedure metadata"
                } else {
                    "Unverified procedure metadata"
                });
                ui.strong("2. Read the current value and choose a new one");
                ui.label(form.current.as_ref().map_or_else(
                    || "Current value: not read".into(),
                    |value| format!("Current value: {value}"),
                ));
                if ui.button("Read current value").clicked() {
                    job = Some(Action::Read(form.selection.clone(), state.clone()));
                }
            }
            let make = |form: &Form, input| Draft {
                selection: form.selection.clone(),
                state: state.clone(),
                backup: path(&form.backup),
                trace: path(&form.trace),
                input,
            };
            if let Ok(target) = Target::lookup(&form.selection.0, &form.selection.1) {
                let proposed = match &target.procedure().layout {
                    Layout::Choice { values, .. } => {
                        egui::ComboBox::from_label("New value")
                            .selected_text(if form.choice.is_empty() {
                                "Choose value"
                            } else {
                                &form.choice
                            })
                            .show_ui(ui, |ui| {
                                for value in values {
                                    ui.selectable_value(
                                        &mut form.choice,
                                        value.label.clone(),
                                        &value.label,
                                    );
                                }
                            });
                        (!form.choice.is_empty()).then(|| Input::Choice(form.choice.clone()))
                    }
                    Layout::TpmsIds { min_ids, slots, .. } => {
                        ui.label(format!("Bank accepts {min_ids}–{slots} sensor IDs."));
                        let candidates = model.tpms.analysis.as_ref().and_then(|a| {
                            (!a.suggestions.is_empty())
                                .then(|| {
                                    a.suggestions
                                        .iter()
                                        .map(|id| u32::try_from(id.0))
                                        .collect::<std::result::Result<Vec<_>, _>>()
                                        .ok()
                                })
                                .flatten()
                        });
                        ui.add_enabled(
                            candidates.is_some(),
                            egui::Checkbox::new(
                                &mut form.use_ranking,
                                "Use latest TPMS ranked suggestions",
                            ),
                        );
                        if let Some(ids) = candidates.filter(|_| form.use_ranking) {
                            ui.label(display(&Value::TpmsIds(ids.clone())));
                            Some(Input::Ids(ids))
                        } else {
                            input(ui, "TPMS ranking CSV path", &mut form.csv);
                            path(&form.csv).map(Input::Csv)
                        }
                    }
                };
                ui.strong("3. Set evidence paths and preview");
                input(ui, "New backup path", &mut form.backup);
                input(ui, "New trace path", &mut form.trace);
                if let Some(proposed) = proposed {
                    if ui.button("Preview change").clicked() {
                        job = Some(Action::Preview(make(form, proposed)));
                    }
                }
            } else if !form.restore.is_empty() {
                input(ui, "New backup path", &mut form.backup);
                input(ui, "New trace path", &mut form.trace);
            }
            ui.strong("4. Review readback or restore");
            input(ui, "Restore from backup path", &mut form.restore);
            if let Some(backup) = path(&form.restore) {
                if ui.button("Preview restore").clicked() {
                    job = Some(Action::Preview(make(form, Input::Restore(backup))));
                }
            }
        },
    );
    if !form.message.is_empty() {
        ui.label(&form.message);
    }
    if !form.evidence.is_empty() {
        ui.collapsing("Last operation evidence and raw bytes", |ui| {
            ui.label(&form.evidence);
        });
    }
    if let Some(draft) = form.pending.clone() {
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::unique("coding-confirm")).show(ui.ctx(), |ui| {
            let restore = matches!(draft.input, Input::Saved(_));
            ui.heading(if restore {
                "Confirm simulated restore"
            } else {
                "Confirm simulated write"
            });
            if !restore {
                ui.label(form.current.as_ref().map_or_else(
                    || "Before: not read in this view".into(),
                    |value| format!("Before (last read): {value}"),
                ));
            } else if let Input::Saved(saved) = &draft.input {
                ui.collapsing("Saved raw bytes", |ui| {
                    ui.monospace(format!("{:02X?}", saved.raw));
                });
            }
            ui.label(&form.message);
            if let Some(backup) = &draft.backup {
                ui.label(format!("Backup before write: {}", backup.display()));
            }
            let ready = draft.state.is_some() && draft.backup.is_some() && draft.trace.is_some();
            if !ready {
                ui.label(
                    "Set a simulator state, new backup and new trace path to apply this preview.",
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        ready && model.sim,
                        egui::Button::new(if restore {
                            "Restore backup"
                        } else {
                            "Write and verify"
                        }),
                    )
                    .clicked()
                {
                    job = Some(Action::Apply(draft));
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if cancel || modal.should_close() {
            form.pending = None;
        }
    }
    if let Some(action) = job {
        let applying = matches!(action, Action::Apply(_));
        if model.send(Job::Coding(action), "Running simulator coding workflow") {
            model.coding.pending = None;
            model.coding.applying = applying;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn confirmed_preview_writes_and_restores_persistent_simulator_state() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("car-diag-gui-coding-{stamp}"));
        std::fs::create_dir(&dir).unwrap();
        let selection = ("lexus-lx570-2013".into(), "auto-lock".into());
        let state = Some(dir.join("state.json"));
        let backup = dir.join("before.json");
        let trace = dir.join("write.jsonl");
        execute(Action::Init(state.clone().unwrap())).unwrap();
        let read = || {
            let Output::Read(value) =
                execute(Action::Read(selection.clone(), state.clone())).unwrap()
            else {
                panic!("expected a current value");
            };
            value
        };
        let initial = read();
        let value = if initial.ends_with("20 km/h") {
            "15 km/h"
        } else {
            "20 km/h"
        };
        let draft = Draft {
            selection: selection.clone(),
            state: state.clone(),
            backup: Some(backup.clone()),
            trace: Some(trace.clone()),
            input: Input::Choice(value.into()),
        };
        let Output::Preview(confirmed, _) = execute(Action::Preview(draft)).unwrap() else {
            panic!("expected preview");
        };
        assert!(!backup.exists() && !trace.exists());
        assert_eq!(read(), initial);
        let Output::Applied(result, Some(saved), evidence) =
            execute(Action::Apply(confirmed)).unwrap()
        else {
            panic!("expected verified write");
        };
        assert!(result.contains("Readback verified"));
        assert!(evidence.contains("Previous bytes:"));
        assert!(read().ends_with(value));
        let restore = Draft {
            selection: selection.clone(),
            state: state.clone(),
            backup: Some(dir.join("before-restore.json")),
            trace: Some(dir.join("restore.jsonl")),
            input: Input::Restore(saved),
        };
        let Output::Preview(confirmed, _) = execute(Action::Preview(restore)).unwrap() else {
            panic!("expected restore preview");
        };
        execute(Action::Apply(confirmed)).unwrap();
        assert_eq!(read(), initial);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checklist_keeps_readback_and_restorable_path_separate_from_raw_evidence() {
        let mut form = Form::default();
        form.apply(Output::Read("Off".into()));
        assert_eq!(form.current.as_deref(), Some("Off"));
        form.apply(Output::Applied(
            "Readback verified: 15 km/h".into(),
            Some("before.json".into()),
            "Previous bytes: [00] → [01]".into(),
        ));
        assert!(form.current.is_none());
        assert_eq!(form.restore, "before.json");
        assert_eq!(form.message, "Readback verified: 15 km/h");
        assert!(form.evidence.contains("[00] → [01]"));
    }
}
