use crate::state::Model;
use cd_adapter::Adapter;
use cd_diag::{read, source};
use cd_transport::Transport;
use eframe::egui;
use egui_plot::{Legend, Line, Plot};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::File,
    io::{self, BufRead, BufReader, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

const HISTORY: usize = 120;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Reading {
    key: (Option<u32>, String),
    unit: String,
    value: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Sample {
    pub pid: u8,
    pub rows: Vec<String>,
    readings: Vec<Reading>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Entry {
    time: f64,
    sample: Sample,
}

pub(crate) struct PidLog {
    file: File,
    stop: Arc<AtomicBool>,
}

impl PidLog {
    pub fn open(path: &Path, stop: Arc<AtomicBool>) -> io::Result<Self> {
        Ok(Self {
            file: open_log(path)?,
            stop,
        })
    }

    pub fn active_file(&mut self) -> Option<&mut File> {
        (!self.stop.load(Ordering::Relaxed)).then_some(&mut self.file)
    }
}

pub(crate) fn open_log(path: &Path) -> io::Result<File> {
    let mut file = cd_diag::new_private_file(path)?;
    writeln!(file, "{{\"car-diag-pid-log\":1}}")?;
    Ok(file)
}

pub(crate) fn record(file: &mut File, samples: &[Sample]) -> io::Result<()> {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs_f64();
    for sample in samples {
        serde_json::to_writer(
            &mut *file,
            &Entry {
                time,
                sample: sample.clone(),
            },
        )?;
        writeln!(file)?;
    }
    file.flush()
}

pub(crate) fn import(path: &Path) -> io::Result<Vec<Entry>> {
    let mut lines = BufReader::new(File::open(path)?).lines();
    if lines.next().transpose()?.as_deref() != Some("{\"car-diag-pid-log\":1}") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Not a Car Diag PID log version 1",
        ));
    }
    let mut entries = Vec::new();
    for line in lines {
        let entry: Entry = serde_json::from_str(&line?)?;
        entries.push(entry);
    }
    entries.sort_by(|a, b| a.time.total_cmp(&b.time));
    if entries.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "PID log has no samples",
        ));
    }
    Ok(entries)
}

pub(crate) fn read_sample(adapter: &mut Adapter<impl Transport>, pid: u8) -> Sample {
    sample_from_replies(pid, read::pid(adapter, pid))
}

pub(crate) fn sample_from_replies(
    pid: u8,
    replies: Result<Vec<read::Reply<Vec<u8>>>, cd_adapter::Error>,
) -> Sample {
    let mut sample = Sample {
        pid,
        rows: Vec::new(),
        readings: Vec::new(),
    };
    match replies {
        Ok(replies) => {
            for reply in replies {
                if let Ok(bytes) = &reply.value {
                    let readings = cd_db::generic()
                        .pid(pid)
                        .and_then(|definition| definition.decode(bytes));
                    if let Some(readings) = readings {
                        sample
                            .readings
                            .extend(readings.into_iter().map(|reading| Reading {
                                key: (reply.source, reading.label.into()),
                                unit: reading.unit.into(),
                                value: reading.value,
                            }));
                    }
                }
                let value =
                    crate::worker::format_pid(pid, reply.value.map_err(|err| err.to_string()));
                sample
                    .rows
                    .push(format!("{} · {value}", source(reply.source)));
            }
            if sample.rows.is_empty() {
                sample.rows.push("No reply / unsupported".into());
            }
        }
        Err(err) => sample.rows.push(err.to_string()),
    }
    sample
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Display {
    #[default]
    Value,
    Chart,
    Bar,
    Gauge,
}

#[derive(Default)]
struct Series {
    unit: String,
    points: VecDeque<[f64; 2]>,
    current: bool,
}

#[derive(Default)]
struct Row {
    display: Display,
    values: Vec<String>,
    series: BTreeMap<(Option<u32>, String), Series>,
}

pub(crate) struct Dashboard {
    selected: BTreeMap<u8, Row>,
    next: usize,
    clock: f64,
    combined: String,
    follow: bool,
    path: String,
    pub recording: bool,
    imported: Vec<Entry>,
    cursor: usize,
    origin: Option<f64>,
    search: String,
    imported_path: String,
    playback: crate::playback::Playback,
}

impl Default for Dashboard {
    fn default() -> Self {
        Self {
            selected: BTreeMap::from([(0x0c, Row::default())]),
            next: 0,
            clock: 0.0,
            combined: String::new(),
            follow: true,
            path: String::new(),
            recording: false,
            imported: Vec::new(),
            cursor: 0,
            origin: None,
            search: String::new(),
            imported_path: String::new(),
            playback: Default::default(),
        }
    }
}

impl Dashboard {
    pub fn reset(&mut self) {
        self.imported.clear();
        self.playback.stop();
        self.clear_samples();
        self.origin = None;
        self.clock = 0.0;
    }

    fn clear_samples(&mut self) {
        self.next = 0;
        for row in self.selected.values_mut() {
            row.values.clear();
            row.series.clear();
        }
    }

    pub fn next_pid(&self) -> Option<u8> {
        self.selected.keys().nth(self.next).copied()
    }

    pub fn advance(&mut self) {
        self.next = (self.next + 1) % self.selected.len().max(1);
    }

    pub fn pids(&self) -> Vec<u8> {
        self.selected.keys().copied().collect()
    }

    pub fn analyzing(&self) -> bool {
        !self.imported.is_empty()
    }

    fn select_preset(&mut self, pids: &[u8]) {
        self.selected.retain(|id, _| pids.contains(id));
        for &id in pids {
            self.selected.entry(id).or_default();
        }
        self.next = 0;
    }

    pub fn apply(&mut self, samples: Vec<Sample>, time: f64) {
        self.clock = time;
        for sample in samples {
            let Some(row) = self.selected.get_mut(&sample.pid) else {
                continue;
            };
            row.values = sample.rows;
            for series in row.series.values_mut() {
                series.current = false;
            }
            for reading in sample.readings {
                let series = row.series.entry(reading.key).or_default();
                series.unit = reading.unit;
                series.current = true;
                if series.points.len() == HISTORY {
                    series.points.pop_front();
                }
                series.points.push_back([time, reading.value]);
            }
        }
    }

    pub fn apply_live(&mut self, samples: Vec<Sample>, time: f64) {
        if !self.imported.is_empty() {
            self.reset();
        }
        let origin = *self.origin.get_or_insert(time);
        self.apply(samples, time - origin);
    }

    pub fn load(&mut self, entries: Vec<Entry>) {
        self.reset();
        self.imported_path = self.path.trim().into();
        for entry in &entries {
            self.selected.entry(entry.sample.pid).or_default();
        }
        self.origin = entries.first().map(|entry| entry.time);
        self.imported = entries;
        self.scrub(0);
    }

    fn scrub(&mut self, cursor: usize) {
        self.cursor = cursor;
        self.clear_samples();
        let origin = self.origin.unwrap_or(0.0);
        let window: Vec<_> = self.imported[..=cursor]
            .iter()
            .rev()
            .scan(BTreeMap::<u8, usize>::new(), |seen, entry| {
                let count = seen.entry(entry.sample.pid).or_default();
                *count += 1;
                Some((*count <= HISTORY).then(|| (entry.time - origin, entry.sample.clone())))
            })
            .flatten()
            .collect();
        for (time, sample) in window.into_iter().rev() {
            self.apply(vec![sample], time);
        }
    }

    fn seek(&mut self, position: f64) {
        let start = self.imported[0].time;
        let index = self
            .imported
            .partition_point(|entry| entry.time - start <= position)
            .saturating_sub(1);
        if index != self.cursor {
            self.scrub(index);
        }
        self.clock = position;
    }
}

fn matches_signal(pid: &cd_db::Pid, query: &str) -> bool {
    let query = query.trim().to_ascii_lowercase();
    pid.name.to_ascii_lowercase().contains(&query)
        || format!("{:02x}", pid.id).starts_with(query.strip_prefix("0x").unwrap_or(&query))
        || pid
            .fields
            .iter()
            .any(|field| field.unit.to_ascii_lowercase().contains(&query))
}

pub(crate) fn show(ui: &mut egui::Ui, model: &mut Model) {
    ui.label("Select several parameters. Continuous polling reads them in turn and updates each row in place.");
    let dashboard = &mut model.dashboard;
    let mut log_action = None;
    let mut stop_recording = false;
    ui.horizontal_wrapped(|ui| {
        let label = ui.label("PID log JSONL path");
        ui.add_enabled(
            !dashboard.recording,
            egui::TextEdit::singleline(&mut dashboard.path),
        )
        .labelled_by(label.id);
        let path = dashboard.path.trim();
        if dashboard.recording {
            stop_recording = ui
                .add_enabled(
                    !model.pid_stop_pending && model.busy != Some("Stopping PID recording"),
                    egui::Button::new("Stop recording"),
                )
                .clicked();
        } else {
            if ui
                .add_enabled(
                    model.connected && model.busy.is_none() && !path.is_empty(),
                    egui::Button::new("Record to log"),
                )
                .clicked()
            {
                log_action = Some((true, path.into()));
            }
            if ui
                .add_enabled(
                    model.busy.is_none() && !path.is_empty(),
                    egui::Button::new("Import log"),
                )
                .clicked()
            {
                log_action = Some((false, path.into()));
            }
        }
    });
    if stop_recording {
        model.stop_pid_recording();
    }
    if let Some((record, path)) = log_action {
        model.auto_live = false;
        if record {
            model.start_pid_recording(path);
        } else {
            model.send(crate::worker::Job::ImportPidLog(path), "Opening PID log");
        }
    }
    let dashboard = &mut model.dashboard;
    if !dashboard.imported.is_empty() {
        let start = dashboard.imported[0].time;
        let end = dashboard.imported.last().unwrap().time - start;
        ui.strong(format!("Imported PID log · {}", dashboard.imported_path));
        if ui.button("Return to live PIDs").clicked() {
            dashboard.reset();
            return;
        }
        if let Some(position) = dashboard.playback.controls(ui, dashboard.clock, end) {
            dashboard.seek(position);
        }
        let mut position = dashboard.clock;
        let label = ui.label(format!("Log timeline · {:.2} s", dashboard.clock));
        let slider = ui
            .add(egui::Slider::new(&mut position, 0.0..=end).show_value(false))
            .labelled_by(label.id);
        if slider.changed() || slider.is_pointer_button_down_on() {
            dashboard.playback.stop();
            dashboard.seek(position);
        }
    } else if dashboard.recording {
        ui.strong(format!("Recording PIDs · {:.2} s", dashboard.clock));
    } else {
        ui.strong("Live PID workspace");
    }
    ui.checkbox(&mut dashboard.follow, "Follow latest chart sample");
    ui.collapsing("Select live PIDs", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Replace selection with:");
            if ui.button("Engine overview").clicked() {
                dashboard.select_preset(&[0x05, 0x0c, 0x0d]);
            }
            if ui.button("Fuel trims").clicked() {
                dashboard.select_preset(&[0x06, 0x07]);
            }
        });
        let label = ui.label("Search by signal, PID hex or unit");
        ui.text_edit_singleline(&mut dashboard.search)
            .labelled_by(label.id);
        egui::ScrollArea::vertical()
            .id_salt("pid_picker")
            .max_height(200.0)
            .show(ui, |ui| {
                ui.columns(2, |columns| {
                    columns[0].strong("Available signals");
                    columns[1].strong("Selected signals");
                    for pid in &cd_db::generic().pids {
                        let selected = dashboard.selected.contains_key(&pid.id);
                        let column = if selected { 1 } else { 0 };
                        if (selected || matches_signal(pid, &dashboard.search))
                            && columns[column]
                                .button(format!(
                                    "{} {:02X} · {}",
                                    if selected { "−" } else { "+" },
                                    pid.id,
                                    pid.name
                                ))
                                .clicked()
                        {
                            if selected {
                                dashboard.selected.remove(&pid.id);
                            } else {
                                dashboard.selected.entry(pid.id).or_default();
                            }
                            dashboard.next = 0;
                        }
                    }
                })
            });
    });
    let titles = model
        .selected_profile()
        .map(|profile| (&profile.pid_descriptions, profile.verified));
    let notes = titles.map(|(notes, verified)| (notes.clone(), verified));
    let now = ui.input(|input| input.time);
    let dashboard = &mut model.dashboard;
    let ready = model.connected && !dashboard.analyzing() && !dashboard.selected.is_empty();
    let mut read_all = false;
    ui.horizontal(|ui| {
        read_all = ui
            .add_enabled(
                ready && model.busy.is_none(),
                egui::Button::new("Read sample"),
            )
            .clicked();
        ui.add_enabled(
            ready,
            egui::Checkbox::new(&mut model.auto_live, "Poll selected PIDs continuously"),
        );
    });
    for (&pid, row) in &mut dashboard.selected {
        ui.separator();
        let definition = cd_db::generic().pid(pid);
        ui.horizontal(|ui| {
            ui.strong(format!(
                "{pid:02X} · {}",
                definition.map_or("PID", |item| item.name.as_str())
            ));
            egui::ComboBox::from_id_salt(("display", pid))
                .selected_text(format!("{:?}", row.display))
                .show_ui(ui, |ui| {
                    for display in [Display::Value, Display::Chart, Display::Bar, Display::Gauge] {
                        ui.selectable_value(&mut row.display, display, format!("{display:?}"));
                    }
                })
                .response
                .accessible_name(format!("PID {pid:02X} display"));
        });
        if let Some(definition) = definition {
            ui.label(&definition.description);
        }
        if let Some((description, verified)) = notes
            .as_ref()
            .and_then(|(notes, verified)| notes.get(&pid).map(|text| (text, *verified)))
        {
            ui.label(format!(
                "Profile note ({}): {description}",
                if verified {
                    "verified"
                } else {
                    "unverified / synthetic"
                }
            ));
        }
        if row.values.is_empty() {
            ui.label("No samples yet.");
        }
        for reading in &row.values {
            ui.monospace(reading);
        }
        for ((source, label), series) in row.series.iter().filter(|(_, series)| series.current) {
            if let Some(time) = series.points.back().map(|point| point[0]) {
                let current = if dashboard.imported.is_empty() {
                    now - dashboard.origin.unwrap_or(now)
                } else {
                    dashboard.clock
                };
                let age = (current - time).max(0.0);
                let cadence = series
                    .points
                    .iter()
                    .rev()
                    .nth(1)
                    .map(|previous| time - previous[0])
                    .filter(|interval| *interval > 0.0)
                    .map_or_else(
                        || "cadence not measured".into(),
                        |interval| format!("{:.2} Hz last interval", 1.0 / interval),
                    );
                ui.small(format!(
                    "{} · {label} · {age:.1} s old · {cadence}",
                    cd_diag::source(*source)
                ));
            }
        }
        match row.display {
            Display::Value => {}
            Display::Chart => {
                for unit in units(std::iter::once(&*row)) {
                    plot(
                        ui,
                        ("pid", pid, &unit),
                        &unit,
                        std::iter::once((pid, &*row)),
                        dashboard.follow.then_some(dashboard.clock),
                    );
                }
            }
            Display::Bar | Display::Gauge => {
                for series in row.series.values().filter(|series| series.current) {
                    meter(ui, series, row.display == Display::Gauge);
                }
            }
        }
    }
    let available = units(dashboard.selected.values());
    if !available.is_empty() {
        egui::ComboBox::from_label("Combined chart")
            .selected_text(if dashboard.combined.is_empty() {
                "Off"
            } else {
                &dashboard.combined
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut dashboard.combined, String::new(), "Off");
                for unit in available {
                    ui.selectable_value(&mut dashboard.combined, unit.clone(), &unit);
                }
            });
        if !dashboard.combined.is_empty() {
            plot(
                ui,
                "combined-pids",
                &dashboard.combined,
                dashboard.selected.iter().map(|(&pid, row)| (pid, row)),
                dashboard.follow.then_some(dashboard.clock),
            );
        }
    }
    if read_all {
        model.request_live();
    }
}

fn units<'a>(rows: impl Iterator<Item = &'a Row>) -> std::collections::BTreeSet<String> {
    rows.flat_map(|row| row.series.values().map(|series| series.unit.clone()))
        .collect()
}

fn plot<'a>(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    unit: &str,
    rows: impl Iterator<Item = (u8, &'a Row)>,
    follow: Option<f64>,
) {
    Plot::new(id)
        .height(165.0)
        .legend(Legend::default())
        .x_axis_label("Elapsed seconds")
        .allow_drag([true, false])
        .allow_zoom([true, false])
        .allow_scroll([true, false])
        .y_axis_label(unit)
        .show(ui, |plot| {
            if let Some(now) = follow {
                plot.set_plot_bounds_x((now - 30.0).max(0.0)..=now.max(30.0));
            }
            for (pid, row) in rows {
                for ((ecu, field), series) in &row.series {
                    if series.unit != unit {
                        continue;
                    }
                    let points: Vec<_> = series.points.iter().copied().collect();
                    plot.line(Line::new(
                        format!("{pid:02X} · {} · {field}", source(*ecu)),
                        points,
                    ));
                }
            }
        });
}

fn meter(ui: &mut egui::Ui, series: &Series, gauge: bool) {
    let Some([_, latest]) = series.points.back().copied() else {
        return;
    };
    let (min, max) = series
        .points
        .iter()
        .fold((0.0_f64, 0.0_f64), |(min, max), point| {
            (min.min(point[1]), max.max(point[1]))
        });
    let span = (max - min).max(1.0);
    let fraction = ((latest - min) / span) as f32;
    let caption = format!(
        "{latest:.2} {} (observed scale {min:.2}–{:.2})",
        series.unit,
        min + span
    );
    if gauge {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(145.0, 55.0), egui::Sense::hover());
        let center = rect.center_bottom();
        let ray = |progress: f32| {
            let angle = std::f32::consts::PI * (1.0 - progress);
            center + egui::vec2(angle.cos(), -angle.sin()) * 48.0
        };
        let arc = (0..=24).map(|n| ray(n as f32 / 24.0)).collect();
        ui.painter().add(egui::Shape::line(
            arc,
            egui::Stroke::new(3.0, ui.visuals().weak_text_color()),
        ));
        ui.painter().line_segment(
            [center, ray(fraction)],
            egui::Stroke::new(3.0, ui.visuals().selection.stroke.color),
        );
        ui.label(caption);
    } else {
        ui.add(
            egui::ProgressBar::new(fraction)
                .desired_width(250.0)
                .text(caption),
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn signal_picker_matches_name_hex_and_unit_and_presets_reset_polling() {
        let rpm = cd_db::generic().pid(0x0c).unwrap();
        for query in ["Engine speed", "0x0C", "rpm"] {
            assert!(super::matches_signal(rpm, query));
        }
        assert!(!super::matches_signal(rpm, "coolant"));
        let mut dashboard = super::Dashboard::default();
        dashboard.select_preset(&[0x05, 0x0c, 0x0d]);
        dashboard.advance();
        dashboard.advance();
        assert_eq!(dashboard.next_pid(), Some(0x0d));
        dashboard.select_preset(&[0x06, 0x07]);
        assert_eq!(dashboard.pids(), vec![0x06, 0x07]);
        assert_eq!(dashboard.next_pid(), Some(0x06));
    }
    use super::*;

    #[test]
    fn polling_rotates_and_history_is_bounded_independently() {
        let mut dashboard = Dashboard::default();
        dashboard.selected.insert(0x0d, Row::default());
        assert_eq!(dashboard.next_pid(), Some(0x0c));
        dashboard.advance();
        assert_eq!(dashboard.next_pid(), Some(0x0d));
        dashboard.advance();
        assert_eq!(dashboard.next_pid(), Some(0x0c));
        for time in 0..HISTORY + 2 {
            dashboard.apply(
                vec![Sample {
                    pid: 0x0c,
                    rows: vec![],
                    readings: vec![Reading {
                        key: (None, "rpm".into()),
                        unit: "rpm".into(),
                        value: time as f64,
                    }],
                }],
                time as f64,
            );
        }
        let history = &dashboard.selected[&0x0c]
            .series
            .values()
            .next()
            .unwrap()
            .points;
        assert_eq!(history.len(), HISTORY);
        assert_eq!(history.front(), Some(&[2.0, 2.0]));
        assert!(dashboard.selected[&0x0d].series.is_empty());
    }

    #[test]
    fn dragging_the_imported_log_slider_changes_its_cursor_and_values() {
        use egui_kittest::{kittest::Queryable, Harness};
        let (mut model, _, _) = crate::state::tests::fixture();
        model.dashboard.load(
            (0..=4)
                .map(|index| Entry {
                    time: index.into(),
                    sample: Sample {
                        pid: 0x0c,
                        rows: vec![index.to_string()],
                        readings: Vec::new(),
                    },
                })
                .collect(),
        );
        let mut harness = Harness::new_ui_state(show, model);
        let slider = harness.get_by_role(egui::accesskit::Role::Slider).rect();
        let start = egui::pos2(slider.left() + 5.0, slider.center().y);
        let end = egui::pos2(slider.right() - 5.0, slider.center().y);
        harness.hover_at(start);
        harness.drag_at(start);
        harness.run();
        assert_eq!(harness.state().dashboard.cursor, 0);
        harness.hover_at(end);
        harness.run();
        assert_eq!(harness.state().dashboard.cursor, 4);
        assert_eq!(harness.state().dashboard.selected[&0x0c].values, ["4"]);
        harness.drop_at(end);
        harness.run();
    }

    #[test]
    fn pausing_between_samples_preserves_the_playback_time() {
        use egui_kittest::{kittest::Queryable, Harness};
        let (mut model, _, _) = crate::state::tests::fixture();
        model.dashboard.load(
            [0.0, 4.0]
                .into_iter()
                .map(|time| Entry {
                    time,
                    sample: Sample {
                        pid: 0x0c,
                        rows: vec![time.to_string()],
                        readings: Vec::new(),
                    },
                })
                .collect(),
        );
        let mut harness = Harness::builder()
            .with_step_dt(0.25)
            .build_ui_state(show, model);
        harness.get_by_label("Play recording").click();
        harness.run_steps(4);
        harness.get_by_label("Pause playback").click();
        harness.run_steps(2);
        let paused = harness.state().dashboard.clock;
        assert!(paused > 0.0 && paused < 4.0);
        assert_eq!(harness.state().dashboard.cursor, 0);
        harness.run_steps(4);
        assert_eq!(harness.state().dashboard.clock, paused);
        harness.get_by_label("Play recording").click();
        harness.run_steps(4);
        assert!(harness.state().dashboard.clock > paused);
        assert_eq!(harness.state().dashboard.cursor, 0);
        harness.get_by_label("Pause playback").click();
        harness.run_steps(2);
        let slider = harness.get_by_role(egui::accesskit::Role::Slider).rect();
        let start = egui::pos2(slider.left() + 5.0, slider.center().y);
        harness.hover_at(start);
        harness.drag_at(start);
        harness.run_steps(2);
        harness.drop_at(start);
        harness.run_steps(2);
        assert_eq!(harness.state().dashboard.clock, 0.0);
        assert_eq!(harness.state().dashboard.cursor, 0);
        harness.get_by_label("Play recording").click();
        harness.run_steps(4);
        assert!(harness.state().dashboard.clock < paused);
    }

    #[test]
    fn recorded_log_imports_into_the_same_pid_rows_and_scrubs() {
        let path = std::env::temp_dir().join(format!(
            "car-diag-pid-log-{}-{}.jsonl",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut file = open_log(&path).unwrap();
        for (pid, value) in [(0x0c, 1234.0), (0x0d, 50.0)] {
            record(
                &mut file,
                &[Sample {
                    pid,
                    rows: vec![value.to_string()],
                    readings: vec![Reading {
                        key: (None, "test".into()),
                        unit: "unit".into(),
                        value,
                    }],
                }],
            )
            .unwrap();
        }
        drop(file);
        let mut dashboard = Dashboard::default();
        dashboard.load(import(&path).unwrap());
        assert_eq!(dashboard.selected[&0x0c].values, ["1234"]);
        assert!(dashboard.selected[&0x0d].values.is_empty());
        dashboard.scrub(1);
        assert_eq!(dashboard.selected[&0x0d].values, ["50"]);
        std::fs::remove_file(path).unwrap();
    }
}
