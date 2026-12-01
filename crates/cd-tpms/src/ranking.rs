use crate::{Recording, Sample, SensorId, SpeedSample};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

const WINDOW_SECONDS: f64 = 120.0;
const MOVING_KMH: f64 = 25.0;
const IDLE_KMH: f64 = 5.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WheelCount {
    Four,
    Five,
}

impl WheelCount {
    fn count(self) -> usize {
        match self {
            Self::Four => 4,
            Self::Five => 5,
        }
    }
}

#[derive(Debug)]
pub struct SensorStats {
    pub id: SensorId,
    pub model: String,
    pub protocol: Option<u64>,
    pub frames: usize,
    pub frames_per_drive_minute: Option<f64>,
    pub first_seen: f64,
    pub last_seen: f64,
    pub pressure_kpa: Option<(f64, f64)>,
    pub temperature_c: Option<(f64, f64)>,
    pub mean_rssi_db: Option<f64>,
    pub observed_windows: usize,
    pub moving_windows: usize,
    pub idle_windows: usize,
    pub persistence: f64,
    pub speed_association: Option<f64>,
    pub co_occurrence: f64,
    pub continuity: f64,
    pub confidence: f64,
    pub stationary_nearby: bool,
}

#[derive(Debug, Default)]
pub struct Analysis {
    pub duration_seconds: f64,
    pub has_speed: bool,
    pub observation_windows: usize,
    pub moving_windows: usize,
    pub idle_windows: usize,
    pub sensors: Vec<SensorStats>,
    pub suggestions: Vec<SensorId>,
}

#[derive(Default)]
struct MotionWindow {
    first: Option<f64>,
    last: Option<f64>,
    moving: usize,
    idle: usize,
    total: usize,
}

impl MotionWindow {
    fn record(&mut self, sample: &SpeedSample) {
        self.first = Some(
            self.first
                .map_or(sample.time, |first| first.min(sample.time)),
        );
        self.last = Some(self.last.map_or(sample.time, |last| last.max(sample.time)));
        self.total += 1;
        self.moving += usize::from(sample.kmh >= MOVING_KMH);
        self.idle += usize::from(sample.kmh < IDLE_KMH);
    }

    fn classified(&self) -> Option<bool> {
        if self.total < 3 || self.last? - self.first? < 20.0 {
            return None;
        }
        if self.moving * 3 >= self.total * 2 {
            Some(true)
        } else if self.idle * 3 >= self.total * 2 {
            Some(false)
        } else {
            None
        }
    }
}

struct Candidate {
    stats: SensorStats,
    active: BTreeSet<u64>,
    uncapped_confidence: f64,
}

pub fn rank(samples: &[Sample], speed: &[SpeedSample], wheels: WheelCount) -> Analysis {
    rank_observations(samples, speed, wheels, None)
}

pub fn rank_recording(
    recording: &Recording,
    speed: &[SpeedSample],
    wheels: WheelCount,
) -> Analysis {
    rank_observations(
        &recording.samples,
        speed,
        wheels,
        recording
            .observation_duration
            .map(|duration| duration.as_secs_f64()),
    )
}

fn rank_observations(
    samples: &[Sample],
    speed: &[SpeedSample],
    wheels: WheelCount,
    duration: Option<f64>,
) -> Analysis {
    if samples.is_empty() {
        return Analysis {
            duration_seconds: duration.unwrap_or(0.0),
            has_speed: !speed.is_empty(),
            ..Analysis::default()
        };
    }
    let first = samples
        .iter()
        .map(|sample| sample.time)
        .fold(f64::INFINITY, f64::min);
    let last = samples.iter().map(|sample| sample.time).fold(0.0, f64::max);
    let duration_seconds = duration.unwrap_or(last - first);
    let mut ordered_speed = speed.to_vec();
    ordered_speed.sort_by(|a, b| a.time.total_cmp(&b.time));
    let driving: Vec<_> = ordered_speed
        .windows(2)
        .filter_map(|pair| {
            let (start, end) = (pair[0].time, pair[1].time);
            (pair[0].kmh > 0.0 && start.max(first) < end.min(last)).then_some((start, end))
        })
        .collect();
    let drive_seconds = if speed.is_empty() {
        duration_seconds
    } else {
        driving
            .iter()
            .map(|&(start, end)| end.min(last) - start.max(first))
            .sum()
    };
    let mut speed_windows = BTreeMap::<u64, MotionWindow>::new();
    for sample in speed {
        if (first..=last).contains(&sample.time) {
            speed_windows
                .entry(window(sample.time, first))
                .or_default()
                .record(sample);
        }
    }
    let (mut moving, mut idle) = (BTreeSet::new(), BTreeSet::new());
    for (key, speed) in speed_windows {
        match speed.classified() {
            Some(true) => {
                moving.insert(key);
            }
            Some(false) => {
                idle.insert(key);
            }
            None => {}
        }
    }
    let use_motion = !moving.is_empty();
    let enough_moving_windows = moving.len() >= 3;
    let observations = if enough_moving_windows {
        moving.len()
    } else {
        let windows = window(last, first) as usize + 1;
        if use_motion {
            windows - idle.len()
        } else {
            windows
        }
    };
    let mut by_id = BTreeMap::<SensorId, Vec<&Sample>>::new();
    for sample in samples {
        by_id.entry(sample.id).or_default().push(sample);
    }
    let mut candidates: Vec<_> = by_id
        .into_iter()
        .map(|(id, mut frames)| {
            frames.sort_unstable_by(|a, b| a.time.total_cmp(&b.time));
            let hits: BTreeSet<_> = frames
                .iter()
                .map(|sample| window(sample.time, first))
                .collect();
            let moving_windows = hits.intersection(&moving).count();
            let idle_windows = hits.intersection(&idle).count();
            let active = if enough_moving_windows {
                hits.intersection(&moving).copied().collect()
            } else if use_motion {
                hits.difference(&idle).copied().collect()
            } else {
                hits.clone()
            };
            let persistence = fraction(active.len(), observations);
            let speed_association = (use_motion && !idle.is_empty()).then(|| {
                fraction(moving_windows, moving.len()) - fraction(idle_windows, idle.len())
            });
            let stationary_nearby = use_motion && idle_windows >= 2 && moving_windows == 0;
            let pressure_kpa = range(&frames, |frame| frame.pressure_kpa);
            let temperature_c = range(&frames, |frame| frame.temperature_c);
            let rssi = frames.iter().filter_map(|sample| sample.rssi_db);
            let n = rssi.clone().count();
            let mean_rssi_db = (n > 0).then(|| rssi.sum::<f64>() / n as f64);
            let mut provenance = BTreeMap::<(&str, Option<u64>), usize>::new();
            for frame in &frames {
                *provenance
                    .entry((&frame.model, frame.protocol))
                    .or_default() += 1;
            }
            let ((model, protocol), _) = provenance
                .into_iter()
                .max_by_key(|&(_, count)| count)
                .unwrap();
            let continuity = continuity(&frames);
            let frames_per_drive_minute = (drive_seconds > 0.0).then(|| {
                let drive_frames = if speed.is_empty() {
                    frames.len()
                } else {
                    frames
                        .iter()
                        .filter(|frame| {
                            let i = driving.partition_point(|&(_, end)| end <= frame.time);
                            driving
                                .get(i)
                                .is_some_and(|&(start, _)| start <= frame.time)
                        })
                        .count()
                };
                drive_frames as f64 / (drive_seconds / 60.0)
            });
            Candidate {
                stats: SensorStats {
                    id,
                    model: model.into(),
                    protocol,
                    frames: frames.len(),
                    frames_per_drive_minute,
                    first_seen: frames[0].time,
                    last_seen: frames[frames.len() - 1].time,
                    pressure_kpa,
                    temperature_c,
                    mean_rssi_db,
                    observed_windows: hits.len(),
                    moving_windows,
                    idle_windows,
                    persistence,
                    speed_association,
                    co_occurrence: 0.0,
                    continuity,
                    confidence: 0.0,
                    stationary_nearby,
                },
                active,
                uncapped_confidence: 0.0,
            }
        })
        .collect();

    // Compare with a bounded group of persistent peers rather than bursty nearby IDs.
    candidates.sort_by(|a, b| {
        b.stats
            .persistence
            .total_cmp(&a.stats.persistence)
            .then_with(|| a.stats.id.cmp(&b.stats.id))
    });
    let peers: Vec<_> = candidates
        .iter()
        .filter(|candidate| candidate.active.len() >= 3)
        .take(wheels.count() * 2)
        .map(|candidate| (candidate.stats.id, candidate.active.clone()))
        .collect();
    let evidence = (observations as f64 / 12.0).sqrt().min(1.0);
    for candidate in &mut candidates {
        let mut overlaps: Vec<_> = peers
            .iter()
            .filter(|(id, _)| *id != candidate.stats.id)
            .map(|(_, peer)| {
                let shared = peer.intersection(&candidate.active).count();
                fraction(shared, peer.len() + candidate.active.len() - shared)
            })
            .collect();
        overlaps.sort_by(|a, b| b.total_cmp(a));
        let peer_count = wheels.count() - 1;
        let stats = &mut candidate.stats;
        stats.co_occurrence =
            overlaps.into_iter().take(peer_count).sum::<f64>() / peer_count as f64;
        let association = stats
            .speed_association
            .map_or(0.5, |association| (1.0 + association) * 0.5);
        let score = 0.55 * stats.persistence
            + 0.20 * stats.co_occurrence
            + 0.15 * stats.continuity
            + 0.10 * association;
        let score = stats.frames_per_drive_minute.map_or(score, |rate| {
            let cadence = 1.0 - 1.0 / (1.0 + rate);
            0.95 * score + 0.05 * cadence
        });
        let motion_cap = if !enough_moving_windows {
            0.59
        } else if idle.is_empty() {
            0.84
        } else {
            1.0
        };
        candidate.uncapped_confidence = score * evidence;
        stats.confidence = candidate.uncapped_confidence.min(motion_cap);
    }
    candidates.sort_by(|a, b| {
        b.stats
            .confidence
            .total_cmp(&a.stats.confidence)
            .then_with(|| b.uncapped_confidence.total_cmp(&a.uncapped_confidence))
            .then_with(|| a.stats.id.cmp(&b.stats.id))
    });
    let suggestions = candidates
        .iter()
        .filter(|candidate| {
            candidate.active.len() >= 3
                && candidate.stats.confidence >= 0.45
                && !candidate.stats.stationary_nearby
        })
        .take(wheels.count())
        .map(|candidate| candidate.stats.id)
        .collect();
    Analysis {
        duration_seconds,
        has_speed: !speed.is_empty(),
        observation_windows: observations,
        moving_windows: moving.len(),
        idle_windows: idle.len(),
        sensors: candidates
            .into_iter()
            .map(|candidate| candidate.stats)
            .collect(),
        suggestions,
    }
}

fn range(samples: &[&Sample], value: impl Fn(&Sample) -> Option<f64>) -> Option<(f64, f64)> {
    let mut values = samples.iter().filter_map(|sample| value(sample));
    let first = values.next()?;
    Some(values.fold((first, first), |(lo, hi), value| {
        (lo.min(value), hi.max(value))
    }))
}

fn continuity(samples: &[&Sample]) -> f64 {
    let measurements = samples
        .iter()
        .filter(|sample| sample.pressure_kpa.is_some() || sample.temperature_c.is_some())
        .count();
    let plausible = samples
        .iter()
        .filter(|sample| {
            sample
                .pressure_kpa
                .is_none_or(|pressure| (100.0..=500.0).contains(&pressure))
                && sample
                    .temperature_c
                    .is_none_or(|temp| (-50.0..=125.0).contains(&temp))
        })
        .count();
    let mut comparisons = 0;
    let mut stable = 0;
    let mut last_pressure = None;
    let mut last_temperature = None;
    for sample in samples {
        let pressure =
            compare_measurement(&mut last_pressure, sample.time, sample.pressure_kpa, 20.0);
        let temperature = compare_measurement(
            &mut last_temperature,
            sample.time,
            sample.temperature_c,
            8.0,
        );
        if pressure.is_some() || temperature.is_some() {
            comparisons += 1;
            stable += usize::from(pressure.unwrap_or(true) && temperature.unwrap_or(true));
        }
    }
    0.55 * fraction(plausible, measurements)
        + 0.45
            * if comparisons == 0 {
                0.5
            } else {
                fraction(stable, comparisons)
            }
}

fn compare_measurement(
    previous: &mut Option<(f64, f64)>,
    time: f64,
    value: Option<f64>,
    tolerance: f64,
) -> Option<bool> {
    let value = value?;
    let (last_time, last_value) = previous.replace((time, value))?;
    let gap = time - last_time;
    (1.0..=600.0)
        .contains(&gap)
        .then(|| (value - last_value).abs() <= tolerance + 0.05 * gap)
}

fn window(time: f64, origin: f64) -> u64 {
    ((time - origin) / WINDOW_SECONDS).floor() as u64
}

fn fraction(n: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        n as f64 / total as f64
    }
}

pub fn write_suggestions_csv(analysis: &Analysis, mut output: impl Write) -> io::Result<()> {
    writeln!(output, "id_hex,id_decimal,confidence")?;
    for id in &analysis.suggestions {
        if let Some(sensor) = analysis.sensors.iter().find(|sensor| sensor.id == *id) {
            writeln!(output, "{:08X},{},{:.3}", id, id.0, sensor.confidence)?;
        }
    }
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alternating_pressure_and_temperature_frames_count_toward_continuity() {
        let mut samples = [
            (Some(220.0), None),
            (None, Some(20.0)),
            (Some(220.0), None),
            (None, Some(20.0)),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (pressure_kpa, temperature_c))| Sample {
            time: i as f64 * 30.0,
            id: SensorId(1),
            model: "SmarTire-AM".into(),
            protocol: None,
            pressure_kpa,
            temperature_c,
            rssi_db: None,
        })
        .collect::<Vec<_>>();
        assert_eq!(
            rank(&samples, &[], WheelCount::Four).sensors[0].continuity,
            1.0
        );
        samples[2].pressure_kpa = Some(320.0);
        samples[3].temperature_c = Some(60.0);
        assert_eq!(
            rank(&samples, &[], WheelCount::Four).sensors[0].continuity,
            0.55
        );
    }

    #[test]
    fn capped_candidates_are_ranked_by_uncapped_evidence() {
        let samples: Vec<_> = (0..12)
            .flat_map(|window| {
                (1..=5).map(move |id| Sample {
                    time: f64::from(window * 120),
                    id: SensorId(id),
                    model: "Toyota".into(),
                    protocol: None,
                    pressure_kpa: Some(if id == 1 && window % 2 == 0 {
                        320.0
                    } else {
                        220.0
                    }),
                    temperature_c: None,
                    rssi_db: None,
                })
            })
            .collect();
        let analysis = rank(&samples, &[], WheelCount::Four);
        assert!(analysis
            .sensors
            .iter()
            .all(|sensor| sensor.confidence == 0.59));
        assert_eq!(analysis.suggestions, [2, 3, 4, 5].map(SensorId));
    }

    #[test]
    fn sparse_speed_coverage_still_suggests_persistent_wheels() {
        let samples: Vec<_> = (0..12)
            .flat_map(|window| {
                (1..=4).map(move |id| Sample {
                    time: f64::from(window * 120),
                    id: SensorId(id),
                    model: "Toyota".into(),
                    protocol: None,
                    pressure_kpa: Some(220.0),
                    temperature_c: None,
                    rssi_db: None,
                })
            })
            .collect();
        for moving_windows in [1, 2] {
            let speed: Vec<_> = (0..moving_windows)
                .flat_map(|window| {
                    [0.0, 15.0, 30.0].map(|offset| SpeedSample {
                        time: f64::from(window * 120) + offset,
                        kmh: 50.0,
                    })
                })
                .collect();
            let analysis = rank(&samples, &speed, WheelCount::Four);
            assert_eq!(analysis.moving_windows, moving_windows as usize);
            assert_eq!(analysis.suggestions.len(), 4);
            assert!(analysis
                .sensors
                .iter()
                .all(|sensor| sensor.confidence <= 0.59));
        }
    }

    #[test]
    fn drive_minute_cadence_counts_moving_frames_and_changes_rank() {
        let samples: Vec<_> = [
            (1, 0.0),
            (2, 10.0),
            (2, 20.0),
            (1, 30.0),
            (1, 60.0),
            (1, 120.0),
            (2, 120.0),
        ]
        .into_iter()
        .map(|(id, time)| Sample {
            time,
            id: SensorId(id),
            model: "Toyota".into(),
            protocol: None,
            pressure_kpa: Some(220.0),
            temperature_c: None,
            rssi_db: None,
        })
        .collect();
        let speed = [
            SpeedSample {
                time: 120.0,
                kmh: 0.0,
            },
            SpeedSample {
                time: 30.0,
                kmh: 0.0,
            },
            SpeedSample {
                time: -10.0,
                kmh: 1.0,
            },
        ];
        let with_speed = rank(&samples, &speed, WheelCount::Four);
        assert_eq!(with_speed.sensors[0].id, SensorId(2));
        assert_eq!(with_speed.sensors[0].frames_per_drive_minute, Some(4.0));
        assert_eq!(with_speed.sensors[1].frames_per_drive_minute, Some(2.0));
        let without_speed = rank(&samples, &[], WheelCount::Four);
        assert_eq!(without_speed.sensors[0].id, SensorId(1));
        assert_eq!(without_speed.sensors[0].frames_per_drive_minute, Some(2.0));
        assert_eq!(without_speed.sensors[1].frames_per_drive_minute, Some(1.5));
        let stopped = speed.map(|sample| SpeedSample { kmh: 0.0, ..sample });
        assert!(rank(&samples, &stopped, WheelCount::Four)
            .sensors
            .iter()
            .all(|sensor| sensor.frames_per_drive_minute.is_none()));
    }

    #[test]
    fn capture_and_replays_use_the_full_observation_span_without_speed() {
        use crate::read_json_log;
        use std::time::Duration;

        let frames = concat!(
            "{\"model\":\"Toyota-TPMS\",\"id\":1,\"time\":540,\"pressure_kPa\":220}\n",
            "{\"model\":\"Toyota-TPMS\",\"id\":1,\"time\":660,\"pressure_kPa\":220}\n",
        );
        let live = Recording {
            observation_duration: Some(Duration::from_secs(1200)),
            ..read_json_log(frames.as_bytes()).unwrap()
        };
        let saved = format!("{frames}{{\"car_diag_capture_seconds\":1200}}\n");
        let external = format!("{{\"time\":0}}\n{frames}{{\"time\":1200}}\n");
        for recording in [
            live,
            read_json_log(saved.as_bytes()).unwrap(),
            read_json_log(external.as_bytes()).unwrap(),
        ] {
            let analysis = rank_recording(&recording, &[], WheelCount::Four);
            assert_eq!(analysis.duration_seconds, 1200.0);
            assert_eq!(analysis.sensors[0].frames_per_drive_minute, Some(0.1));
        }
        let legacy = read_json_log(frames.as_bytes()).unwrap();
        let analysis = rank_recording(&legacy, &[], WheelCount::Four);
        assert_eq!(analysis.sensors[0].frames_per_drive_minute, Some(1.0));
    }

    #[test]
    fn one_burst_cannot_become_a_suggestion_and_empty_is_valid() {
        let samples: Vec<_> = (0..500)
            .map(|i| Sample {
                time: 1730000000.0 + f64::from(i) / 1000.0,
                id: SensorId(1),
                model: "Toyota".into(),
                protocol: None,
                pressure_kpa: Some(220.0),
                temperature_c: Some(22.0),
                rssi_db: None,
            })
            .collect();
        let analysis = rank(&samples, &[], WheelCount::Four);
        assert_eq!(analysis.sensors[0].observed_windows, 1);
        assert!(analysis.suggestions.is_empty());
        assert!(rank(&[], &[], WheelCount::Five).sensors.is_empty());
    }
}
