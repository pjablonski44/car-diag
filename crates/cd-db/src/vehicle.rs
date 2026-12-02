use crate::Pid;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    io,
    path::Path,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VehicleProfile {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub source: String,
    pub verified: bool,
    #[serde(default)]
    pub vin_prefixes: Vec<String>,
    #[serde(default)]
    pub engine_codes: Vec<String>,
    #[serde(default)]
    pub pid_descriptions: BTreeMap<u8, String>,
    #[serde(default)]
    pub tpms_market: Option<cd_tpms::Market>,
    pub ecus: Vec<EcuProfile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EcuProfile {
    pub name: String,
    pub request_id: u32,
    pub response_id: u32,
    #[serde(default)]
    pub bus: Option<Bus>,
    #[serde(default)]
    pub part_numbers: Vec<String>,
    #[serde(default)]
    pub dids: Vec<DidProfile>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Bus {
    #[default]
    HsCan,
    MsCan,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DidProfile {
    pub did: u16,
    pub source: String,
    pub verified: bool,
    pub decoder: Pid,
}

impl VehicleProfile {
    pub fn parse(content: &str) -> io::Result<Self> {
        let profile: Self = serde_json::from_str(content)?;
        if profile.version != 1
            || !valid_id(&profile.id)
            || profile.name.trim().is_empty()
            || profile.source.trim().is_empty()
            || profile.ecus.is_empty()
            || profile
                .pid_descriptions
                .values()
                .any(|description| description.trim().is_empty())
            || profile.vin_prefixes.iter().any(|prefix| {
                prefix.is_empty()
                    || prefix.len() > 17
                    || !prefix.bytes().all(|b| {
                        b.is_ascii_digit()
                            || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'O' | b'Q'))
                    })
            })
        {
            return Err(invalid("invalid vehicle profile metadata"));
        }
        let mut requests = HashSet::new();
        let mut responses = HashSet::new();
        for ecu in &profile.ecus {
            if ecu.name.trim().is_empty()
                || !requests.insert((ecu.bus.unwrap_or_default(), ecu.request_id))
                || !responses.insert((ecu.bus.unwrap_or_default(), ecu.response_id))
                || ecu.request_id == ecu.response_id
                || ecu.request_id == 0x7df
                || ecu.request_id > 0x7ff
                || ecu.response_id > 0x7ff
            {
                return Err(invalid(
                    "invalid, functional broadcast, or duplicate 11-bit ECU address",
                ));
            }
            let mut dids = HashSet::new();
            for did in &ecu.dids {
                if did.source.trim().is_empty() || !dids.insert(did.did) || !did.decoder.is_valid()
                {
                    return Err(invalid("invalid or duplicate DID definition"));
                }
            }
        }
        Ok(profile)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    pub fn load_installed_file(path: &Path) -> io::Result<Self> {
        let profile = Self::load(path)?;
        if path.file_stem().and_then(|stem| stem.to_str()) != Some(profile.id.as_str()) {
            return Err(invalid("profile ID does not match file name"));
        }
        Ok(profile)
    }

    pub fn user_dir() -> Option<std::path::PathBuf> {
        let xdg = std::env::var_os("XDG_DATA_HOME").filter(|path| !path.is_empty());
        let root = xdg.map(std::path::PathBuf::from).or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".local/share"))
        })?;
        Some(root.join("car-diag/vehicles"))
    }

    pub fn load_named(id: &str) -> io::Result<Self> {
        if !valid_id(id) {
            return Err(invalid("invalid profile name"));
        }
        if id == "simulator" {
            return Self::parse(include_str!("simulator.json"));
        }
        let dir =
            Self::user_dir().ok_or_else(|| invalid("cannot determine user data directory"))?;
        Self::load_installed_file(&dir.join(format!("{id}.json")))
    }

    pub fn installed() -> io::Result<Vec<Self>> {
        let Some(dir) = Self::user_dir() else {
            return Ok(Vec::new());
        };
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err),
        };
        let mut profiles = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                if let Ok(profile) = Self::load_installed_file(&path) {
                    if profile.id != "simulator" {
                        profiles.push(profile);
                    }
                }
            }
        }
        profiles.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(profiles)
    }

    pub fn tpms_band_for_vin(vin: &str, vehicle: Option<&str>) -> io::Result<cd_tpms::Band> {
        let band = |profile: &Self| {
            if !profile.verified {
                return None;
            }
            cd_tpms::band_for_profile_vin(vin, &profile.vin_prefixes, profile.tpms_market?)
        };
        let no_match = || {
            invalid("no verified profile matches this VIN and specifies its market; select a market or band")
        };
        if let Some(id) = vehicle {
            return band(&Self::load_named(id)?).ok_or_else(no_match);
        }
        let mut matched = None;
        for profile in Self::installed()? {
            if let Some(candidate) = band(&profile) {
                if matched.is_some_and(|previous| previous != candidate) {
                    return Err(invalid(
                        "matching VIN profiles disagree on band; select a vehicle, market or band",
                    ));
                }
                matched = Some(candidate);
            }
        }
        matched.ok_or_else(no_match)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_schema_and_invalid_profiles() {
        let filename = include_str!("simulator.json");
        assert_eq!(VehicleProfile::parse(filename).unwrap().ecus.len(), 3);
        assert!(
            VehicleProfile::parse(&filename.replace("\"version\": 1", "\"version\": 2")).is_err()
        );
        assert!(VehicleProfile::parse(&filename.replace("2017", "2016")).is_err());
        assert!(VehicleProfile::load_named("../outside").is_err());
    }

    #[test]
    fn rejects_functional_broadcast_as_physical_request_address() {
        let filename = include_str!("simulator.json");
        let error = VehicleProfile::parse(&filename.replace("2016", "2015")).unwrap_err();
        assert!(error.to_string().contains("functional broadcast"));
    }
}
