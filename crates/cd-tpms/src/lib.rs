mod ingest;
mod ranking;

pub use ingest::{
    read_json_log, read_speed_log, Capture, CaptureOptions, Recording, Sample, SensorId,
    SpeedSample,
};
pub use ranking::{rank, rank_recording, write_suggestions_csv, Analysis, SensorStats, WheelCount};

use serde::Deserialize;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Band {
    Mhz315,
    Mhz433,
}

impl Band {
    pub fn rtl_frequency(self) -> &'static str {
        match self {
            Self::Mhz315 => "315M",
            Self::Mhz433 => "433.92M",
        }
    }
}

impl fmt::Display for Band {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mhz315 => f.write_str("315 MHz"),
            Self::Mhz433 => f.write_str("433.92 MHz"),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Market {
    Europe,
    NorthAmerica,
    Japan,
}

impl Market {
    pub fn default_band(self) -> Band {
        match self {
            Self::Europe => Band::Mhz433,
            Self::NorthAmerica | Self::Japan => Band::Mhz315,
        }
    }
}

pub fn band_for_profile_vin(vin: &str, prefixes: &[String], market: Market) -> Option<Band> {
    let vin = vin.trim().to_ascii_uppercase();
    let valid = vin.len() == 17
        && vin.bytes().all(|b| {
            b.is_ascii_digit() || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'O' | b'Q'))
        });
    (valid
        && prefixes
            .iter()
            .any(|prefix| prefix.len() > 3 && vin.starts_with(prefix)))
    .then(|| market.default_band())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_market_and_profile_scoped_vin() {
        let vin = "JTJHY7AX0D4100001";
        assert_eq!(Market::Europe.default_band(), Band::Mhz433);
        assert_eq!(Market::NorthAmerica.default_band(), Band::Mhz315);
        assert_eq!(Market::Japan.default_band(), Band::Mhz315);
        assert_eq!(
            band_for_profile_vin(vin, &["JTJHY7AX".into()], Market::Europe),
            Some(Band::Mhz433)
        );
        assert_eq!(
            band_for_profile_vin(vin, &["JTJ".into()], Market::Japan),
            None
        );
        assert_eq!(
            band_for_profile_vin(vin, &["JTJ123".into()], Market::Japan),
            None
        );
    }
}
