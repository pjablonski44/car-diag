use crate::state::Model;
use cd_adapter::{Adapter, CanBus, UdsTarget};
use cd_db::overlay::{self, Did, Signal};
use cd_diag::{oem, read, recipe};
use cd_transport::Transport;
use eframe::egui;
use std::time::Duration;

#[derive(Debug)]
pub(crate) enum Action {
    Direct {
        target: UdsTarget,
        did: u16,
    },
    Overlay {
        selector: String,
        ecu: String,
        did: u16,
    },
    Recipe {
        selector: String,
        name: String,
        samples: u16,
        interval_ms: u64,
    },
    Probe(UdsTarget),
}

pub(crate) fn execute(
    adapter: &mut Adapter<impl Transport>,
    action: Action,
    sim: bool,
) -> (Vec<String>, Result<(), String>) {
    let mut rows = Vec::new();
    let result = run(adapter, action, sim, &mut rows).map_err(|err| err.to_string());
    (rows, result)
}

fn run(
    adapter: &mut Adapter<impl Transport>,
    action: Action,
    sim: bool,
    rows: &mut Vec<String>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let read = |adapter: &mut Adapter<_>, target: UdsTarget, did, rows: &mut Vec<String>| {
        let bytes = adapter.uds(target)?.read_did(did)?;
        rows.push(format!(
            "{} {:03X} DID {did:04X}: {bytes:02X?}",
            target.bus, target.response_id
        ));
        Ok::<_, cd_adapter::Error>(bytes)
    };
    match action {
        Action::Direct { target, did } => {
            read(adapter, target, did, rows)?;
        }
        Action::Overlay { selector, ecu, did } => {
            let overlay = oem::load_overlay(&selector, sim)?;
            let (target, definition) = oem::read_target(&overlay, &ecu, did, sim)?;
            rows.push(format!(
                "Overlay {} ({}) · {}",
                overlay.id,
                status(overlay.verified),
                overlay.source
            ));
            describe(definition, rows);
            let bytes = read(adapter, target, did, rows)?;
            for field in &definition.fields {
                let reading = field
                    .decode(&bytes)
                    .ok_or("DID data does not match overlay field")?;
                rows.push(format!(
                    "{}: {} {}",
                    reading.label, reading.value, reading.unit
                ));
            }
        }
        Action::Recipe {
            selector,
            name,
            samples,
            interval_ms,
        } => {
            let overlay = oem::load_overlay(&selector, sim)?;
            let recipe = oem::select_recipe(&overlay, &name, sim)?;
            rows.push(format!(
                "Overlay {} ({}) · {}",
                overlay.id,
                status(overlay.verified),
                overlay.source
            ));
            rows.push(format!("{}: {}", recipe.id, recipe.description));
            recipe::run(
                adapter,
                &overlay,
                recipe,
                samples,
                Duration::from_millis(interval_ms),
                |observation| {
                    let signal = match observation.watch.signal {
                        Signal::Did { id } => format!("DID {id:04X}"),
                        Signal::Pid { id } => format!("PID {id:02X}"),
                    };
                    let [min, max] = observation.watch.expected;
                    let value = match observation.result {
                        Ok(measurement) => format!(
                            "{} = {:.3} {} ({})",
                            measurement.reading.label,
                            measurement.reading.value,
                            measurement.reading.unit,
                            if measurement.within_range {
                                "within range"
                            } else {
                                "outside range"
                            },
                        ),
                        Err(err) => format!("unavailable ({err})"),
                    };
                    rows.push(format!(
                        "Sample {} · {} {signal}: {value}; expected {min}–{max}",
                        observation.sample, observation.ecu.name
                    ));
                    rows.push(observation.watch.interpretation.clone());
                    if let Some(did) = observation.did {
                        describe(did, rows);
                    }
                },
            )?;
        }
        Action::Probe(target) => {
            let result = read::probe_named(adapter, target)?;
            rows.push(format!(
                "{} {:03X}: {}",
                target.bus,
                target.response_id,
                if result {
                    "Responded to read-only probe"
                } else {
                    "No matching reply; not proof of a fault"
                }
            ));
        }
    }
    Ok(())
}

fn describe(did: &Did, rows: &mut Vec<String>) {
    rows.push(format!(
        "{} ({}) · {}",
        did.description,
        status(did.verified),
        did.source
    ));
    rows.extend(did.hints.iter().cloned());
}

fn status(verified: bool) -> &'static str {
    if verified {
        "verified"
    } else {
        "unverified"
    }
}

pub(crate) struct Form {
    selector: String,
    ecu: String,
    did: String,
    recipe: String,
    samples: u16,
    interval_ms: u64,
    request: String,
    response: String,
    bus: Option<CanBus>,
    pub rows: Vec<String>,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            selector: String::new(),
            ecu: String::new(),
            did: String::new(),
            recipe: String::new(),
            samples: 3,
            interval_ms: 500,
            request: String::new(),
            response: String::new(),
            bus: None,
            rows: Vec::new(),
        }
    }
}

impl Form {
    pub fn select_module(&mut self, target: UdsTarget) {
        self.request = format!("{:X}", target.request_id);
        self.response = format!("{:X}", target.response_id);
        self.bus = Some(target.bus);
    }
}

fn field(ui: &mut egui::Ui, name: &str, value: &mut String) {
    ui.horizontal(|ui| {
        let label = ui.label(name);
        ui.text_edit_singleline(value).labelled_by(label.id);
    });
}

fn hex(value: &str) -> Option<u16> {
    let value = value.trim();
    u16::from_str_radix(
        value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .unwrap_or(value),
        16,
    )
    .ok()
}

pub(crate) fn bus_picker(
    ui: &mut egui::Ui,
    label: &str,
    selection: &mut Option<CanBus>,
    fallback: &str,
) {
    egui::ComboBox::from_label(label)
        .selected_text(selection.map_or_else(|| fallback.into(), |bus| bus.to_string()))
        .show_ui(ui, |ui| {
            ui.selectable_value(selection, None, fallback);
            for bus in [CanBus::HsCan, CanBus::MsCan] {
                ui.selectable_value(selection, Some(bus), bus.to_string());
            }
        });
}

pub(crate) fn show(ui: &mut egui::Ui, model: &mut Model) {
    ui.label("After OEM operations the adapter returns to its normal OBD mode. Run the connection test first.");
    let default_bus = model.default_bus();
    let form = &mut model.oem;
    let mut action = None;
    ui.add_enabled_ui(model.adapter_ready && model.busy.is_none(), |ui| {
        egui::ComboBox::from_label("Bundled overlay")
            .selected_text(if form.selector.is_empty() {
                "Choose overlay"
            } else {
                &form.selector
            })
            .show_ui(ui, |ui| {
                for overlay in overlay::bundled() {
                    if ui
                        .selectable_value(&mut form.selector, overlay.id.clone(), &overlay.id)
                        .changed()
                    {
                        form.ecu.clear();
                        form.recipe.clear();
                    }
                }
            });
        field(ui, "Overlay ID or JSON path", &mut form.selector);
        if let Some(overlay) = overlay::bundled()
            .iter()
            .find(|item| item.id == form.selector)
        {
            egui::ComboBox::from_label("Bundled ECU")
                .selected_text(if form.ecu.is_empty() {
                    "Choose ECU"
                } else {
                    &form.ecu
                })
                .show_ui(ui, |ui| {
                    for ecu in &overlay.ecus {
                        ui.selectable_value(
                            &mut form.ecu,
                            ecu.id.clone(),
                            format!("{} ({})", ecu.name, ecu.id),
                        );
                    }
                });
            if let Some(ecu) = overlay.ecu(&form.ecu) {
                egui::ComboBox::from_label("Bundled DID")
                    .selected_text(&form.did)
                    .show_ui(ui, |ui| {
                        for did in &ecu.dids {
                            ui.selectable_value(
                                &mut form.did,
                                format!("{:04X}", did.did),
                                format!("{:04X} · {}", did.did, did.description),
                            );
                        }
                    });
            }
            egui::ComboBox::from_label("Bundled recipe")
                .selected_text(if form.recipe.is_empty() {
                    "Choose recipe"
                } else {
                    &form.recipe
                })
                .show_ui(ui, |ui| {
                    for recipe in &overlay.recipes {
                        ui.selectable_value(&mut form.recipe, recipe.id.clone(), &recipe.id);
                    }
                });
        }
        field(ui, "ECU ID", &mut form.ecu);
        field(ui, "DID (hex)", &mut form.did);
        if let Some(did) = hex(&form.did) {
            if ui
                .add_enabled(
                    !form.selector.trim().is_empty() && !form.ecu.trim().is_empty(),
                    egui::Button::new("Read overlay DID"),
                )
                .clicked()
            {
                action = Some(Action::Overlay {
                    selector: form.selector.trim().into(),
                    ecu: form.ecu.trim().into(),
                    did,
                });
            }
        }
        field(ui, "Recipe ID", &mut form.recipe);
        ui.horizontal(|ui| {
            let label = ui.label("Samples");
            ui.add(egui::DragValue::new(&mut form.samples).range(1..=u16::MAX))
                .labelled_by(label.id);
            let label = ui.label("Interval (ms)");
            ui.add(egui::DragValue::new(&mut form.interval_ms))
                .labelled_by(label.id);
        });
        if ui
            .add_enabled(
                !form.selector.trim().is_empty() && !form.recipe.trim().is_empty(),
                egui::Button::new("Run recipe"),
            )
            .clicked()
        {
            action = Some(Action::Recipe {
                selector: form.selector.trim().into(),
                name: form.recipe.trim().into(),
                samples: form.samples,
                interval_ms: form.interval_ms,
            });
        }
        ui.separator();
        ui.heading("Direct physical address");
        field(ui, "Request ID (hex)", &mut form.request);
        field(ui, "Response ID (hex)", &mut form.response);
        bus_picker(
            ui,
            "CAN bus",
            &mut form.bus,
            &format!("Connection default ({default_bus})"),
        );
        let target = hex(&form.request)
            .zip(hex(&form.response))
            .map(|(request, response)| UdsTarget {
                bus: form.bus.unwrap_or(default_bus),
                request_id: request.into(),
                response_id: response.into(),
            });
        if let (Some(target), Some(did)) = (target, hex(&form.did)) {
            if ui.button("Read direct DID").clicked() {
                action = Some(Action::Direct { target, did });
            }
        }
        if let Some(target) = target {
            if ui.button("Test ECU on selected bus").clicked() {
                action = Some(Action::Probe(target));
            }
        }
    });
    for row in &form.rows {
        ui.label(row);
    }
    if let Some(action) = action {
        model.request_oem(action);
    }
}
