use crate::state::{Model, Screen};
use crate::tpms::BandSource;
use cd_tpms::{Band, Market, WheelCount};
use eframe::egui::{self, Ui};
use egui_plot::{Line, Plot, VLine};

pub(crate) fn show(ui: &mut Ui, model: &mut Model) {
    ui.heading("Receive-only wheel sensor capture");
    ui.label("This tab does not transmit or program sensors. Set up the receiver while parked; do not operate it while driving.");
    if ui.button("See SDR and antenna guidance").clicked() {
        model.navigate(Screen::Help);
    }
    let tpms = &mut model.tpms;
    if let Some(path) = &tpms.imported {
        ui.strong(format!("Imported capture · {path}"));
    } else if tpms.capture_pending() {
        ui.strong("Radio capture in progress");
    } else {
        ui.strong("Live capture workspace");
    }
    ui.add_space(8.0);
    ui.add_enabled_ui(!tpms.busy, |ui| {
        if model.sim {
            ui.label(
                "Simulate an entire drive with traffic, parked sensors and synthetic OBD speed.",
            );
            if ui.button("Run noisy-drive simulator").clicked() {
                tpms.start(true);
            }
        } else {
            egui::ComboBox::from_label("Band source")
                .selected_text(format!("{:?}", tpms.band_source))
                .show_ui(ui, |ui| {
                    for (source, label) in [
                        (BandSource::Manual, "Manual band"),
                        (BandSource::Market(Market::Europe), "Europe"),
                        (BandSource::Market(Market::NorthAmerica), "North America"),
                        (BandSource::Market(Market::Japan), "Japan"),
                        (BandSource::Vin, "Verified VIN profile"),
                    ] {
                        ui.selectable_value(&mut tpms.band_source, source, label);
                    }
                });
            if tpms.band_source == BandSource::Vin {
                path_input(ui, "VIN", &mut tpms.vin, "Required for verified VIN lookup");
                path_input(ui, "Vehicle profile ID", &mut tpms.vehicle, "Optional");
            }
            ui.horizontal(|ui| {
                let label = ui.label("Capture duration (seconds)");
                ui.add(egui::DragValue::new(&mut tpms.duration_seconds).range(1..=28800)).labelled_by(label.id);
            });
            ui.horizontal_wrapped(|ui| {
                if tpms.band_source == BandSource::Manual {
                egui::ComboBox::from_id_salt("tpms-band")
                    .selected_text(tpms.band.to_string())
                    .show_ui(ui, |ui| {
                        for band in [Band::Mhz315, Band::Mhz433] {
                            ui.selectable_value(&mut tpms.band, band, band.to_string());
                        }
                    })
                    .response
                    .accessible_name("TPMS capture band");
                }
                if ui.button("Check rtl_433").clicked() {
                    tpms.check();
                }
                if ui.button("Start capture").clicked() {
                    tpms.start(false);
                }
            });
            path_input(ui, "Decoder IDs", &mut tpms.decoder_ids, "Optional; separate IDs with spaces or commas");
            ui.label("Use the IDs from rtl_433 -R help, as with the CLI's --protocol option. Leave blank for rtl_433 defaults.");
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Wheel count");
            ui.selectable_value(&mut tpms.wheels, WheelCount::Four, "4");
            ui.selectable_value(&mut tpms.wheels, WheelCount::Five, "5");
        });
        path_input(
            ui,
            "Capture / replay JSONL path",
            &mut tpms.raw_path,
            "Optional when capturing; required for replay",
        );
        path_input(
            ui,
            "Capture / replay speed CSV path",
            &mut tpms.speed_path,
            "Optional OBD speed log",
        );
        if ui
            .add_enabled(
                !tpms.raw_path.trim().is_empty(),
                egui::Button::new("Replay saved capture"),
            )
            .clicked()
        {
            tpms.replay();
        }
    });
    if !model.sim
        && ui
            .add_enabled(tpms.can_stop(), egui::Button::new("Stop capture"))
            .clicked()
    {
        tpms.stop();
    }
    if !tpms.message.is_empty() {
        if tpms.error {
            ui.colored_label(egui::Color32::from_rgb(150, 38, 32), &tpms.message);
        } else {
            ui.label(&tpms.message);
        }
    }
    ui.add_space(10.0);
    ui.separator();
    ui.heading("Ranked candidates");
    ui.label("Confidence is a heuristic, not a probability. Verify IDs at each wheel.");
    if let Some(analysis) = &tpms.analysis {
        ui.label(format!(
            "{} | {} sensor IDs | {} suggested",
            tpms.source,
            analysis.sensors.len(),
            analysis.suggestions.len()
        ));
        if analysis.sensors.is_empty() {
            ui.label("No TPMS frames decoded.");
        } else {
            if analysis.sensors.len() > 20 {
                ui.label("Showing the first 20 ranked candidates.");
            }
            egui::Grid::new("tpms-results")
                .striped(true)
                .show(ui, |ui| {
                    for column in [
                        "Hex ID",
                        "Decimal ID",
                        "Confidence",
                        if analysis.has_speed {
                            "Frames / drive minute"
                        } else {
                            "Frames / capture minute (no speed data)"
                        },
                        "Suggested",
                    ] {
                        ui.strong(column);
                    }
                    ui.end_row();
                    for sensor in analysis.sensors.iter().take(20) {
                        ui.monospace(format!("{:08X}", sensor.id));
                        ui.monospace(sensor.id.0.to_string());
                        ui.label(format!("{:.0}%", sensor.confidence * 100.0));
                        ui.label(
                            sensor
                                .frames_per_drive_minute
                                .map_or_else(|| "Unavailable".into(), |rate| format!("{rate:.2}")),
                        );
                        ui.label(if analysis.suggestions.contains(&sensor.id) {
                            "Yes"
                        } else {
                            ""
                        });
                        ui.end_row();
                    }
                });
        }
    } else {
        ui.label("Start a capture, replay a log or run the simulator to see results.");
    }
    ui.add_space(8.0);
    path_input(
        ui,
        "New export CSV path",
        &mut tpms.export_path,
        "suggested-wheels.csv",
    );
    let can_export = !tpms.busy
        && !tpms.export_path.trim().is_empty()
        && tpms
            .analysis
            .as_ref()
            .is_some_and(|analysis| !analysis.suggestions.is_empty());
    if ui
        .add_enabled(can_export, egui::Button::new("Export suggested IDs"))
        .clicked()
    {
        tpms.export();
    }
    if !tpms.timeline.is_empty() {
        ui.heading("Sensor pressure timeline");
        egui::ComboBox::from_label("Sensor ID")
            .selected_text(
                tpms.sensor
                    .map_or_else(|| "Select".into(), |sensor| format!("{sensor:08X}")),
            )
            .show_ui(ui, |ui| {
                for &sensor in tpms.timeline.keys() {
                    ui.selectable_value(&mut tpms.sensor, Some(sensor), format!("{sensor:08X}"));
                }
            });
        let end = tpms
            .timeline
            .values()
            .filter_map(|points| points.last().map(|p| p[0]))
            .fold(0.0, f64::max);
        if tpms.imported.is_some() {
            if let Some(position) = tpms.playback.controls(ui, tpms.cursor, end) {
                tpms.cursor = position;
            }
        } else {
            ui.checkbox(&mut tpms.follow, "Follow latest sensor frame");
        }
        if tpms.follow {
            tpms.cursor = tpms
                .sensor
                .and_then(|sensor| tpms.timeline.get(&sensor))
                .and_then(|points| points.last())
                .map_or(end, |point| point[0]);
        }
        let label = ui.label("Timeline position (seconds)");
        if ui
            .add(egui::Slider::new(&mut tpms.cursor, 0.0..=end))
            .labelled_by(label.id)
            .changed()
        {
            tpms.follow = false;
            tpms.playback.stop();
        }
        if let Some((sensor, points)) = tpms
            .sensor
            .and_then(|sensor| tpms.timeline.get(&sensor).map(|points| (sensor, points)))
        {
            Plot::new(("tpms-pressure", tpms.imported.as_deref()))
                .height(180.0)
                .x_axis_label("Elapsed seconds")
                .y_axis_label("Pressure (kPa)")
                .allow_drag([true, false])
                .allow_zoom([true, false])
                .allow_scroll([true, false])
                .show(ui, |plot| {
                    plot.line(Line::new(format!("{sensor:08X}"), points.clone()));
                    plot.vline(VLine::new("Timeline position", tpms.cursor));
                    let right = tpms.cursor.max(120.0);
                    if tpms.follow {
                        plot.set_plot_bounds_x(right - 120.0..=right);
                    }
                });
            if let Some([seconds, pressure]) =
                points.iter().rev().find(|point| point[0] <= tpms.cursor)
            {
                ui.label(format!("{pressure:.1} kPa at {seconds:.1} s"));
            }
        }
    }
}

fn path_input(ui: &mut Ui, label: &str, value: &mut String, hint: &str) {
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(label);
        ui.add(
            egui::TextEdit::singleline(value)
                .hint_text(hint)
                .desired_width(330.0),
        )
        .labelled_by(label.id);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{kittest::Queryable, Harness};

    #[test]
    fn radio_and_simulator_modes_render_capture_replay_and_export_actions() {
        for sim in [false, true] {
            let (mut model, _jobs, _results) = crate::state::tests::fixture();
            model.sim = sim;
            let harness = Harness::builder()
                .with_size(egui::vec2(1000.0, 720.0))
                .build_ui_state(show, model);
            if sim {
                harness.get_by_label("Run noisy-drive simulator");
            } else {
                harness.get_by_label("TPMS capture band");
                harness.get_by_label("Check rtl_433");
                harness.get_by_label("Start capture");
                harness.get_by_label("Stop capture");
            }
            harness.get_by_label("Replay saved capture");
            harness.get_by_label("Ranked candidates");
            harness.get_by_label("Export suggested IDs");
        }
    }
}
