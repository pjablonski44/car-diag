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
    connection_status(ui, model);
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

fn connection_status(ui: &mut Ui, model: &mut Model) {
    egui::Panel::top("connection_status")
        .frame(
            egui::Frame::new()
                .fill(Color32::from_rgb(231, 239, 247))
                .inner_margin(12),
        )
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mode = if model.sim {
                    "Simulator — no vehicle communication"
                } else if model.replaying() {
                    "Replay — recorded exchanges"
                } else {
                    "Hardware"
                };
                ui.strong(mode);
                let (status, next) = if model.connected {
                    ("OBD ready", None)
                } else if model.adapter_ready {
                    ("Adapter ready — OEM only", Some(Screen::Oem))
                } else {
                    (
                        "Disconnected — previous readings are not live",
                        Some(Screen::Connection),
                    )
                };
                ui.colored_label(if model.adapter_ready { TEAL } else { MUTED }, status);
                if let Some(info) = model
                    .connection_info
                    .as_ref()
                    .filter(|_| model.adapter_ready)
                {
                    ui.label(&info.adapter);
                    if let Some(protocol) = info.protocol.filter(|_| model.connected) {
                        ui.label(format!("{protocol:?}"));
                    }
                }
                if let Some(profile) = model.selected_profile() {
                    ui.label(format!("Profile: {}", profile.name));
                } else {
                    ui.label("No vehicle profile selected");
                }
                if let Some(screen) = next {
                    if ui.link(screen.tab()).clicked() {
                        model.navigate(screen);
                    }
                    if ui.link("Connection help").clicked() {
                        model.navigate(Screen::Help);
                    }
                }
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
    let editable = model.busy.is_none() && !model.adapter_ready && !model.tpms.busy;
    ui.add_enabled_ui(editable, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [(Kind::Usb, "USB serial"), (Kind::Bluetooth, "Bluetooth RFCOMM"), (Kind::Tcp, "Wi-Fi TCP"), (Kind::SocketCan, "SocketCAN")] {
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
        } else if model.kind == Kind::SocketCan {
            ui.label("Manual Linux SocketCAN · read-only 11-bit OBD-II and ISO-TP");
            ui.horizontal_wrapped(|ui| {
                let label = ui.label("CAN interface");
                ui.text_edit_singleline(&mut model.can_interface).labelled_by(label.id);
                let label = ui.label("Expected bitrate (bit/s)");
                ui.add(egui::DragValue::new(&mut model.can_bitrate).range(1..=1_000_000)).labelled_by(label.id);
            });
            ui.label("Bitrate is informational. An administrator must configure and bring up the CAN interface in Linux; the app does not change it.");
        } else if model.kind == Kind::Tcp {
            ui.label("Wi-Fi adapters do not provide a standard discovery service; enter the endpoint from the manual.");
            ui.horizontal(|ui| {
                let label = ui.label("IP address or hostname");
                ui.add(egui::TextEdit::singleline(&mut model.tcp).hint_text("192.168.0.10")).labelled_by(label.id);
                let label = ui.label("TCP port");
                ui.add(egui::TextEdit::singleline(&mut model.tcp_port).hint_text("35000").desired_width(65.0)).labelled_by(label.id);
            });
            ui.label("Join the dongle’s Wi-Fi and use the endpoint from its manual.");
        } else if model.kind == Kind::Bluetooth && model.manual {
            ui.label("Pair the Bluetooth Classic adapter in Ubuntu first. Use the SPP channel from the adapter manual.");
            ui.horizontal(|ui| {
                let label = ui.label("Bluetooth MAC address");
                ui.add(egui::TextEdit::singleline(&mut model.bluetooth_mac).hint_text("00:11:22:33:44:55")).labelled_by(label.id);
                let label = ui.label("RFCOMM channel");
                ui.add(egui::DragValue::new(&mut model.bluetooth_channel).range(1..=30)).labelled_by(label.id);
            });
        } else {
            let ports: Vec<_> = model.visible_ports().cloned().collect();
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("detected").selected_text("Detected serial ports").show_ui(ui, |ui| {
                    if ports.is_empty() { ui.label("None detected"); }
                    for port in &ports { ui.selectable_value(&mut model.serial, port.clone(), port.as_str()); }
                }).response.accessible_name("Detected serial ports");
                if ui.button("Scan ports").clicked() { model.scan(); }
            });
            if model.manual { ui.horizontal(|ui| {
                let label = ui.label("Serial path");
                ui.add(egui::TextEdit::singleline(&mut model.serial).hint_text(if model.kind == Kind::Bluetooth { "/dev/rfcomm0" } else { "/dev/ttyUSB0" })).labelled_by(label.id);
                let label = ui.label("Baud");
                ui.add(egui::DragValue::new(&mut model.baud).range(1200..=1_000_000)).labelled_by(label.id);
            }); }
            if ports.is_empty() {
                ui.label(if model.kind == Kind::Bluetooth {
                    "Pair the adapter in Ubuntu Bluetooth Settings, expose its SPP serial device, then scan again."
                } else {
                    "No USB serial port detected. Check the cable and port; you can also enter the path manually."
                });
            }
        }
        if !model.sim && !model.replaying() && !model.socket_can() {
            ui.horizontal(|ui| {
                ui.label("Connection settings");
                ui.selectable_value(&mut model.manual, false, "Auto");
                ui.selectable_value(&mut model.manual, true, "Manual");
            });
            if model.manual {
                egui::ComboBox::from_label("OBD protocol")
                    .selected_text(model.protocol.map_or("Detect automatically".into(), |protocol| format!("{protocol:?}")))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut model.protocol, None, "Detect automatically");
                        for protocol in [
                            cd_adapter::Protocol::J1850Pwm, cd_adapter::Protocol::J1850Vpw,
                            cd_adapter::Protocol::Iso9141, cd_adapter::Protocol::KwpSlow, cd_adapter::Protocol::KwpFast,
                            cd_adapter::Protocol::Can11Bit500, cd_adapter::Protocol::Can29Bit500,
                            cd_adapter::Protocol::Can11Bit250, cd_adapter::Protocol::Can29Bit250,
                        ] {
                            ui.selectable_value(&mut model.protocol, Some(protocol), format!("{protocol:?}"));
                        }
                    });
                crate::oem::bus_picker(ui, "STN default bus", &mut model.stn_bus, "Automatic (HS-CAN)");
                ui.label("This default applies to physical diagnostics unless the ECU or request declares a bus. Generic emissions OBD remains on its standard protocol.");
            }
        }
        if !model.sim {
            ui.horizontal(|ui| {
                let label = ui.label("Replay adapter JSONL path (optional)");
                ui.text_edit_singleline(&mut model.replay).labelled_by(label.id);
            });
        }
        if !model.replaying() && !model.socket_can() {
            ui.horizontal(|ui| {
                let label = ui.label("New adapter trace JSONL path (optional)");
                ui.text_edit_singleline(&mut model.trace).labelled_by(label.id);
            });
        }
    });
    for hint in &model.hints {
        if !model.sim && matches!(model.kind, Kind::Usb | Kind::Bluetooth) {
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
                model.adapter_ready && model.busy.is_none(),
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
            let target = cd_diag::read::EcuTarget::from_profile(ecu, model.default_bus());
            (
                format!("Probe {} ({})", target.name, target.address().bus),
                target.address(),
            )
        })
        .collect();
    ui.add_enabled_ui(model.adapter_ready && model.busy.is_none(), |ui| {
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
    }
    module_list(ui, model);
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

fn module_list(ui: &mut Ui, model: &mut Model) {
    let Some(profile) = model.selected_profile() else {
        return;
    };
    let mut selected = None;
    ui.group(|ui| {
        ui.strong("Profile modules");
        ui.label("Configured targets, not a wiring map. Status is from the connection test; no reply is not proof of a fault.");
        for bus in [cd_adapter::CanBus::HsCan, cd_adapter::CanBus::MsCan] {
            let mut targets = profile.ecus.iter().map(|ecu| {
                let target = cd_diag::read::EcuTarget::from_profile(ecu, model.default_bus());
                (target.name, target.address())
            }).filter(|(_, target)| target.bus == bus).peekable();
            if targets.peek().is_none() {
                continue;
            }
            ui.strong(bus.to_string());
            for (name, target) in targets {
                ui.horizontal_wrapped(|ui| {
                    if ui.link(name).on_hover_text("Open this address in OEM diagnostics").clicked() {
                        selected = Some(target);
                    }
                    ui.monospace(format!("{:X} → {:X}", target.request_id, target.response_id));
                    ui.label(model.module_status(target));
                });
            }
        }
    });
    if let Some(target) = selected {
        model.oem.select_module(target);
        model.navigate(Screen::Oem);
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
    fault_table(ui, model);
    freeze_frame(ui, model);
    if !model.dtcs.is_empty() {
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("New read-only report path");
            ui.text_edit_singleline(&mut model.fault_report)
                .labelled_by(label.id);
            if ui
                .add_enabled(
                    model.busy.is_none() && !model.fault_report.trim().is_empty(),
                    egui::Button::new("Export DTC report"),
                )
                .clicked()
            {
                model.fault_report_status.clear();
                model.send(
                    Job::ExportFaults(model.fault_report.trim().into(), model.dtcs.clone()),
                    "Saving read-only fault report",
                );
            }
        });
        if !model.fault_report_status.is_empty() {
            ui.label(&model.fault_report_status);
        }
    }
    ui.add_space(16.0);
    section(
        ui,
        "Clear stored and pending codes",
        "This erases diagnostic history and resets readiness. The evidence file cannot restore it.",
    );
    ui.label("Requires a new evidence file, adequate voltage, speed zero and engine off. Permanent codes are not cleared.");
    if model.socket_can() {
        ui.label("SocketCAN is read-only; clearing DTCs requires an adapter with supply voltage measurement.");
    }
    ui.add_enabled_ui(ready && model.can_clear_dtcs(), |ui| {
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

fn fault_table(ui: &mut Ui, model: &mut Model) {
    if model.dtcs.is_empty() {
        return;
    }
    let sources: std::collections::BTreeSet<_> =
        model.dtcs.iter().filter_map(|dtc| dtc.source).collect();
    let previous_source = model.dtc_source;
    ui.add_enabled_ui(model.busy.is_none(), |ui| {
        egui::ComboBox::from_label("Filter results by ECU")
            .selected_text(
                model
                    .dtc_source
                    .map_or_else(|| "All results".into(), |ecu| format!("{ecu:X}")),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut model.dtc_source, None, "All results");
                for ecu in sources {
                    ui.selectable_value(&mut model.dtc_source, Some(ecu), format!("{ecu:X}"));
                }
            })
    });
    if previous_source != model.dtc_source {
        model.selected_dtc = None;
        model.freeze_rows.clear();
    }
    egui::Grid::new("dtc_table").striped(true).show(ui, |ui| {
        for column in ["ECU", "Category", "Code", "Description / reply"] {
            ui.strong(column);
        }
        ui.end_row();
        for (index, dtc) in model.dtcs.iter().enumerate() {
            if model.dtc_source.is_some() && dtc.source != model.dtc_source {
                continue;
            }
            ui.label(
                dtc.source
                    .map_or_else(|| "—".into(), |ecu| format!("{ecu:X}")),
            );
            ui.label(dtc.category);
            if let Some(code) = &dtc.code {
                if ui
                    .add_enabled(
                        model.busy.is_none(),
                        egui::Button::selectable(model.selected_dtc == Some(index), code),
                    )
                    .clicked()
                {
                    model.selected_dtc = (model.selected_dtc != Some(index)).then_some(index);
                    model.freeze_rows.clear();
                }
            } else {
                ui.label("—");
            }
            ui.label(&dtc.description);
            ui.end_row();
        }
    });
    if let Some(dtc) = model.selected_dtc.and_then(|index| model.dtcs.get(index)) {
        ui.group(|ui| {
            ui.strong(format!(
                "{} details",
                dtc.code.as_deref().unwrap_or("Fault")
            ));
            ui.label(&dtc.description);
            ui.label(match dtc.category {
                "Stored" => "The ECU has stored this emissions fault.",
                "Pending" => "The ECU has reported a pending emissions fault.",
                _ => {
                    "The ECU has retained this emissions fault. It cannot be cleared by this tool."
                }
            });
        });
    }
}

fn freeze_frame(ui: &mut Ui, model: &mut Model) {
    let fault = model.selected_dtc.and_then(|index| model.dtcs.get(index));
    let filter = fault.and_then(|fault| fault.source.zip(fault.code.clone()));
    if let Some((source, code)) = &filter {
        ui.label(format!("Freeze frame for ECU {source:X} · {code}"));
        ui.label("Select the same fault again to read standalone freeze frames.");
    } else if fault.is_some() {
        ui.label("The fault has no ECU address. Reading standalone freeze frames instead.");
    } else {
        ui.label("Standalone freeze frame — no DTC read required");
    }
    ui.add_enabled_ui(model.connected && model.busy.is_none(), |ui| {
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Frame index");
            if ui
                .add(egui::DragValue::new(&mut model.freeze_index))
                .labelled_by(label.id)
                .changed()
            {
                model.freeze_rows.clear();
            }
            let label = ui.label("Snapshot PID (hex)");
            if ui
                .add(egui::DragValue::new(&mut model.freeze_pid).hexadecimal(2, false, true))
                .labelled_by(label.id)
                .changed()
            {
                model.freeze_rows.clear();
            }
            if ui.button("Read freeze frame").clicked() {
                model.freeze_rows.clear();
                model.send(
                    Job::FreezeFrame {
                        index: model.freeze_index,
                        pid: model.freeze_pid,
                        filter,
                    },
                    "Reading freeze frame",
                );
            }
        });
    });
    for row in &model.freeze_rows {
        ui.label(row);
    }
}

fn live(ui: &mut Ui, model: &mut Model) {
    crate::dashboard::show(ui, model);
    if !model.dashboard.analyzing() {
        for reading in &model.live {
            ui.monospace(reading);
        }
        crate::live::show(ui, model);
    }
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

    #[test]
    fn oem_only_connection_is_not_labeled_disconnected() {
        let (mut model, _jobs, _results) = crate::state::tests::fixture();
        model.screen = Screen::Live;
        model.adapter_ready = true;
        model.connection_info = Some(crate::worker::ConnectionInfo {
            adapter: "Test adapter".into(),
            protocol: None,
            modules: Vec::new(),
        });
        let harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 720.0))
            .build_ui_state(show, model);
        harness.get_by_label("Adapter ready — OEM only");
        harness.get_by_label("Test adapter");
    }

    #[test]
    fn fault_table_selects_details_and_distinguishes_missing_replies() {
        let (mut model, jobs, _results) = crate::state::tests::fixture();
        model.screen = Screen::Dtcs;
        model.connected = true;
        model.dtcs = vec![
            crate::worker::DtcRow {
                category: "Stored",
                source: Some(0x7e8),
                code: Some("P0300".into()),
                description: "Random/multiple cylinder misfire detected".into(),
                permanent: false,
            },
            crate::worker::DtcRow {
                category: "Pending",
                source: None,
                code: None,
                description: "No reply (not equivalent to zero codes)".into(),
                permanent: false,
            },
        ];
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 720.0))
            .build_ui_state(show, model);
        harness.get_by_label("No reply (not equivalent to zero codes)");
        harness.get_by_label("P0300").click();
        harness.run();
        harness.get_by_label("P0300 details");
        harness.get_by_label("Freeze frame for ECU 7E8 · P0300");
        harness.get_by_label("P0300").click();
        harness.run();
        harness.get_by_label("Standalone freeze frame — no DTC read required");
        harness.get_by_label("Read freeze frame").click();
        harness.run_steps(2);
        assert!(matches!(
            jobs.try_recv(),
            Ok(Job::FreezeFrame { filter: None, .. })
        ));
    }

    #[test]
    fn freeze_frame_can_dispatch_without_a_prior_dtc_read() {
        let (mut model, jobs, _results) = crate::state::tests::fixture();
        model.screen = Screen::Dtcs;
        model.connected = true;
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 720.0))
            .build_ui_state(show, model);
        harness.get_by_label("Read freeze frame").click();
        harness.run_steps(2);
        assert!(matches!(
            jobs.try_recv(),
            Ok(Job::FreezeFrame {
                index: 0,
                pid: 0x0c,
                filter: None
            })
        ));
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn configured_module_opens_oem_without_a_probe() {
        let (mut model, jobs, _results) = crate::state::tests::fixture();
        model.screen = Screen::Vehicle;
        model.sim = true;
        model.profiles = vec![cd_db::vehicle::VehicleProfile::load_named("simulator").unwrap()];
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 720.0))
            .build_ui_state(show, model);
        harness.get_by_label("simulated PCM").click();
        harness.run();
        harness.get_by_label("OEM diagnostics");
        assert!(jobs.try_recv().is_err());
    }
}
