use crate::{
    help,
    state::{Model, Screen},
    worker::{Job, Kind},
};
use eframe::egui::{self, Color32, RichText, Ui};

const NAVY: Color32 = Color32::from_rgb(18, 34, 56);
const TEAL: Color32 = Color32::from_rgb(0, 113, 105);
const MUTED: Color32 = Color32::from_rgb(79, 99, 120);

pub(crate) fn show(ui: &mut Ui, model: &mut Model) {
    egui::Panel::top("header")
        .frame(egui::Frame::new().fill(NAVY).inner_margin(16))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("CAR DIAGNOSTICS")
                        .size(20.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut sim = model.sim;
                    let busy = model.busy.is_some() || model.tpms.busy;
                    ui.scope(|ui| {
                        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
                        if ui
                            .add_enabled(!busy, egui::Checkbox::new(&mut sim, "Simulator mode"))
                            .changed()
                        {
                            model.set_mode(sim);
                        }
                    });
                    ui.label(
                        RichText::new(if model.sim { "SIMULATION" } else { "HARDWARE" })
                            .strong()
                            .color(if model.sim {
                                Color32::from_rgb(112, 232, 210)
                            } else {
                                Color32::LIGHT_GRAY
                            }),
                    );
                });
            });
        });
    egui::Panel::top("navigation")
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(231, 239, 247))
                .inner_margin(12),
        )
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for screen in Screen::ALL {
                    if ui
                        .selectable_label(model.screen == screen, screen.tab())
                        .clicked()
                    {
                        model.navigate(screen);
                    }
                }
            });
        });
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(249, 251, 253))
                .inner_margin(23),
        )
        .show(ui, |ui| {
            ui.set_max_width(940.0);
            ui.label(
                RichText::new(format!(
                    "WORKSPACE  /  {}",
                    model.screen.tab().to_uppercase()
                ))
                .color(TEAL)
                .strong(),
            );
            ui.heading(RichText::new(model.screen.title()).size(29.0).color(NAVY));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if model.connected {
                        "Connected"
                    } else {
                        "Not connected"
                    })
                    .color(if model.connected { TEAL } else { MUTED }),
                );
                if model.sim {
                    ui.label(RichText::new("No real vehicle communication").color(MUTED));
                }
                if let Some(message) = model.busy {
                    ui.spinner();
                    ui.label(message);
                }
            });
            if let Some(message) = &model.error {
                ui.colored_label(Color32::from_rgb(150, 38, 32), message);
            }
            ui.add_space(12.0);
            ui.separator();
            ui.add_space(10.0);
            egui::ScrollArea::vertical()
                .id_salt(model.screen.tab())
                .show(ui, |ui| match model.screen {
                    Screen::Connection => connection(ui, model),
                    Screen::Vehicle => vehicle(ui, model),
                    Screen::Dtcs => dtcs(ui, model),
                    Screen::Live => live(ui, model),
                    Screen::Help => help::show(ui),
                    Screen::Tpms => crate::tpms_view::show(ui, model),
                    Screen::Coding => crate::coding::show(ui, model),
                    Screen::Oem => crate::oem::show(ui, model),
                });
        });
}

fn section(ui: &mut Ui, title: &str, description: &str) {
    ui.label(RichText::new(title).strong().size(17.0).color(NAVY));
    if !description.is_empty() {
        ui.label(RichText::new(description).color(MUTED));
    }
    ui.add_space(6.0);
}

fn connection(ui: &mut Ui, model: &mut Model) {
    section(
        ui,
        "01  Choose an adapter",
        "Plug in the dongle, park safely and follow the vehicle manual for ignition.",
    );
    let editable = model.busy.is_none() && !model.connected && !model.tpms.busy;
    ui.add_enabled_ui(editable, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [(Kind::Usb, "USB serial"), (Kind::Bluetooth, "Bluetooth RFCOMM"), (Kind::Tcp, "Wi-Fi TCP")] {
                if ui.selectable_label(!model.sim && model.kind == kind, label).clicked() {
                    model.set_mode(false);
                    model.select_kind(kind);
                }
            }
            if ui.selectable_label(model.sim, "Simulator").clicked() { model.set_mode(true); }
        });
        ui.add_space(8.0);
        if model.sim {
            ui.label("Uses built-in synthetic PCM, TCM and ABS. No adapter is required.");
        } else if model.replaying() {
            ui.label("Offline adapter transcript replay. Vehicle writes are disabled.");
        } else if model.kind == Kind::Tcp {
            ui.horizontal(|ui| {
                let label = ui.label("Host and port");
                ui.add(egui::TextEdit::singleline(&mut model.tcp).hint_text("192.168.0.10:35000")).labelled_by(label.id);
            });
            ui.label("Join the dongle’s Wi-Fi and use the endpoint from its manual.");
        } else {
            let ports: Vec<_> = model.visible_ports().cloned().collect();
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("detected").selected_text("Detected serial ports").show_ui(ui, |ui| {
                    if ports.is_empty() { ui.label("None detected"); }
                    for port in &ports { ui.selectable_value(&mut model.serial, port.clone(), port.as_str()); }
                }).response.accessible_name("Detected serial ports");
                if ui.button("Scan ports").clicked() { model.scan(); }
            });
            ui.horizontal(|ui| {
                let label = ui.label("Serial path");
                ui.add(egui::TextEdit::singleline(&mut model.serial).hint_text(if model.kind == Kind::Bluetooth { "/dev/rfcomm0" } else { "/dev/ttyUSB0" })).labelled_by(label.id);
                let label = ui.label("Baud");
                ui.add(egui::DragValue::new(&mut model.baud).range(1200..=1_000_000)).labelled_by(label.id);
            });
            if ports.is_empty() {
                ui.label(if model.kind == Kind::Bluetooth {
                    "Pair the adapter in Ubuntu Bluetooth Settings, expose its SPP serial device, then scan again."
                } else {
                    "No USB serial port detected. Check the cable and port; you can also enter the path manually."
                });
            }
        }
        if !model.sim {
            ui.horizontal(|ui| {
                let label = ui.label("Replay adapter JSONL path (optional)");
                ui.text_edit_singleline(&mut model.replay).labelled_by(label.id);
            });
        }
        if !model.replaying() {
            ui.horizontal(|ui| {
                let label = ui.label("New adapter trace JSONL path (optional)");
                ui.text_edit_singleline(&mut model.trace).labelled_by(label.id);
            });
        }
    });
    for hint in &model.hints {
        if !model.sim && model.kind != Kind::Tcp {
            ui.label(hint);
        }
    }
    ui.add_space(16.0);
    section(ui, "02  Read-only connection test", "The test reports adapter identity, voltage, protocol and ECU responses. It does not send vehicle writes.");
    if let Some(profile) = model.selected_profile() {
        ui.label(format!("Profile: {}", profile.name));
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(editable, egui::Button::new("Run connection test"))
            .clicked()
        {
            model.connect();
        }
        if ui
            .add_enabled(
                model.connected && model.busy.is_none(),
                egui::Button::new("Disconnect"),
            )
            .clicked()
        {
            model.disconnect();
        }
        if ui.button("Open setup guide").clicked() {
            model.navigate(Screen::Help);
        }
    });
    ui.add_space(10.0);
    for line in &model.details {
        ui.label(
            RichText::new(line).color(if line.starts_with("Responded:") {
                TEAL
            } else {
                NAVY
            }),
        );
    }
    let targets: Vec<_> = model
        .selected_profile()
        .into_iter()
        .flat_map(|profile| &profile.ecus)
        .map(|ecu| {
            let target = cd_diag::read::EcuTarget {
                name: &ecu.name,
                bus: ecu.bus,
                request_id: ecu.request_id,
                response_id: ecu.response_id,
            };
            (
                format!("Probe {} ({})", target.name, target.address().bus),
                target.address(),
            )
        })
        .collect();
    ui.add_enabled_ui(model.connected && model.busy.is_none(), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (label, target) in targets {
                if ui.button(label).clicked() {
                    model.request_oem(crate::oem::Action::Probe(target));
                }
            }
            if ui.button("Choose an explicit bus and address").clicked() {
                model.navigate(Screen::Oem);
            }
        });
    });
    for row in &model.oem.rows {
        ui.label(row);
    }
}

fn vehicle(ui: &mut Ui, model: &mut Model) {
    section(
        ui,
        "Installed profiles",
        "Use a matching profile for named ECU probes and vehicle-specific notes.",
    );
    ui.horizontal(|ui| {
        let label = ui.label("Vehicle profile JSON path");
        if ui
            .text_edit_singleline(&mut model.validate_path)
            .labelled_by(label.id)
            .changed()
        {
            model.validation.clear();
        }
        if ui
            .add_enabled(
                model.busy.is_none() && !model.validate_path.trim().is_empty(),
                egui::Button::new("Validate profile"),
            )
            .clicked()
        {
            model.send(
                Job::Validate(model.validate_path.trim().into()),
                "Validating vehicle profile",
            );
        }
    });
    if !model.validation.is_empty() {
        ui.label(&model.validation);
    }
    if model.sim {
        ui.label("Synthetic simulator (automatically selected)");
    } else {
        let mut selected = model.profile.clone();
        ui.add_enabled_ui(model.busy.is_none(), |ui| {
            egui::ComboBox::from_id_salt("profile")
                .selected_text(
                    model
                        .selected_profile()
                        .map_or("Generic OBD-II", |profile| &profile.name),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut selected, None, "Generic OBD-II");
                    for profile in model.profiles.iter().filter(|p| p.id != "simulator") {
                        ui.selectable_value(&mut selected, Some(profile.id.clone()), &profile.name);
                    }
                })
                .response
                .accessible_name("Vehicle profile");
        });
        model.set_profile(selected);
        ui.label("Changing the profile disconnects the current session. Run the connection test again to use it.");
    }
    if let Some(profile) = model.selected_profile() {
        ui.label(format!(
            "Source: {} · {}",
            profile.source,
            if profile.verified {
                "verified"
            } else {
                "unverified / synthetic"
            }
        ));
        ui.label(format!(
            "Named ECU targets: {}",
            profile
                .ecus
                .iter()
                .map(|ecu| ecu.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if ui
        .add_enabled(model.busy.is_none(), egui::Button::new("Refresh profiles"))
        .clicked()
    {
        model.send(Job::Profiles, "Loading vehicle profiles");
    }
    ui.add_space(16.0);
    section(
        ui,
        "Vehicle identification number",
        "Read-only Mode 09 PID 02 on CAN. A VIN prefix is a hint, not a verification.",
    );
    if ui
        .add_enabled(
            model.connected && model.busy.is_none(),
            egui::Button::new("Read VIN"),
        )
        .clicked()
    {
        model.send(Job::Vin, "Reading VIN");
    }
    if let Some(vin) = &model.vin {
        ui.monospace(vin);
        for profile in model
            .profiles
            .iter()
            .filter(|p| p.vin_prefixes.iter().any(|prefix| vin.starts_with(prefix)))
        {
            ui.label(format!(
                "Prefix match: {} ({})",
                profile.name,
                if profile.verified {
                    "verified profile"
                } else {
                    "unverified profile"
                }
            ));
        }
    }
}

fn dtcs(ui: &mut Ui, model: &mut Model) {
    section(
        ui,
        "Read emissions codes",
        "Stored, pending and permanent OBD-II codes from responding ECUs.",
    );
    let ready = model.connected && model.busy.is_none();
    egui::ComboBox::from_label("DTC category")
        .selected_text(
            model
                .dtc_category
                .map_or("All", |index| cd_diag::DTC_CATEGORIES[index].2),
        )
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut model.dtc_category, None, "All");
            for (index, (_, _, label)) in cd_diag::DTC_CATEGORIES.into_iter().enumerate() {
                ui.selectable_value(&mut model.dtc_category, Some(index), label);
            }
        });
    if ui
        .add_enabled(ready, egui::Button::new("Read DTCs"))
        .clicked()
    {
        model.send(
            model.dtc_category.map_or(Job::Dtcs, Job::DtcsFiltered),
            "Reading diagnostic trouble codes",
        );
    }
    for dtc in &model.dtcs {
        ui.label(&dtc.text);
    }
    ui.add_space(16.0);
    section(
        ui,
        "Clear stored and pending codes",
        "This erases diagnostic history and resets readiness. The evidence file cannot restore it.",
    );
    ui.label("Requires a new evidence file, adequate voltage, speed zero and engine off. Permanent codes are not cleared.");
    ui.add_enabled_ui(ready && !model.replaying(), |ui| {
        ui.horizontal(|ui| {
            let label = ui.label("Evidence file path");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut model.backup)
                        .hint_text("/home/you/before-clear.txt"),
                )
                .labelled_by(label.id)
                .changed()
            {
                model.confirm_clear = false;
            }
        });
        ui.checkbox(
            &mut model.confirm_clear,
            "I confirm I want to erase emissions diagnostic history.",
        );
        if ui
            .add_enabled(
                model.confirm_clear && !model.backup.trim().is_empty(),
                egui::Button::new("Clear emissions DTCs"),
            )
            .clicked()
        {
            model.confirm_and_clear();
        }
    });
    for detail in &model.clear_details {
        ui.label(detail);
    }
}

fn live(ui: &mut Ui, model: &mut Model) {
    section(
        ui,
        "Select a live parameter",
        "Values are grouped by responding ECU. Unsupported PIDs are not shown as zero.",
    );
    let generic = cd_db::generic();
    ui.add_enabled_ui(model.busy.is_none(), |ui| {
        let old = model.pid;
        egui::ComboBox::from_id_salt("pid")
            .selected_text(generic.pid(model.pid).map_or_else(
                || format!("{:02X}", model.pid),
                |p| format!("{:02X} · {}", p.id, p.name),
            ))
            .show_ui(ui, |ui| {
                for pid in &generic.pids {
                    ui.selectable_value(
                        &mut model.pid,
                        pid.id,
                        format!("{:02X} · {}", pid.id, pid.name),
                    );
                }
            })
            .response
            .accessible_name("Live parameter");
        if old != model.pid {
            model.live.clear();
        }
    });
    if let Some(description) = generic.pid(model.pid).map(|p| p.description.as_str()) {
        ui.label(description);
    }
    if let Some((profile, description)) = model
        .selected_profile()
        .and_then(|p| p.pid_descriptions.get(&model.pid).map(|d| (p, d)))
    {
        ui.label(
            RichText::new(format!(
                "Profile note ({}): {description}",
                if profile.verified {
                    "verified profile"
                } else {
                    "unverified / synthetic"
                }
            ))
            .color(TEAL),
        );
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                model.connected && model.busy.is_none(),
                egui::Button::new("Read sample"),
            )
            .clicked()
        {
            model.request_live();
        }
        ui.add_enabled(
            model.connected,
            egui::Checkbox::new(&mut model.auto_live, "Refresh every second"),
        );
    });
    for reading in &model.live {
        ui.monospace(reading);
    }
    crate::live::show(ui, model);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{kittest::Queryable, Harness};

    #[test]
    fn each_screen_renders_with_global_simulator_toggle() {
        for (screen, unique) in [
            (Screen::Connection, "Run connection test"),
            (Screen::Vehicle, "Read VIN"),
            (Screen::Dtcs, "Read DTCs"),
            (Screen::Live, "Read sample"),
            (Screen::Help, "Choose and connect an adapter on Ubuntu"),
            (Screen::Tpms, "See SDR and antenna guidance"),
            (Screen::Coding, "Procedure"),
            (Screen::Oem, "Run recipe"),
        ] {
            let (mut model, _jobs, _results) = crate::state::tests::fixture();
            model.screen = screen;
            let harness = Harness::builder()
                .with_size(egui::vec2(1000.0, 720.0))
                .build_ui_state(show, model);
            harness.get_by_label("Simulator mode");
            harness.get_by_label(unique);
        }
    }
}
