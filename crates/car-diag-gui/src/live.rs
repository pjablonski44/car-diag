use crate::{state::Model, worker::Job};
use cd_adapter::Adapter;
use cd_diag::{new_private_file, read, source};
use cd_transport::Transport;
use eframe::egui;
use std::{
    io::Write,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) pids: Vec<u8>,
    pub(crate) samples: u16,
    pub(crate) interval_ms: u64,
    pub(crate) speed_path: Option<PathBuf>,
}

pub(crate) struct Form {
    pids: String,
    samples: u16,
    interval_ms: u64,
    speed_path: String,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            pids: "0C 0D".into(),
            samples: 10,
            interval_ms: 1000,
            speed_path: String::new(),
        }
    }
}

pub(crate) fn run(
    adapter: &mut Adapter<impl Transport>,
    request: Request,
    replay: bool,
    mut pid_log: Option<&mut crate::dashboard::PidLog>,
) -> Result<Vec<String>, Box<dyn std::error::Error + Send + Sync>> {
    let Request {
        pids,
        samples,
        interval_ms,
        speed_path,
    } = request;
    if speed_path.is_some() && (replay || !pids.contains(&0x0d)) {
        return Err(
            "Speed logging requires a current stream including PID 0D (not replay).".into(),
        );
    }
    let mut speed = speed_path.as_deref().map(new_private_file).transpose()?;
    if let Some(file) = &mut speed {
        writeln!(file, "timestamp_unix_s,speed_kmh")?;
    }
    let mut rows = Vec::new();
    for sample in 1..=samples {
        let mut speed_recorded = false;
        for &pid in &pids {
            let log_file = pid_log
                .as_deref_mut()
                .and_then(crate::dashboard::PidLog::active_file);
            let replies = read::pid(adapter, pid)?;
            if replies.is_empty() {
                rows.push(format!(
                    "Sample {sample} · PID {pid:02X}: no reply / unsupported"
                ));
            }
            for reply in &replies {
                if let (0x0d, false, Ok([kmh]), Some(file)) =
                    (pid, speed_recorded, reply.value.as_deref(), &mut speed)
                {
                    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
                    writeln!(file, "{:.3},{kmh}", now.as_secs_f64())?;
                    speed_recorded = true;
                }
                let value = crate::worker::format_pid(
                    pid,
                    reply.value.clone().map_err(|err| err.to_string()),
                );
                rows.push(format!(
                    "Sample {sample} · {} · PID {pid:02X}: {value}",
                    source(reply.source)
                ));
            }
            if let Some(file) = log_file {
                crate::dashboard::record(
                    file,
                    &[crate::dashboard::sample_from_replies(pid, Ok(replies))],
                )?;
            }
        }
        if sample < samples {
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
    }
    Ok(rows)
}

pub(crate) fn show(ui: &mut egui::Ui, model: &mut Model) {
    let mut request = None;
    ui.collapsing("Batch sampling and speed CSV", |ui| {
        let form = &mut model.live_batch;
        ui.horizontal(|ui| {
            let label = ui.label("Hex PIDs (space or comma separated)");
            ui.text_edit_singleline(&mut form.pids)
                .labelled_by(label.id);
        });
        ui.horizontal(|ui| {
            let samples = ui.label("Samples");
            ui.add(egui::DragValue::new(&mut form.samples).range(1..=u16::MAX))
                .labelled_by(samples.id);
            let interval = ui.label("Interval (ms)");
            ui.add(egui::DragValue::new(&mut form.interval_ms))
                .labelled_by(interval.id);
        });
        ui.horizontal(|ui| {
            let label = ui.label("New speed CSV path (optional)");
            ui.text_edit_singleline(&mut form.speed_path)
                .labelled_by(label.id);
        });
        if ui
            .add_enabled(
                model.connected && model.busy.is_none(),
                egui::Button::new("Run live batch"),
            )
            .clicked()
        {
            let pids = form
                .pids
                .split(|ch: char| ch == ',' || ch.is_whitespace())
                .filter(|pid| !pid.is_empty())
                .map(|pid| {
                    u8::from_str_radix(pid.trim_start_matches("0x").trim_start_matches("0X"), 16)
                })
                .collect::<Result<Vec<_>, _>>();
            match pids {
                Ok(pids) if !pids.is_empty() => {
                    request = Some(Request {
                        pids,
                        samples: form.samples,
                        interval_ms: form.interval_ms,
                        speed_path: (!form.speed_path.trim().is_empty())
                            .then(|| form.speed_path.trim().into()),
                    })
                }
                _ => model.error = Some("Enter at least one valid hexadecimal PID (00–FF).".into()),
            }
        }
    });
    if let Some(request) = request {
        model.send(Job::LiveBatch(request), "Sampling live PIDs");
    }
}
