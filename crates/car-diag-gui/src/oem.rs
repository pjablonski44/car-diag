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
    show_advanced: bool,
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
            show_advanced: false,
            rows: Vec::new(),
        }
    }
}

impl Form {
    pub fn select_module(&mut self, target: UdsTarget) {
        self.request = format!("{:X}", target.request_id);
        self.response = format!("{:X}", target.response_id);
        self.bus = Some(target.bus);
        self.show_advanced = true;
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

fn signal_label<'a>(overlay: &'a overlay::Overlay, watch: &overlay::Watch) -> (String, &'a str) {
    let (name, field) = match watch.signal {
        Signal::Pid { id } => (
            cd_db::generic()
                .pid(id)
                .map_or_else(|| format!("PID {id:02X}"), |pid| pid.name.clone()),
            cd_db::generic()
                .pid(id)
                .and_then(|pid| pid.fields.get(watch.field)),
        ),
        Signal::Did { id } => {
            let did = overlay.ecu(&watch.ecu).and_then(|ecu| ecu.did(id));
            (
                did.map_or_else(|| format!("DID {id:04X}"), |did| did.description.clone()),
                did.and_then(|did| did.fields.get(watch.field)),
            )
        }
    };
    (name, field.map_or("", |field| field.unit.as_str()))
}

pub(crate) fn show(ui: &mut egui::Ui, model: &mut Model) {
    ui.label("After OEM operations the adapter returns to its normal OBD mode. Run the connection test first.");
    let default_bus = model.default_bus();
    let form = &mut model.oem;
    let mut action = None;
    let ready = model.adapter_ready && model.busy.is_none();
    ui.heading("Diagnose a symptom");
    ui.label("Choose a recipe for the matching vehicle. Expected ranges and interpretation are hints, not a diagnosis.");
    let bundled = overlay::bundled();
    let selected_recipe = bundled
        .iter()
        .find(|overlay| overlay.id == form.selector)
        .and_then(|overlay| overlay.recipe(&form.recipe));
    egui::ComboBox::from_label("Symptom recipe")
        .selected_text(selected_recipe.map_or("Choose a recipe", |recipe| &recipe.description))
        .show_ui(ui, |ui| {
            for overlay in bundled.iter().filter(|overlay| !overlay.recipes.is_empty()) {
                ui.strong(format!(
                    "{} {} {} · {}",
                    overlay.vehicle.year,
                    overlay.vehicle.make,
                    overlay.vehicle.model,
                    overlay.vehicle.engine
                ));
                for recipe in &overlay.recipes {
                    if ui
                        .selectable_label(
                            form.selector == overlay.id && form.recipe == recipe.id,
                            &recipe.description,
                        )
                        .clicked()
                    {
                        form.selector.clone_from(&overlay.id);
                        form.recipe.clone_from(&recipe.id);
                        form.ecu.clear();
                        form.rows.clear();
                    }
                }
            }
        });
    if let Some((overlay, recipe)) = bundled
        .iter()
        .find(|overlay| overlay.id == form.selector)
        .and_then(|overlay| overlay.recipe(&form.recipe).map(|recipe| (overlay, recipe)))
    {
        ui.label(format!(
            "{} · {} · {}",
            overlay.id,
            status(overlay.verified),
            overlay.source
        ));
        if overlay.simulator_only {
            ui.label("Synthetic recipe — simulator only.");
        }
        for watch in &recipe.watches {
            let (name, unit) = signal_label(overlay, watch);
            let [min, max] = watch.expected;
            ui.label(format!("{name} · expected {min}–{max} {unit}"));
        }
        ui.small("Results show each sample as within range, outside range, or unavailable, followed by the overlay's interpretation.");
    }
    ui.horizontal(|ui| {
        let label = ui.label("Samples");
        ui.add(egui::DragValue::new(&mut form.samples).range(1..=u16::MAX))
            .labelled_by(label.id);
        let label = ui.label("Interval (ms)");
        ui.add(egui::DragValue::new(&mut form.interval_ms))
            .labelled_by(label.id);
    });
    let recipe_allowed = bundled
        .iter()
        .find(|overlay| overlay.id == form.selector)
        .is_none_or(|overlay| oem::select_recipe(overlay, &form.recipe, model.sim).is_ok());
    if ui
        .add_enabled(
            ready
                && recipe_allowed
                && !form.selector.trim().is_empty()
                && !form.recipe.trim().is_empty(),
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
    ui.toggle_value(
        &mut form.show_advanced,
        "Advanced: overlay, DID and direct address",
    );
    if form.show_advanced {
        ui.add_enabled_ui(ready, |ui| {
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
                    addressing: Default::default(),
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
    }
    for row in &form.rows {
        ui.label(row);
    }
    if let Some(action) = action {
        model.request_oem(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{kittest::Queryable, Harness};

    #[test]
    fn overlay_gui_reads_addressed_dids_only_with_simulation_enabled() {
        let mut adapter = Adapter::new(
            cd_sim::Vehicle::default().transport(),
            std::time::Duration::from_millis(250),
        );
        adapter.initialize().unwrap();
        let selector = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../cd-diag/tests/addressing-overlay.json"
        );
        for (ecu, did) in [("can29", 0xf1a0), ("isotp", 0xf1a1), ("combined", 0xf1a2)] {
            let action = || Action::Overlay {
                selector: selector.into(),
                ecu: ecu.into(),
                did,
            };
            let (rows, result) = execute(&mut adapter, action(), true);
            assert_eq!(result, Ok(()));
            assert!(rows.iter().any(|row| row == "Synthetic value: 772 V"));
            let (_, result) = execute(&mut adapter, action(), false);
            assert!(result
                .unwrap_err()
                .contains("unverified simulator-only overlay"));
        }
    }

    #[test]
    fn capture_backed_overlays_show_decoded_readings_in_simulation() {
        let mut adapter = Adapter::new(
            cd_sim::Vehicle::default().transport(),
            Duration::from_millis(250),
        );
        adapter.initialize().unwrap();
        let charge = "Displayed state of charge: ";
        for (selector, ecu, did, prefix, suffix, expected) in [
            ("hyundai-ioniq-5-2022", "bms", 0x0105, charge, " %", 72.0),
            (
                "chevrolet-bolt-ev-2017",
                "hpcm2",
                0x8334,
                charge,
                " %",
                80.0,
            ),
            (
                "ford-mustang-mach-e-2021",
                "becm",
                0x4845,
                charge,
                " %",
                62.0,
            ),
            (
                "kia-ev6-2022",
                "bms",
                0x0106,
                "A/C compressor speed: ",
                " rpm",
                1200.0,
            ),
            (
                "mercedes-benz-eqb-2024",
                "hv-battery",
                0x6050,
                "Pack state of charge: ",
                " %",
                65.0,
            ),
            ("nissan-leaf-2022", "meter", 0x0e2d, charge, " %", 68.0),
            (
                "renault-zoe-2017",
                "power-electronics",
                0x3204,
                "High-voltage battery current: ",
                " A",
                -10.0,
            ),
            (
                "opel-corsa-e-2020",
                "hv-battery",
                0xd410,
                "Calibrated state of charge: ",
                " %",
                58.5,
            ),
            (
                "subaru-outback-2013",
                "engine",
                0x10e7,
                "Engine oil temperature: ",
                " °C",
                93.0,
            ),
            (
                "mazda-cx5-2022",
                "engine",
                0x0917,
                "Throttle position sensor 1 voltage: ",
                " V",
                0.64,
            ),
            (
                "jeep-wrangler-2020",
                "engine",
                0x15d4,
                "Charge-air coolant pump speed: ",
                " rpm",
                2400.0,
            ),
            (
                "gmc-sierra-1500-2022",
                "bcm",
                0x5005,
                "Front left tire pressure: ",
                " kPa",
                225.0,
            ),
            (
                "ram-1500-2022",
                "engine",
                0x14b1,
                "Filtered throttle inlet air temperature: ",
                " °C",
                26.0,
            ),
            (
                "audi-q4-e-tron-2024",
                "climate",
                0x2603,
                "A/C compressor speed: ",
                " rpm",
                1200.0,
            ),
            (
                "skoda-enyaq-2021",
                "climate",
                0x260c,
                "Front left deflector temperature: ",
                " °C",
                33.3,
            ),
            (
                "cupra-born-2022",
                "climate",
                0x27c4,
                "Interior humidity: ",
                " %",
                56.0,
            ),
            (
                "seat-leon-2018",
                "engine",
                0x102a,
                "Accelerator pedal sensor 1 voltage: ",
                " mV",
                750.0,
            ),
            (
                "dacia-duster-2018",
                "engine",
                0x2007,
                "Estimated engine oil temperature: ",
                " °C",
                82.0,
            ),
            (
                "peugeot-208-2021",
                "engine",
                0xd78a,
                "Service battery voltage: ",
                " V",
                13.5,
            ),
            (
                "buick-encore-2021",
                "engine",
                0x1154,
                "Calculated engine oil temperature: ",
                " °C",
                90.0,
            ),
            (
                "volvo-v60-2015",
                "cem",
                0x402a,
                "Battery voltage: ",
                " V",
                13.5,
            ),
            (
                "honda-cr-v-hybrid-2024",
                "engine",
                0x2611,
                "Air/gas ratio: ",
                " ratio",
                32768.0 * 29.4 / 65535.0,
            ),
            (
                "honda-cr-v-hybrid-2024",
                "engine",
                0x2660,
                "Time since engine start: ",
                " s",
                1200.0,
            ),
            (
                "fiat-500e-2022",
                "bcm",
                0x1004,
                "Low-voltage battery voltage: ",
                " V",
                13.5,
            ),
            (
                "bmw-i3-2021",
                "battery",
                0xdd68,
                "High-voltage battery voltage: ",
                " V",
                360.0,
            ),
            (
                "bmw-i3-2021",
                "battery",
                0xddbc,
                "High-voltage battery state of charge: ",
                " %",
                65.0,
            ),
            (
                "toyota-corolla-cross-2025-hybrid-captures",
                "hybrid",
                0x1040,
                "Transaxle oil temperature: ",
                " °C",
                50.0,
            ),
            (
                "toyota-corolla-cross-2025-hybrid-captures",
                "hybrid",
                0x10b2,
                "Inverter coolant temperature: ",
                " °C",
                40.0,
            ),
            (
                "volkswagen-id4-2023",
                "climate",
                0x2603,
                "A/C compressor speed: ",
                " rpm",
                1200.0,
            ),
            (
                "volkswagen-id4-2023",
                "climate",
                0x260a,
                "Outside temperature from cabin sensor: ",
                " °C",
                22.0,
            ),
            (
                "lexus-nx-2024",
                "hybrid",
                0x1040,
                "Transaxle oil temperature: ",
                " °C",
                50.0,
            ),
            (
                "lexus-nx-2024",
                "hybrid",
                0x10b2,
                "Inverter coolant temperature: ",
                " °C",
                40.0,
            ),
        ] {
            let (rows, result) = execute(
                &mut adapter,
                Action::Overlay {
                    selector: selector.into(),
                    ecu: ecu.into(),
                    did,
                },
                true,
            );
            result.unwrap();
            assert!(rows.iter().any(|row| row.contains("unverified")));
            let reading: f64 = rows
                .iter()
                .find_map(|row| row.strip_prefix(prefix))
                .and_then(|row| row.strip_suffix(suffix))
                .unwrap()
                .parse()
                .unwrap();
            assert!((reading - expected).abs() < 1e-9, "{rows:?}");
        }
    }

    #[test]
    fn named_recipe_shows_expected_signals_without_opening_advanced() {
        let (mut model, jobs, _) = crate::state::tests::fixture();
        model.oem.selector = "vw-golf-2015".into();
        model.oem.recipe = "lambda-fuel-use".into();
        let harness = Harness::builder()
            .with_size(egui::vec2(1000., 720.))
            .build_ui_state(show, model);
        harness.get_by_label("Diagnose a symptom");
        harness.get_by_label("Synthetic recipe — simulator only.");
        harness.get_by_label("Run recipe");
        assert!(!harness.state().oem.show_advanced);
        assert!(jobs.try_recv().is_err());
    }
}
