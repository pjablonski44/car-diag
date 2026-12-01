use crate::Band;
use serde_json::Value;
use std::{
    fmt,
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const MAX_LINE: u64 = 64 * 1024;
const MAX_SAMPLES: usize = 1_000_000;
const CAPTURE_SECONDS: &str = "car_diag_capture_seconds";

#[derive(Clone, Copy, Debug, Ord, PartialOrd, Eq, PartialEq, Hash)]
pub struct SensorId(pub u64);

impl fmt::UpperHex for SensorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::UpperHex::fmt(&self.0, f)
    }
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub time: f64,
    pub id: SensorId,
    pub model: String,
    pub protocol: Option<u64>,
    pub pressure_kpa: Option<f64>,
    pub temperature_c: Option<f64>,
    pub rssi_db: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct SpeedSample {
    pub time: f64,
    pub kmh: f64,
}

#[derive(Default, Debug)]
pub struct Recording {
    pub samples: Vec<Sample>,
    pub ignored_lines: usize,
    pub malformed_lines: usize,
    pub observation_duration: Option<Duration>,
}

pub fn read_json_log(reader: impl BufRead) -> io::Result<Recording> {
    ingest(reader, io::sink(), None, |_| {})
}

fn ingest(
    mut reader: impl BufRead,
    mut log: impl Write,
    start: Option<Instant>,
    mut progress: impl FnMut(&Recording),
) -> io::Result<Recording> {
    let mut result = Recording::default();
    let mut line = Vec::new();
    let (mut first, mut last) = (f64::INFINITY, 0.0_f64);
    loop {
        line.clear();
        let size = (&mut reader)
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)?;
        if size == 0 {
            break;
        }
        if size as u64 > MAX_LINE {
            if !line.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
            result.malformed_lines += 1;
            continue;
        }
        log.write_all(&line)?;
        if start.is_some() && !line.ends_with(b"\n") {
            log.write_all(b"\n")?;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            result.ignored_lines += 1;
            continue;
        }
        let Ok(value) = serde_json::from_slice::<Value>(&line) else {
            result.malformed_lines += 1;
            continue;
        };
        if start.is_none() {
            if let Some(seconds) = value.get(CAPTURE_SECONDS).and_then(Value::as_f64) {
                if let Ok(duration) = Duration::try_from_secs_f64(seconds) {
                    result.observation_duration = Some(duration);
                    continue;
                }
            }
            if let Some(time) = number(value.get("time")).filter(|&time| valid_time(time)) {
                first = first.min(time);
                last = last.max(time);
            }
        }
        match sample_from_value(&value) {
            Ok(Some(sample)) => {
                if result.samples.len() == MAX_SAMPLES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "TPMS log exceeds one million samples",
                    ));
                }
                result.samples.push(sample);
                if let Some(start) = start {
                    result.observation_duration = Some(start.elapsed());
                }
                progress(&result);
            }
            Ok(None) => result.ignored_lines += 1,
            Err(()) => result.malformed_lines += 1,
        }
    }
    if let Some(start) = start {
        result.observation_duration = Some(start.elapsed());
    } else if result.observation_duration.is_none() && first <= last {
        result.observation_duration = Some(Duration::from_secs_f64(last - first));
    }
    log.flush()?;
    Ok(result)
}

fn sample_from_value(value: &Value) -> Result<Option<Sample>, ()> {
    let model = value.get("model").and_then(Value::as_str).unwrap_or("");
    let tpms_type = value
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("TPMS"));
    if !tpms_type && !model.to_ascii_lowercase().contains("tpms") {
        return Ok(None);
    }
    if model.is_empty() || model.len() > 80 || model.chars().any(char::is_control) {
        return Err(());
    }
    let id = value.get("id").and_then(sensor_id).ok_or(())?;
    let time = number(value.get("time"))
        .filter(|&time| valid_time(time))
        .ok_or(())?;
    let pressure_kpa = number(value.get("pressure_kPa"))
        .or_else(|| number(value.get("pressure_bar")).map(|pressure| pressure * 100.0))
        .or_else(|| number(value.get("pressure_PSI")).map(|pressure| pressure * 6.894_757))
        .filter(|pressure| pressure.is_finite());
    let temperature_c = number(value.get("temperature_C"))
        .or_else(|| {
            number(value.get("temperature_F")).map(|temperature| (temperature - 32.0) * 5.0 / 9.0)
        })
        .filter(|temperature| temperature.is_finite());
    if pressure_kpa.is_none() && temperature_c.is_none() {
        return Err(());
    }
    Ok(Some(Sample {
        time,
        id,
        model: model.into(),
        protocol: value.get("protocol").and_then(Value::as_u64),
        pressure_kpa,
        temperature_c,
        rssi_db: number(value.get("rssi")).filter(|&rssi| (-150.0..=50.0).contains(&rssi)),
    }))
}

fn number(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|num| num.is_finite())
}

fn sensor_id(value: &Value) -> Option<SensorId> {
    if let Some(decimal) = value.as_u64() {
        return Some(SensorId(decimal));
    }
    if let Some(signed) = value.as_i64() {
        return i32::try_from(signed)
            .ok()
            .map(|id| SensorId(u64::from(id as u32)));
    }
    let hex = value.as_str()?.trim();
    let hex = hex
        .strip_prefix("0x")
        .or_else(|| hex.strip_prefix("0X"))
        .unwrap_or(hex);
    if hex.len() > 16 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(hex, 16).ok().map(SensorId)
}

fn valid_time(time: f64) -> bool {
    (0.0..=253_402_300_799.0).contains(&time)
}

pub fn read_speed_log(reader: impl BufRead) -> io::Result<Vec<SpeedSample>> {
    let mut result = Vec::new();
    for (index, line) in reader.lines().enumerate() {
        let line = line?;
        let line = line.trim();
        if index == 0 && line == "timestamp_unix_s,speed_kmh" {
            continue;
        }
        if line.is_empty() {
            continue;
        }
        let sample = line
            .split_once(',')
            .and_then(|(time, kmh)| {
                let time = time.trim().parse().ok()?;
                let kmh = kmh.trim().parse().ok()?;
                (valid_time(time) && (0.0..=400.0).contains(&kmh))
                    .then_some(SpeedSample { time, kmh })
            })
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid speed CSV line {}", index + 1),
                )
            })?;
        if result.len() == MAX_SAMPLES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "speed log exceeds one million samples",
            ));
        }
        result.push(sample);
    }
    Ok(result)
}

#[derive(Debug)]
pub struct CaptureOptions {
    pub band: Band,
    pub duration: Duration,
    pub protocols: Vec<u16>,
}

pub struct Capture(CaptureOptions);

impl Capture {
    pub fn new(options: CaptureOptions) -> io::Result<Self> {
        let seconds = options.duration.as_secs();
        if seconds == 0 || seconds > 8 * 3600 || options.protocols.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "capture must run 1–28800 seconds and use positive protocol numbers",
            ));
        }
        Ok(Self(options))
    }

    pub fn record(&self, executable: &Path, log: impl Write) -> io::Result<Recording> {
        self.record_impl(executable, log, None, |_| {})
    }

    pub fn check_executable(executable: &Path) -> io::Result<()> {
        let status = Command::new(executable)
            .arg("-V")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("rtl_433 -V exited with {status}")))
        }
    }

    /// Report decoded frames during capture. On stop, retain frames already read or
    /// buffered in the pipe and flush the log before returning.
    pub fn record_live(
        &self,
        executable: &Path,
        log: impl Write,
        stop: &AtomicBool,
        progress: impl FnMut(&Recording),
    ) -> io::Result<Recording> {
        self.record_impl(executable, log, Some(stop), progress)
    }

    fn record_impl(
        &self,
        executable: &Path,
        mut log: impl Write,
        stop: Option<&AtomicBool>,
        progress: impl FnMut(&Recording),
    ) -> io::Result<Recording> {
        let mut command = Command::new(executable);
        command.args([
            "-c",
            "null",
            "-f",
            self.0.band.rtl_frequency(),
            "-F",
            "json",
            "-M",
            "time:unix:usec",
            "-M",
            "level",
            "-M",
            "protocol",
            "-T",
        ]);
        command.arg(self.0.duration.as_secs().to_string());
        for number in &self.0.protocols {
            command.arg("-R").arg(number.to_string());
        }
        let start = Instant::now();
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| {
                io::Error::new(
                    err.kind(),
                    format!(
                        "could not start {}: {err}; see the RTL-SDR hardware guide",
                        executable.display()
                    ),
                )
            })?;
        let stdout = child.stdout.take().expect("stdout requested as a pipe");
        let (result, status, stopped) = if let Some(stop) = stop {
            thread::scope(|scope| {
                let (done, completion) = mpsc::channel();
                let monitor = scope.spawn(move || {
                    let stopped = loop {
                        if stop.load(Ordering::Relaxed) {
                            break child.try_wait()?.is_none() && child.kill().is_ok();
                        }
                        match completion.recv_timeout(Duration::from_millis(50)) {
                            Ok(true) => break false,
                            Ok(false) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                                let _ = child.kill();
                                break false;
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    };
                    child.wait().map(|status| (status, stopped))
                });
                let result = ingest(BufReader::new(stdout), &mut log, Some(start), progress);
                let _ = done.send(result.is_ok());
                let (status, stopped) = monitor.join().expect("capture monitor panicked")?;
                Ok::<_, io::Error>((result, status, stopped))
            })?
        } else {
            let result = ingest(BufReader::new(stdout), &mut log, Some(start), progress);
            if result.is_err() {
                let _ = child.kill();
            }
            (result, child.wait()?, false)
        };
        let mut result = result?;
        if !status.success() && !stopped {
            return Err(io::Error::other(format!("rtl_433 exited with {status}; check SDR availability, permissions, and decoder options")));
        }
        let elapsed = start.elapsed();
        result.observation_duration = Some(elapsed);
        if !result.samples.is_empty() {
            writeln!(log, "{{\"{CAPTURE_SECONDS}\":{}}}", elapsed.as_secs_f64())?;
            log.flush()?;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bmw_signed_ids_preserve_all_32_bits() {
        let input = br#"{"model":"BMW-GEN3","type":"TPMS","id":-2147483647,"time":1730000010,"pressure_kPa":215}
{"model":"BMW-GEN3","type":"TPMS","id":2147483649,"time":1730000011,"pressure_kPa":215}
{"model":"BMW-GEN3","type":"TPMS","id":-2147483649,"time":1730000012,"pressure_kPa":215}
"#;
        let recording = read_json_log(input.as_slice()).unwrap();
        assert_eq!(recording.malformed_lines, 1);
        assert_eq!(recording.samples.len(), 2);
        assert!(recording
            .samples
            .iter()
            .all(|sample| sample.id == SensorId(0x80000001)));
    }

    use super::*;

    #[test]
    fn mixed_log_is_normalized_and_errors_counted() {
        let input = br#"{"model":"Toyota","type":"TPMS","id":"0012AB34","time":"1730000010.000010","pressure_kPa":215.0,"temperature_C":20,"rssi":-10,"protocol":110}
{"model":"Acme-TPMS","id":1223476,"time":1730000020.1,"pressure_bar":2.15,"temperature_F":68}
{"model":"Acme-TPMS","id":"12AB34","time":"2025-01-01 01:02","pressure_kPa":200}
{"model":"Weather","id":38,"time":1730000030,"temperature_C":21}
not json
"#;
        let recording = read_json_log(input.as_slice()).unwrap();
        assert_eq!((recording.ignored_lines, recording.malformed_lines), (1, 2));
        assert_eq!(recording.samples.len(), 2);
        assert_eq!(recording.samples[0].id, recording.samples[1].id);
        assert_eq!(
            recording.samples[0].pressure_kpa,
            recording.samples[1].pressure_kpa
        );
        assert_eq!(recording.samples[1].temperature_c, Some(20.0));
        assert_eq!(recording.samples[0].protocol, Some(110));
    }

    #[test]
    fn oversized_line_does_not_hide_following_packet() {
        let recording = read_json_log(
            format!(
                "{}\n{{\"model\":\"Acme-TPMS\",\"time\":1234,\"id\":2,\"pressure_PSI\":34}}\n",
                "x".repeat(MAX_LINE as usize)
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(recording.malformed_lines, 1);
        assert_eq!(recording.samples[0].id, SensorId(2));
    }

    #[test]
    fn speed_csv_validates_values() {
        assert_eq!(
            read_speed_log(&b"timestamp_unix_s,speed_kmh\n1730000010.1,37\n"[..]).unwrap()[0].kmh,
            37.0
        );
        assert!(read_speed_log(&b"123,NaN\n"[..]).is_err());
    }
}
