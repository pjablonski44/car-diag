use serde_json::json;
use std::io::{self, Write};

pub const OWN_IDS: [u64; 5] = [0x00a1b201, 0x00a1b202, 0x00a1b203, 0x00a1b204, 0x00a1b205];
pub const PARKED_ID: u64 = 0xbad50005;
pub const TRAFFIC_ID: u64 = 0xbad71000;
const START: u64 = 1_730_000_040;

pub fn write_tpms_drive(
    own_sensor_count: usize,
    mut json_log: impl Write,
    mut speed_log: impl Write,
) -> io::Result<()> {
    if !(4..=5).contains(&own_sensor_count) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "drive needs four or five synthetic wheel sensors",
        ));
    }
    writeln!(speed_log, "timestamp_unix_s,speed_kmh")?;
    for second in 0..3600u64 {
        let parked = is_parked(second);
        if second.is_multiple_of(5) {
            let speed = if parked { 0 } else { 32 + (second / 30) % 58 };
            writeln!(speed_log, "{},{speed}", START + second)?;
        }
        for (wheel, id) in OWN_IDS[..own_sensor_count].iter().enumerate() {
            let offset = 10 + wheel as u64 * 8;
            if (!parked
                && second % 60 == offset
                && !(second / 60 + wheel as u64).is_multiple_of(11))
                || (parked && second % 600 == offset)
            {
                packet(
                    &mut json_log,
                    second,
                    *id,
                    218 + wheel as u64 + second / 300,
                    18 + second / 300,
                    -10.0 - wheel as f64,
                )?;
            }
        }
        if parked && second.is_multiple_of(10) {
            packet(&mut json_log, second, PARKED_ID, 232, 20, -9.0)?;
        }
        if (960..1200).contains(&second) {
            // More packets than any wheel, but only a brief traffic encounter.
            packet(&mut json_log, second, TRAFFIC_ID, 224, 27, -5.0)?;
        }
        if second % 95 == 7 {
            packet(
                &mut json_log,
                second,
                0xf0000000 + second / 95,
                203,
                11,
                -28.0,
            )?;
        }
        if second % 400 == 1 {
            writeln!(
                json_log,
                "{}",
                json!({"model": "Weather", "id": 12, "time": START + second, "temperature_C": 20})
            )?;
        }
        if second % 500 == 1 {
            writeln!(json_log, "{{incomplete")?;
        }
    }
    json_log.flush()?;
    speed_log.flush()
}

fn is_parked(second: u64) -> bool {
    matches!(second, 0..=239 | 1555..=1799 | 3240..=3599)
}

fn packet(
    output: &mut impl Write,
    second: u64,
    id: u64,
    pressure: u64,
    temp: u64,
    rssi: f64,
) -> io::Result<()> {
    writeln!(
        output,
        "{}",
        json!({
            "model": "Toyota", "type": "TPMS", "id": format!("{id:08X}"),
            "time": format!("{}.125000", START + second),
            "pressure_kPa": pressure, "temperature_C": temp, "rssi": rssi, "protocol": 110
        })
    )
}
