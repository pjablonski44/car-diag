use super::{new_private_file, Result};
use cd_db::vehicle::VehicleProfile;
use cd_tpms::{
    band_for_profile_vin, rank_recording, read_json_log, read_speed_log, write_suggestions_csv,
    Analysis, Band, Capture, CaptureOptions, Market, Recording, SpeedSample, WheelCount,
};
use clap::{Args, Subcommand, ValueEnum};
use std::{
    fs::File,
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Subcommand)]
pub(crate) enum Action {
    /// Listen for TPMS using rtl_433 (or synthesize a drive with --sim).
    Sniff {
        /// Explicit SDR frequency, overriding the vehicle's market.
        #[arg(long, value_enum, conflicts_with_all = ["market", "vin"])]
        band: Option<BandArg>,
        /// Vehicle's original sales market, not its current location.
        #[arg(long, value_enum, conflicts_with = "vin")]
        market: Option<MarketArg>,
        /// Match an installed verified vehicle profile's VIN prefix and market.
        #[arg(long)]
        vin: Option<String>,
        /// Restrict VIN lookup to one named profile.
        #[arg(long, requires = "vin")]
        vehicle: Option<String>,
        /// Number of seconds to listen; simulator always models one hour.
        #[arg(long, default_value_t = 3600, value_parser = clap::value_parser!(u64).range(1..=28800))]
        duration_seconds: u64,
        /// Use a specific rtl_433 decoder number (repeatable).
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
        protocol: Vec<u16>,
        /// Save raw rtl_433 JSON lines to a new file for later replay.
        #[arg(long)]
        raw_log: Option<PathBuf>,
        #[command(flatten)]
        ranking: Ranking,
    },
    /// Rank sensor IDs from a saved rtl_433 JSON lines log (no hardware).
    Replay {
        log: PathBuf,
        #[command(flatten)]
        ranking: Ranking,
    },
    /// Read or update synthetic main/alternate TPMS ID banks.
    Ids {
        #[command(subcommand)]
        action: crate::coding::IdsAction,
    },
}

#[derive(Args)]
pub(crate) struct Ranking {
    /// Correlate with timestamp_unix_s,speed_kmh from a simultaneous read-only OBD log.
    #[arg(long)]
    speed_log: Option<PathBuf>,
    /// Suggest up to four or five sensors; spares may not transmit when parked.
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(4..=5))]
    wheels: u8,
    /// Write suggested IDs in hexadecimal and decimal to a new CSV file.
    #[arg(long)]
    export: Option<PathBuf>,
}

impl Ranking {
    fn wheel_count(&self) -> WheelCount {
        if self.wheels == 5 {
            WheelCount::Five
        } else {
            WheelCount::Four
        }
    }

    fn speed(&self) -> Result<Vec<SpeedSample>> {
        if let Some(path) = &self.speed_log {
            Ok(read_speed_log(BufReader::new(File::open(path)?))?)
        } else {
            Ok(Vec::new())
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum BandArg {
    #[value(name = "315")]
    Mhz315,
    #[value(name = "433.92")]
    Mhz433,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum MarketArg {
    Europe,
    NorthAmerica,
    Japan,
}

pub(crate) fn run(action: Action, sim: bool) -> Result<()> {
    let (recording, speed, ranking) = match action {
        Action::Ids { .. } => unreachable!(),
        Action::Replay { log, ranking } => {
            if sim {
                return Err("--sim applies to tpms sniff; tpms replay already runs offline".into());
            }
            let recording = read_json_log(BufReader::new(File::open(log)?))?;
            let speed = ranking.speed()?;
            (recording, speed, ranking)
        }
        Action::Sniff {
            band,
            market,
            vin,
            vehicle,
            duration_seconds,
            protocol,
            raw_log,
            ranking,
        } => {
            if sim {
                if band.is_some()
                    || market.is_some()
                    || vin.is_some()
                    || !protocol.is_empty()
                    || duration_seconds != 3600
                    || ranking.speed_log.is_some()
                {
                    return Err("the simulator supplies its own decoder, one-hour duration and speed samples; do not pass radio or speed options".into());
                }
                println!("Mode: synthetic one-hour TPMS drive (no SDR or vehicle connection)");
                let mut data = Vec::new();
                let mut speed = Vec::new();
                cd_sim::tpms::write_tpms_drive(usize::from(ranking.wheels), &mut data, &mut speed)?;
                if let Some(path) = raw_log {
                    new_private_file(&path)?.write_all(&data)?;
                }
                (
                    read_json_log(data.as_slice())?,
                    read_speed_log(speed.as_slice())?,
                    ranking,
                )
            } else {
                let band = match (band, market, vin) {
                    (Some(BandArg::Mhz315), _, _) => Band::Mhz315,
                    (Some(BandArg::Mhz433), _, _) => Band::Mhz433,
                    (_, Some(market), _) => match market {
                        MarketArg::Europe => Market::Europe,
                        MarketArg::NorthAmerica => Market::NorthAmerica,
                        MarketArg::Japan => Market::Japan,
                    }.default_band(),
                    (_, _, Some(vin)) => resolve_vin(&vin, vehicle.as_deref())?,
                    _ => return Err("select --band 315 or 433.92, --market, or a VIN that matches a verified profile; see docs/TPMS_HARDWARE.md".into()),
                };
                let capture = Capture::new(CaptureOptions {
                    band,
                    duration: Duration::from_secs(duration_seconds),
                    protocols: protocol,
                })?;
                println!("Listening on {band} for {duration_seconds} seconds. Set up before driving; do not operate the laptop while driving.");
                let raw: Box<dyn Write> = if let Some(path) = raw_log {
                    Box::new(new_private_file(&path)?)
                } else {
                    Box::new(io::sink())
                };
                let recording = capture.record(Path::new("rtl_433"), raw)?;
                let speed = ranking.speed()?;
                (recording, speed, ranking)
            }
        }
    };
    print_analysis(&recording, &speed, ranking)
}

fn resolve_vin(vin: &str, vehicle: Option<&str>) -> Result<Band> {
    fn profile_band(vin: &str, profile: &VehicleProfile) -> Option<Band> {
        if !profile.verified {
            return None;
        }
        band_for_profile_vin(vin, &profile.vin_prefixes, profile.tpms_market?)
    }
    let no_match =
        "no verified profile matches this VIN and specifies its market; use --market or --band";
    if let Some(id) = vehicle {
        return profile_band(vin, &VehicleProfile::load_named(id)?).ok_or_else(|| no_match.into());
    }
    let Some(directory) = VehicleProfile::user_dir() else {
        return Err(no_match.into());
    };
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Err(no_match.into()),
        Err(err) => return Err(err.into()),
    };
    let mut matched = None;
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Ok(profile) = VehicleProfile::load_installed_file(&path) else {
            continue;
        };
        if let Some(band) = profile_band(vin, &profile) {
            if matched.is_some_and(|prev| prev != band) {
                return Err(
                    "matching VIN profiles disagree on band; select --vehicle, --market or --band"
                        .into(),
                );
            }
            matched = Some(band);
        }
    }
    matched.ok_or_else(|| no_match.into())
}

fn print_analysis(recording: &Recording, speed: &[SpeedSample], options: Ranking) -> Result<()> {
    let analysis = rank_recording(recording, speed, options.wheel_count());
    println!(
        "{} TPMS frames, {} ignored lines, {} malformed lines; {:.1} minutes of observation.",
        recording.samples.len(),
        recording.ignored_lines,
        recording.malformed_lines,
        analysis.duration_seconds / 60.0
    );
    if analysis.moving_windows > 0 {
        println!(
            "OBD speed overlap: {} moving windows, {} stopped windows.",
            analysis.moving_windows, analysis.idle_windows
        );
    }
    if analysis.moving_windows < 3 {
        println!(
            "Fewer than three qualifying moving windows; using RF windows with lower confidence."
        );
    }
    let Analysis {
        sensors,
        suggestions,
        ..
    } = &analysis;
    for sensor in sensors {
        let marker = if suggestions.contains(&sensor.id) {
            "suggested"
        } else if sensor.stationary_nearby {
            "stationary nearby"
        } else {
            "not suggested"
        };
        let association = sensor
            .speed_association
            .map_or_else(|| "n/a".into(), |value| format!("{value:+.2}"));
        let protocol = sensor
            .protocol
            .map_or_else(|| "unknown".into(), |value| value.to_string());
        let rate = sensor
            .frames_per_drive_minute
            .map_or_else(|| "n/a".into(), |value| format!("{value:.2}"));
        let minute = if speed.is_empty() { "capture" } else { "drive" };
        println!(
            "{:08X} (decimal {}) {marker}: {} decoder #{protocol}, {} frames, {rate} frames/{minute}-minute, {} windows ({} moving/{} stopped), score {:.0}% [persistence {:.0}%, co-occurrence {:.0}%, continuity {:.0}%, speed association {association}]",
            sensor.id, sensor.id.0, sensor.model, sensor.frames, sensor.observed_windows, sensor.moving_windows, sensor.idle_windows,
            sensor.confidence * 100.0, sensor.persistence * 100.0, sensor.co_occurrence * 100.0, sensor.continuity * 100.0,
        );
        println!(
            "  Pressure: {}; temperature: {}; mean RSSI: {}.",
            format_range(sensor.pressure_kpa, "kPa"),
            format_range(sensor.temperature_c, "°C"),
            sensor
                .mean_rssi_db
                .map_or_else(|| "n/a".into(), |value| format!("{value:.1} dB")),
        );
    }
    println!(
        "{} of {} requested IDs suggested. Scores are heuristics, not probabilities; confirm IDs at each wheel before programming.",
        suggestions.len(), options.wheels
    );
    if suggestions.len() < usize::from(options.wheels) {
        println!("A spare or stored wheel may need a compatible 125 kHz trigger; do not fill a missing slot with a low-score ID.");
    }
    if let Some(path) = options.export {
        write_suggestions_csv(&analysis, new_private_file(&path)?)?;
        println!("Exported suggested IDs to {}", path.display());
    }
    Ok(())
}

fn format_range(range: Option<(f64, f64)>, unit: &str) -> String {
    range.map_or_else(
        || "n/a".into(),
        |(low, high)| format!("{low:.1}–{high:.1} {unit}"),
    )
}
