use cd_diag::new_private_file;
use cd_tpms::{
    rank_recording, read_json_log, read_speed_log, write_suggestions_csv, Analysis, Band, Capture,
    CaptureOptions, Market, Recording, SensorId, SpeedSample, WheelCount,
};
use std::collections::BTreeMap;
use std::{
    fs::File,
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

const RTL: &str = "rtl_433";
const INSTALL: &str = "On Ubuntu, run sudo apt install rtl-sdr rtl-433, then check again. See the setup guide if the package or driver is unavailable.";

enum Job {
    Check,
    Capture {
        band: Band,
        protocols: Vec<u16>,
        raw: Option<PathBuf>,
        stop: Arc<AtomicBool>,
        options: CaptureRanking,
    },
    Simulate {
        raw: Option<PathBuf>,
        wheels: WheelCount,
    },
    Replay {
        raw: PathBuf,
        speed: Option<PathBuf>,
        wheels: WheelCount,
    },
    Export {
        path: PathBuf,
        analysis: Arc<Analysis>,
    },
}

#[derive(Default)]
struct CaptureRanking {
    duration_seconds: Option<u64>,
    speed: Option<PathBuf>,
    wheels: Option<WheelCount>,
    vin: Option<(String, Option<String>)>,
}

enum Event {
    Progress(Observation),
    Complete(Result<(Option<Observation>, String), String>),
}

#[derive(Debug)]
struct Observation {
    analysis: Analysis,
    timeline: BTreeMap<SensorId, Vec<[f64; 2]>>,
}

impl Observation {
    fn from_recording(recording: &Recording, speed: &[SpeedSample], wheels: WheelCount) -> Self {
        let analysis = rank_recording(recording, speed, wheels);
        let start = recording
            .samples
            .iter()
            .map(|frame| frame.time)
            .min_by(f64::total_cmp)
            .unwrap_or_default();
        let mut timeline = BTreeMap::<_, Vec<_>>::new();
        for frame in &recording.samples {
            if let Some(pressure) = frame.pressure_kpa {
                timeline
                    .entry(frame.id)
                    .or_default()
                    .push([frame.time - start, pressure]);
            }
        }
        for points in timeline.values_mut() {
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
        Self { analysis, timeline }
    }
}

pub(crate) struct Worker {
    jobs: mpsc::SyncSender<Job>,
    events: mpsc::Receiver<Event>,
}

impl Worker {
    pub fn start(wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (jobs, input) = mpsc::sync_channel(1);
        let (output, events) = mpsc::channel();
        std::thread::Builder::new()
            .name("car-diag-tpms".into())
            .spawn(move || {
                let report = |event| {
                    if output.send(event).is_ok() {
                        wake();
                    }
                };
                while let Ok(job) = input.recv() {
                    let result = run(job, |update| report(Event::Progress(update)));
                    report(Event::Complete(result.map_err(|err| err.to_string())));
                }
            })?;
        Ok(Self { jobs, events })
    }
}

fn check_radio() -> io::Result<()> {
    Capture::check_executable(Path::new(RTL)).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("rtl_433 is unavailable: {err}. {INSTALL}"),
        )
    })
}

struct CaptureLog<'a> {
    path: Option<&'a Path>,
    file: Option<File>,
}

impl<'a> CaptureLog<'a> {
    fn new(path: Option<&'a Path>) -> io::Result<Self> {
        if let Some(path) = path {
            match path.symlink_metadata() {
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!(
                            "Choose a new capture path; {} already exists",
                            path.display()
                        ),
                    ))
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
            let parent = path
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            if !parent.is_dir() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput,
                    format!("Choose an existing capture folder; {} is not a directory or cannot be accessed", parent.display())));
            }
        }
        Ok(Self { path, file: None })
    }
}

impl Write for CaptureLog<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !bytes.is_empty() {
            if let Some(path) = self.path {
                if self.file.is_none() {
                    self.file = Some(new_private_file(path)?);
                }
            }
        }
        self.file
            .as_mut()
            .map_or(Ok(bytes.len()), |file| file.write(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}

fn run(
    job: Job,
    mut progress: impl FnMut(Observation),
) -> io::Result<(Option<Observation>, String)> {
    match job {
        Job::Check => {
            check_radio()?;
            Ok((
                None,
                "rtl_433 is available. Connect the USB SDR before starting.".into(),
            ))
        }
        Job::Capture {
            band,
            protocols,
            raw,
            stop,
            options,
        } => {
            let mut output = CaptureLog::new(raw.as_deref())?;
            let band = match options.vin {
                Some((vin, vehicle)) => {
                    cd_db::vehicle::VehicleProfile::tpms_band_for_vin(&vin, vehicle.as_deref())?
                }
                None => band,
            };
            let wheels = options.wheels.unwrap_or(WheelCount::Four);
            check_radio()?;
            let capture = Capture::new(CaptureOptions {
                band,
                duration: Duration::from_secs(options.duration_seconds.unwrap_or(3600)),
                protocols,
            })?;
            let mut last = None::<Instant>;
            let recording =
                capture.record_live(Path::new(RTL), &mut output, &stop, |recording| {
                    if last.is_none_or(|last| last.elapsed() >= Duration::from_secs(2)) {
                        last = Some(Instant::now());
                        progress(Observation::from_recording(recording, &[], wheels));
                    }
                })?;
            let ended = if stop.load(Ordering::Relaxed) {
                "stopped"
            } else {
                "finished"
            };
            let saved = match (output.path, output.file.is_some()) {
                (Some(path), true) => format!(" Saved JSONL to {}.", path.display()),
                (Some(_), false) => " No raw output to save.".into(),
                _ => String::new(),
            };
            let (observation, warning) = finish_capture(&recording, options.speed, wheels);
            Ok((
                Some(observation),
                format!("Capture on {band} {ended}.{saved}{warning}"),
            ))
        }
        Job::Simulate { raw, wheels } => {
            let (mut data, mut speed) = (Vec::new(), Vec::new());
            cd_sim::tpms::write_tpms_drive(
                if wheels == WheelCount::Four { 4 } else { 5 },
                &mut data,
                &mut speed,
            )?;
            if let Some(raw) = raw {
                new_private_file(&raw)?.write_all(&data)?;
            }
            let recording = read_json_log(data.as_slice())?;
            let speed = read_speed_log(speed.as_slice())?;
            Ok((
                Some(Observation::from_recording(&recording, &speed, wheels)),
                "Synthetic one-hour drive complete; no radio or vehicle was used.".into(),
            ))
        }
        Job::Replay { raw, speed, wheels } => {
            let recording = read_json_log(BufReader::new(File::open(&raw)?))?;
            let speed = load_speed(speed)?;
            Ok((
                Some(Observation::from_recording(&recording, &speed, wheels)),
                format!("Replayed {}. No radio or vehicle was used.", raw.display()),
            ))
        }
        Job::Export { path, analysis } => {
            write_suggestions_csv(&analysis, new_private_file(&path)?)?;
            Ok((
                None,
                format!("Suggested IDs exported to {}.", path.display()),
            ))
        }
    }
}

fn finish_capture(
    recording: &Recording,
    speed_path: Option<PathBuf>,
    wheels: WheelCount,
) -> (Observation, String) {
    match load_speed(speed_path) {
        Ok(speed) => (Observation::from_recording(recording, &speed, wheels), String::new()),
        Err(error) => (
            Observation::from_recording(recording, &[], wheels),
            format!(" Warning: Could not read the speed CSV ({error}); ranking uses capture time instead."),
        ),
    }
}

fn load_speed(path: Option<PathBuf>) -> io::Result<Vec<cd_tpms::SpeedSample>> {
    Ok(path
        .map(|path| read_speed_log(BufReader::new(File::open(path)?)))
        .transpose()?
        .unwrap_or_default())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum BandSource {
    #[default]
    Manual,
    Market(Market),
    Vin,
}

pub(crate) struct Model {
    pub worker: Option<Worker>,
    pub band: Band,
    pub band_source: BandSource,
    pub vin: String,
    pub vehicle: String,
    pub wheels: WheelCount,
    pub duration_seconds: u64,
    pub decoder_ids: String,
    pub raw_path: String,
    pub speed_path: String,
    pub export_path: String,
    pub analysis: Option<Arc<Analysis>>,
    pub timeline: BTreeMap<SensorId, Vec<[f64; 2]>>,
    pub sensor: Option<SensorId>,
    pub follow: bool,
    pub cursor: f64,
    pub message: String,
    pub error: bool,
    pub busy: bool,
    pub source: &'static str,
    pub imported: Option<String>,
    pub playback: crate::playback::Playback,
    stop: Option<Arc<AtomicBool>>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            worker: None,
            band: Band::Mhz433,
            band_source: BandSource::Manual,
            vin: String::new(),
            vehicle: String::new(),
            wheels: WheelCount::Four,
            duration_seconds: 3600,
            decoder_ids: String::new(),
            raw_path: String::new(),
            speed_path: String::new(),
            export_path: String::new(),
            analysis: None,
            timeline: BTreeMap::new(),
            sensor: None,
            follow: true,
            cursor: 0.0,
            message: String::new(),
            error: false,
            busy: false,
            source: "",
            imported: None,
            playback: Default::default(),
            stop: None,
        }
    }
}

impl Model {
    pub fn check(&mut self) {
        self.send(Job::Check, "Checking rtl_433...");
    }

    pub fn start(&mut self, sim: bool) {
        if self.busy {
            return;
        }
        let started = if sim {
            self.send(
                Job::Simulate {
                    raw: path(&self.raw_path),
                    wheels: self.wheels,
                },
                "Running the synthetic drive...",
            )
        } else {
            let Ok(protocols) = self
                .decoder_ids
                .split(|ch: char| ch == ',' || ch.is_whitespace())
                .filter(|id| !id.is_empty())
                .map(|id| {
                    id.parse::<std::num::NonZeroU16>()
                        .map(std::num::NonZeroU16::get)
                })
                .collect::<Result<Vec<_>, _>>()
            else {
                self.error = true;
                self.message =
                    "Enter positive decoder IDs from rtl_433 -R help, or leave blank for defaults."
                        .into();
                return;
            };
            let stop = Arc::new(AtomicBool::new(false));
            let band = match self.band_source {
                BandSource::Market(market) => market.default_band(),
                _ => self.band,
            };
            let options = CaptureRanking {
                duration_seconds: Some(self.duration_seconds),
                speed: path(&self.speed_path),
                wheels: Some(self.wheels),
                vin: (self.band_source == BandSource::Vin).then(|| {
                    (
                        self.vin.trim().into(),
                        (!self.vehicle.trim().is_empty()).then(|| self.vehicle.trim().into()),
                    )
                }),
            };
            let started = self.send(
                Job::Capture {
                    band,
                    protocols,
                    raw: path(&self.raw_path),
                    stop: Arc::clone(&stop),
                    options,
                },
                "Preparing radio capture...",
            );
            if started {
                self.stop = Some(stop);
            }
            started
        };
        if started {
            self.analysis = None;
            self.timeline.clear();
            self.imported = None;
            self.playback.stop();
            self.follow = true;
            self.source = if sim {
                "Simulator (synthetic OBD speed)"
            } else {
                "Radio capture"
            };
        }
    }

    pub fn replay(&mut self) {
        if let Some(raw) = path(&self.raw_path) {
            let speed = path(&self.speed_path);
            let source = if speed.is_some() {
                "Replay (OBD speed log supplied)"
            } else {
                "Replay (no OBD speed)"
            };
            if self.send(
                Job::Replay {
                    raw,
                    speed,
                    wheels: self.wheels,
                },
                "Reading the saved capture...",
            ) {
                self.analysis = None;
                self.timeline.clear();
                self.source = source;
                self.imported = Some(self.raw_path.trim().into());
                self.playback.stop();
                self.follow = false;
                self.cursor = 0.0;
            }
        }
    }

    pub fn export(&mut self) {
        if let (Some(path), Some(analysis)) = (path(&self.export_path), &self.analysis) {
            if !analysis.suggestions.is_empty() {
                self.send(
                    Job::Export {
                        path,
                        analysis: Arc::clone(analysis),
                    },
                    "Writing suggested IDs...",
                );
            }
        }
    }

    pub fn can_stop(&self) -> bool {
        self.stop
            .as_ref()
            .is_some_and(|stop| !stop.load(Ordering::Relaxed))
    }

    pub fn capture_pending(&self) -> bool {
        self.stop.is_some()
    }

    pub fn stop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Relaxed);
            self.message = "Stopping capture and finishing the log...".into();
        }
    }

    fn send(&mut self, job: Job, message: &str) -> bool {
        if self.busy {
            return false;
        }
        if !self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.jobs.try_send(job).is_ok())
        {
            self.error = true;
            self.message = "The TPMS worker is unavailable.".into();
            return false;
        }
        self.busy = true;
        self.error = false;
        self.message = message.into();
        true
    }

    pub fn update(&mut self) {
        while let Some(worker) = &self.worker {
            match worker.events.try_recv() {
                Ok(Event::Progress(observation)) => self.apply_observation(observation),
                Ok(Event::Complete(result)) => {
                    self.stop = None;
                    self.busy = false;
                    self.error = result.is_err();
                    match result {
                        Ok((analysis, message)) => {
                            if let Some(observation) = analysis {
                                self.apply_observation(observation);
                            }
                            self.message = message;
                        }
                        Err(err) => self.message = err,
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.stop = None;
                    self.busy = false;
                    self.error = true;
                    self.message = "The TPMS worker stopped. Restart the application.".into();
                }
            }
        }
    }

    fn apply_observation(&mut self, observation: Observation) {
        self.analysis = Some(Arc::new(observation.analysis));
        self.timeline = observation.timeline;
        if !self
            .sensor
            .is_some_and(|sensor| self.timeline.contains_key(&sensor))
        {
            self.sensor = self.timeline.keys().next().copied();
        }
        if self.follow {
            self.cursor = self
                .timeline
                .values()
                .filter_map(|points| points.last().map(|p| p[0]))
                .fold(0.0, f64::max);
        }
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        self.stop();
    }
}

fn path(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    (!value.is_empty()).then(|| PathBuf::from(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_capture_keeps_its_final_ranking_if_speed_csv_cannot_be_opened() {
        let mut raw = Vec::new();
        cd_sim::tpms::write_tpms_drive(4, &mut raw, &mut io::sink()).unwrap();
        let recording = read_json_log(raw.as_slice()).unwrap();
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml/speed.csv");
        let (observation, warning) = finish_capture(&recording, Some(missing), WheelCount::Four);
        assert!(!observation.analysis.has_speed);
        assert_eq!(observation.analysis.suggestions.len(), 4);
        assert!(!observation.timeline.is_empty());
        assert!(warning.contains("ranking uses capture time"));
    }

    #[test]
    fn capture_rejects_missing_folders_and_existing_logs_before_checking_radio() {
        let missing = std::env::temp_dir()
            .join(format!("car-diag-missing-{}", std::process::id()))
            .join("capture.jsonl");
        let existing = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        for (raw, kind, message) in [
            (
                missing,
                io::ErrorKind::InvalidInput,
                "Choose an existing capture folder",
            ),
            (existing, io::ErrorKind::AlreadyExists, "already exists"),
        ] {
            let error = run(
                Job::Capture {
                    band: Band::Mhz315,
                    protocols: vec![],
                    raw: Some(raw),
                    stop: Arc::new(AtomicBool::new(false)),
                    options: CaptureRanking::default(),
                },
                |_| panic!("capture should not start"),
            )
            .unwrap_err();
            assert_eq!(error.kind(), kind);
            assert!(error.to_string().contains(message));
        }
    }

    #[cfg(unix)]
    #[test]
    fn receiver_start_failure_does_not_consume_the_capture_path() {
        let path = std::env::temp_dir().join(format!(
            "car-diag-empty-capture-{}.jsonl",
            std::process::id()
        ));
        let capture = Capture::new(CaptureOptions {
            band: Band::Mhz315,
            duration: Duration::from_secs(2),
            protocols: vec![110],
        })
        .unwrap();
        let mut output = CaptureLog {
            path: Some(&path),
            file: None,
        };
        let stop = AtomicBool::new(false);
        assert!(capture
            .record_live(Path::new("/bin/false"), &mut output, &stop, |_| {})
            .is_err());
        assert!(!path.exists());
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../cd-tpms/tests/fixtures/rtl_433_mock.sh");
        capture
            .record_live(&fixture, output, &stop, |_| {})
            .unwrap();
        let parsed = read_json_log(BufReader::new(File::open(&path).unwrap())).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(parsed.samples.len(), 1);
    }

    #[test]
    fn simulator_job_updates_the_model_with_ranked_wheels_and_rate() {
        let (jobs, input) = mpsc::sync_channel(1);
        let (output, events) = mpsc::channel();
        let mut model = Model::default();
        model.worker.replace(Worker { jobs, events });
        model.start(true);
        assert!(model.busy && !model.can_stop());
        let job = input.try_recv().unwrap();
        assert!(matches!(job, Job::Simulate { .. }));
        output
            .send(Event::Complete(
                run(job, |_| {}).map_err(|err| err.to_string()),
            ))
            .unwrap();
        model.update();
        assert!(!model.busy && !model.error);
        let analysis = model.analysis.as_ref().unwrap();
        assert!(analysis.has_speed);
        assert_eq!(analysis.suggestions.len(), 4);
        for id in &analysis.suggestions {
            assert!(cd_sim::tpms::OWN_IDS[..4].contains(&id.0));
            let sensor = analysis
                .sensors
                .iter()
                .find(|sensor| sensor.id == *id)
                .unwrap();
            assert!(sensor.frames_per_drive_minute.unwrap() > 0.0);
        }
        model.export_path = "wheels.csv".into();
        model.export();
        assert!(
            matches!(input.try_recv(), Ok(Job::Export { path, .. }) if path == Path::new("wheels.csv"))
        );
    }

    #[test]
    fn simulator_capture_and_import_use_the_same_pressure_timeline() {
        let raw = std::env::temp_dir().join(format!(
            "car-diag-tpms-timeline-{}.jsonl",
            std::process::id()
        ));
        let wheels = WheelCount::Four;
        let (live, _) = run(
            Job::Simulate {
                raw: Some(raw.clone()),
                wheels,
            },
            |_| {},
        )
        .unwrap();
        let (imported, _) = run(
            Job::Replay {
                raw: raw.clone(),
                speed: None,
                wheels,
            },
            |_| {},
        )
        .unwrap();
        std::fs::remove_file(raw).unwrap();
        let mut model = Model::default();
        model.apply_observation(live.unwrap());
        assert!(model.cursor > 0.0);
        let timeline = std::mem::take(&mut model.timeline);
        model.apply_observation(imported.unwrap());
        assert_eq!(model.timeline, timeline);
    }

    #[test]
    fn capture_stop_retains_the_latest_ranking_until_completion() {
        let (jobs, input) = mpsc::sync_channel(1);
        let (output, events) = mpsc::channel();
        let mut model = Model::default();
        model.worker.replace(Worker { jobs, events });
        model.band = Band::Mhz315;
        model.raw_path = "capture.jsonl".into();
        model.decoder_ids = "0".into();
        model.start(false);
        assert!(model.error && !model.busy && input.try_recv().is_err());
        model.decoder_ids = "110, 203 204".into();
        model.start(false);
        let Job::Capture {
            band,
            protocols,
            raw,
            stop,
            ..
        } = input.try_recv().unwrap()
        else {
            panic!("expected capture");
        };
        assert_eq!(band, Band::Mhz315);
        assert_eq!(protocols, [110, 203, 204]);
        assert_eq!(raw.as_deref(), Some(Path::new("capture.jsonl")));
        output
            .send(Event::Progress(Observation {
                analysis: Analysis::default(),
                timeline: BTreeMap::new(),
            }))
            .unwrap();
        model.update();
        assert!(model.analysis.is_some());
        assert!(!model.analysis.as_ref().unwrap().has_speed);
        model.stop();
        assert!(stop.load(Ordering::Relaxed));
        assert!(model.busy && !model.can_stop());
        output
            .send(Event::Complete(Ok((None, "Stopped".into()))))
            .unwrap();
        model.update();
        assert!(!model.busy && model.analysis.is_some());
    }
}
