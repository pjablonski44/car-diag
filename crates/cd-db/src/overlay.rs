use crate::{coding::Procedure, generic, vehicle::Bus, Field};
use serde::Deserialize;
use std::{collections::HashSet, io, path::Path, sync::OnceLock};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Overlay {
    pub version: u32,
    pub id: String,
    pub vehicle: VehicleKey,
    #[serde(default)]
    pub simulator_only: bool,
    pub source: String,
    pub verified: bool,
    pub ecus: Vec<Ecu>,
    #[serde(default)]
    pub recipes: Vec<Recipe>,
    #[serde(default)]
    pub coding: Vec<Procedure>,
}

#[derive(Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VehicleKey {
    pub make: String,
    pub model: String,
    pub year: u16,
    pub engine: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ecu {
    pub id: String,
    pub name: String,
    pub bus: Bus,
    pub request_id: u32,
    pub response_id: u32,
    #[serde(default)]
    pub can_29bit: bool,
    #[serde(default)]
    pub isotp_extended_address: Option<ExtendedAddress>,
    pub dids: Vec<Did>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtendedAddress {
    pub request: u8,
    pub response: u8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Did {
    pub did: u16,
    pub description: String,
    pub hints: Vec<String>,
    pub source: String,
    pub verified: bool,
    pub fields: Vec<Field>,
    #[serde(default)]
    pub simulation: Option<Simulation>,
}

/// Simulator reply for a DID: hex data after the `62 <DID>` echo and the values it must decode to.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Simulation {
    pub response: String,
    pub values: Vec<f64>,
}

impl Simulation {
    pub fn data(&self) -> Option<Vec<u8>> {
        let hex = self.response.as_bytes();
        if hex.is_empty() || !hex.len().is_multiple_of(2) {
            return None;
        }
        hex.chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
            .collect()
    }

    fn matches(&self, fields: &[Field]) -> bool {
        self.data().is_some_and(|data| {
            fields.len() == self.values.len()
                && fields.iter().zip(&self.values).all(|(field, expected)| {
                    field
                        .decode(&data)
                        .is_some_and(|reading| (reading.value - expected).abs() < 1e-9)
                })
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: String,
    pub description: String,
    pub watches: Vec<Watch>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watch {
    pub ecu: String,
    pub signal: Signal,
    #[serde(default)]
    pub field: usize,
    pub expected: [f64; 2],
    pub interpretation: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Signal {
    Pid { id: u8 },
    Did { id: u16 },
}

impl Overlay {
    pub fn load_bundled(id: &str) -> io::Result<Self> {
        let index = bundled()
            .iter()
            .position(|overlay| overlay.id == id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown bundled overlay"))?;
        Self::parse(BUNDLED[index])
    }

    pub fn parse(json: &str) -> io::Result<Self> {
        let overlay: Self = serde_json::from_str(json)?;
        let key = &overlay.vehicle;
        if overlay.version != 1
            || !valid_id(&overlay.id)
            || !nonempty(&[&key.make, &key.model, &key.engine, &overlay.source])
            || !(1980..=2200).contains(&key.year)
            || overlay.ecus.is_empty()
            || (overlay.simulator_only && overlay.verified)
        {
            return Err(invalid("invalid overlay metadata"));
        }
        let (mut names, mut tx, mut rx) = (HashSet::new(), HashSet::new(), HashSet::new());
        for ecu in &overlay.ecus {
            if !valid_id(&ecu.id)
                || !nonempty(&[&ecu.name])
                || !names.insert(&ecu.id)
                || !tx.insert((
                    ecu.bus,
                    ecu.can_29bit,
                    ecu.request_id,
                    ecu.isotp_extended_address
                        .as_ref()
                        .map(|address| address.request),
                ))
                || !rx.insert((
                    ecu.bus,
                    ecu.can_29bit,
                    ecu.response_id,
                    ecu.isotp_extended_address
                        .as_ref()
                        .map(|address| address.response),
                ))
                || !cd_protocol::isotp::physical_ids_valid(
                    ecu.request_id,
                    ecu.response_id,
                    ecu.can_29bit,
                )
                || (ecu.can_29bit && ecu.bus == Bus::MsCan)
            {
                return Err(invalid("invalid or duplicate overlay ECU address or ID"));
            }
            let mut dids = HashSet::new();
            for did in &ecu.dids {
                if !dids.insert(did.did)
                    || !nonempty(&[&did.description, &did.source])
                    || did.hints.is_empty()
                    || did.hints.iter().any(|hint| hint.trim().is_empty())
                    || did.fields.is_empty()
                    || did
                        .fields
                        .iter()
                        .any(|f| !f.is_valid() || !nonempty(&[&f.label, &f.unit]))
                    || (overlay.simulator_only && did.verified)
                    || did.simulation.as_ref().is_some_and(|simulation| {
                        !overlay.simulator_only || !simulation.matches(&did.fields)
                    })
                {
                    return Err(invalid("invalid or duplicate overlay DID"));
                }
            }
        }
        let mut recipes = HashSet::new();
        for recipe in &overlay.recipes {
            if !valid_id(&recipe.id)
                || !recipes.insert(&recipe.id)
                || !nonempty(&[&recipe.description])
                || recipe.watches.is_empty()
            {
                return Err(invalid("invalid or duplicate recipe"));
            }
            for watch in &recipe.watches {
                let ecu = overlay
                    .ecu(&watch.ecu)
                    .ok_or_else(|| invalid("unknown recipe ECU"))?;
                let fields = match watch.signal {
                    Signal::Did { id } => ecu.did(id).map(|did| did.fields.as_slice()),
                    Signal::Pid { id } if ecu.bus == Bus::HsCan && !ecu.addressed_dids_only() => {
                        generic().pid(id).map(|pid| pid.fields.as_slice())
                    }
                    _ => None,
                };
                if fields.and_then(|fields| fields.get(watch.field)).is_none()
                    || watch.expected.iter().any(|value| !value.is_finite())
                    || watch.expected[0] > watch.expected[1]
                    || !nonempty(&[&watch.interpretation])
                {
                    return Err(invalid("invalid recipe signal, range, or interpretation"));
                }
            }
        }
        let mut coding = HashSet::new();
        let mut targets = HashSet::new();
        for procedure in &overlay.coding {
            if !valid_id(&procedure.id)
                || !coding.insert(&procedure.id)
                || !targets.insert((&procedure.ecu, procedure.did))
                || !overlay
                    .ecu(&procedure.ecu)
                    .is_some_and(|ecu| !ecu.addressed_dids_only())
                || !procedure.is_valid()
                || (procedure.verified && (!overlay.verified || overlay.simulator_only))
            {
                return Err(invalid("invalid or duplicate coding procedure or target"));
            }
        }
        Ok(overlay)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    pub fn ecu(&self, id: &str) -> Option<&Ecu> {
        self.ecus.iter().find(|ecu| ecu.id == id)
    }

    pub fn recipe(&self, id: &str) -> Option<&Recipe> {
        self.recipes.iter().find(|recipe| recipe.id == id)
    }
}

impl Ecu {
    fn addressed_dids_only(&self) -> bool {
        self.can_29bit || self.isotp_extended_address.is_some()
    }

    pub fn did(&self, id: u16) -> Option<&Did> {
        self.dids.iter().find(|did| did.did == id)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn nonempty(values: &[&str]) -> bool {
    values.iter().all(|value| !value.trim().is_empty())
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

const BUNDLED: &[&str] = include!(concat!(env!("OUT_DIR"), "/bundled_overlays.rs"));

pub fn bundled() -> &'static [Overlay] {
    static OVERLAYS: OnceLock<Vec<Overlay>> = OnceLock::new();
    OVERLAYS.get_or_init(|| {
        BUNDLED
            .iter()
            .map(|json| Overlay::parse(json).expect("embedded overlay schema"))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_physical_address_width_and_extended_address_bytes() {
        let fixture = include_str!("../../cd-diag/tests/addressing-overlay.json");
        let parsed = Overlay::parse(fixture).unwrap();
        assert!(parsed.ecu("can29").unwrap().can_29bit);
        let ext = parsed
            .ecu("isotp")
            .unwrap()
            .isotp_extended_address
            .as_ref()
            .unwrap();
        assert_eq!((ext.request, ext.response), (7, 0xf1));
        let json: serde_json::Value = serde_json::from_str(fixture).unwrap();
        for (idx, key, value) in [
            (0, "can_29bit", false.into()),
            (0, "response_id", 0x2000_0000u32.into()),
            (0, "request_id", 0x18db_33f1u32.into()),
            (0, "bus", "ms-can".into()),
            (1, "request_id", 0x7df.into()),
            (1, "response_id", 0x6f1.into()),
            (
                1,
                "isotp_extended_address",
                serde_json::json!({"request": 256, "response": 241}),
            ),
            (
                1,
                "isotp_extended_address",
                serde_json::json!({"request": 7}),
            ),
        ] {
            let mut invalid = json.clone();
            invalid["ecus"][idx][key] = value;
            assert!(Overlay::parse(&invalid.to_string()).is_err(), "{key}");
        }
        let mut shared = json;
        let mut second = shared["ecus"][1].clone();
        second["id"] = "another".into();
        shared["ecus"].as_array_mut().unwrap().push(second);
        assert!(Overlay::parse(&shared.to_string()).is_err());
        shared["ecus"][3]["isotp_extended_address"] =
            serde_json::json!({"request": 8, "response": 242});
        assert!(Overlay::parse(&shared.to_string()).is_ok());
    }

    #[test]
    fn every_overlay_file_parses_and_is_bundled_under_a_unique_key() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("overlays");
        let (mut ids, mut keys) = (HashSet::new(), HashSet::new());
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "json") {
                let overlay =
                    Overlay::load(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
                assert_eq!(
                    path.file_stem().unwrap().to_str(),
                    Some(overlay.id.as_str())
                );
                assert!(overlay.simulator_only && !overlay.verified);
                assert!(overlay
                    .ecus
                    .iter()
                    .flat_map(|ecu| &ecu.dids)
                    .all(|did| !did.verified));
                assert!(bundled().iter().any(|item| item.id == overlay.id));
                assert!(ids.insert(overlay.id));
                assert!(keys.insert(overlay.vehicle));
            }
        }
        assert_eq!(ids.len(), bundled().len());
    }

    #[test]
    fn rejects_simulation_data_that_does_not_decode_to_its_values() {
        let json = include_str!("../overlays/lexus-nx-2024.json");
        assert!(Overlay::parse(json).is_ok());
        for (from, to) in [
            ("\"values\": [50.0]", "\"values\": [51.0]"),
            ("\"values\": [50.0]", "\"values\": []"),
            ("\"response\": \"00005a\"", "\"response\": \"00005\""),
            ("\"response\": \"00005a\"", "\"response\": \"00\""),
            ("\"simulator_only\": true", "\"simulator_only\": false"),
        ] {
            assert!(json.contains(from), "{from}");
            assert!(Overlay::parse(&json.replacen(from, to, 1)).is_err(), "{to}");
        }
    }

    #[test]
    fn rejects_unknown_recipe_dids_and_verified_simulator_metadata() {
        let json = include_str!("../overlays/lexus-lx570-2013.json");
        assert!(
            Overlay::parse(&json.replacen("\"verified\": false", "\"verified\": true", 1)).is_err()
        );
        let mut parsed: serde_json::Value =
            serde_json::from_str(include_str!("../overlays/toyota-land-cruiser-2013.json"))
                .unwrap();
        parsed["recipes"][0]["watches"][0]["signal"]["id"] = 0.into();
        assert!(Overlay::parse(&parsed.to_string()).is_err());
    }
}
