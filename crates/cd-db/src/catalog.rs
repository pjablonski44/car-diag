use serde::Deserialize;
use std::{collections::HashMap, fs, io, path::Path};

const LAST_YEAR: u16 = 2025;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: u32,
    pub make: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub model: String,
    pub generation: String,
    pub years: Years,
    pub markets: Vec<Market>,
    pub fuel: Fuel,
    pub obd2_from: Option<u16>,
    pub source: Vec<Source>,
    pub engines: Vec<Engine>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    pub code: Option<String>,
    pub displacement_l: Option<f64>,
    pub fuel: Fuel,
    pub power_kw: Option<f64>,
    pub years: Years,
    pub source: Vec<Source>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Years {
    pub start: u16,
    pub end: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Market {
    Eu,
    Us,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Fuel {
    Petrol,
    PetrolHybrid,
    PetrolPlugInHybrid,
    Diesel,
    DieselHybrid,
    DieselPlugInHybrid,
    FlexFuel,
    Cng,
    Electric,
    HydrogenFuelCell,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub url: String,
    pub note: String,
}

impl Fuel {
    pub fn is_emissions_obd2_applicable(self) -> bool {
        !matches!(self, Self::Electric | Self::HydrogenFuelCell)
    }

    fn inventory_start(self, market: Market) -> u16 {
        let diesel = matches!(
            self,
            Self::Diesel | Self::DieselHybrid | Self::DieselPlugInHybrid
        );
        match (market, diesel) {
            (Market::Us, false) => 1996,
            (Market::Us, true) => 1997,
            (Market::Eu, false) => 2001,
            (Market::Eu, true) => 2004,
        }
    }
}

impl Catalog {
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::parse(&fs::read_to_string(path)?)
    }

    pub fn parse(json: &str) -> io::Result<Self> {
        let catalog: Self = serde_json::from_str(json)?;
        if catalog.version != 1 || catalog.make.trim().is_empty() || catalog.entries.is_empty() {
            return Err(invalid("invalid catalog version, make or empty entries"));
        }

        let mut ranges = HashMap::<_, Vec<Years>>::new();
        for (index, entry) in catalog.entries.iter().enumerate() {
            let error = |reason| invalid(format!("catalog entry {}: {reason}", index + 1));
            let model = normalized(&entry.model);
            let generation = normalized(&entry.generation);
            let years = entry.years;
            if model.is_empty() || generation.is_empty() || entry.markets.is_empty() {
                return Err(error("model, generation and markets must not be empty"));
            }
            if years.start > years.end || years.end > LAST_YEAR {
                return Err(error("invalid year range or end after 2025"));
            }
            if !valid_sources(&entry.source) {
                return Err(error(
                    "at least one HTTP(S) source with a nonempty note is required",
                ));
            }
            entry.validate_engines().map_err(error)?;
            for &market in &entry.markets {
                let lower = entry.fuel.inventory_start(market);
                if years.start < lower {
                    return Err(error("year range starts before the market and fuel cutoff"));
                }
                if entry.obd2_from.is_some_and(|year| {
                    !entry.fuel.is_emissions_obd2_applicable()
                        || year <= lower
                        || year > years.start
                }) {
                    return Err(error("invalid later emissions OBD-II phase-in year"));
                }
                let existing = ranges
                    .entry((model.clone(), generation.clone(), market, entry.fuel))
                    .or_default();
                if existing
                    .iter()
                    .any(|y| y.start <= years.end && years.start <= y.end)
                {
                    return Err(error("duplicate market or overlapping year range"));
                }
                existing.push(years);
            }
        }
        Ok(catalog)
    }
}

impl Entry {
    fn validate_engines(&self) -> Result<(), &'static str> {
        let engines = &self.engines;
        if engines.is_empty() {
            return Err("engine list must not be empty");
        }
        for (index, engine) in engines.iter().enumerate() {
            let code = engine.code.as_deref().map(normalized);
            if code.as_ref().is_some_and(String::is_empty) {
                return Err("engine code must not be empty");
            }
            if engine
                .power_kw
                .is_some_and(|kw| !kw.is_finite() || kw <= 0.0)
            {
                return Err("engine power must be finite and positive");
            }
            if engine.fuel != self.fuel {
                return Err("engine fuel must match the catalog entry");
            }
            if engine.fuel.is_emissions_obd2_applicable() {
                if !engine.displacement_l.is_some_and(|litres| litres > 0.0) {
                    return Err("combustion engines require positive displacement");
                }
            } else if engine.displacement_l.is_some()
                || (code.is_none() && engine.power_kw.is_none())
            {
                return Err(
                    "non-combustion powertrains require a code or power, without displacement",
                );
            }
            if engine.years.start > engine.years.end
                || engine.years.start < self.years.start
                || engine.years.end > self.years.end
            {
                return Err("engine years must be within the catalog entry");
            }
            if !valid_sources(&engine.source) {
                return Err("engine requires an HTTP(S) source with a nonempty note");
            }
            if engines[..index].iter().any(|other| {
                other.code.as_deref().map(normalized) == code
                    && other.displacement_l == engine.displacement_l
                    && other.power_kw == engine.power_kw
                    && other.years.start <= engine.years.end
                    && engine.years.start <= other.years.end
            }) {
                return Err("duplicate engine or overlapping engine year range");
            }
        }
        if !(self.years.start..=self.years.end).all(|year| {
            engines
                .iter()
                .any(|engine| (engine.years.start..=engine.years.end).contains(&year))
        }) {
            return Err("engine list must cover every entry year");
        }
        Ok(())
    }
}

fn normalized(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn valid_sources(sources: &[Source]) -> bool {
    !sources.is_empty()
        && sources
            .iter()
            .all(|s| public_url(&s.url) && !s.note.trim().is_empty())
}

fn public_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .is_some_and(|rest| {
            let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
            host.split_once('.')
                .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
                && !host.contains('@')
                && !rest.to_ascii_lowercase().contains("http://")
                && !rest.to_ascii_lowercase().contains("https://")
                && !rest.chars().any(char::is_whitespace)
        })
}

fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn example() -> Value {
        json!({
            "version": 1, "make": "Example",
            "entries": [{
                "model": "Model One", "generation": "First",
                "years": {"start": 2004, "end": 2007},
                "markets": ["eu"], "fuel": "petrol-hybrid",
                "engines": [example_engine()],
                "source": [{"url": "https://example.com/model", "note": "Market and model years"}]
            }]
        })
    }

    fn parse(value: &Value) -> io::Result<Catalog> {
        Catalog::parse(&value.to_string())
    }

    #[test]
    fn catalog_codes_exclude_descriptive_labels() {
        let label_like = |code: &str| {
            code.split_whitespace().any(|word| {
                matches!(
                    word.to_ascii_uppercase().as_str(),
                    "AKI" | "RON" | "PZEV" | "AWD" | "RWD" | "DOHC" | "SOHC"
                ) || word.chars().all(|c| c.is_ascii_alphabetic())
                    && word.bytes().filter(u8::is_ascii_lowercase).count() >= 2
                    || word.trim_end_matches('L').split_once('.').is_some_and(
                        |(whole, fraction)| {
                            whole.len() == 1
                                && fraction.len() == 1
                                && whole
                                    .bytes()
                                    .chain(fraction.bytes())
                                    .all(|c| c.is_ascii_digit())
                        },
                    )
            })
        };
        for label in [
            "Turbo",
            "PowerTech",
            "Enyaq 85x AWD",
            "EJ25 DOHC",
            "93 AKI",
            "98 RON",
            "5.7L",
        ] {
            assert!(label_like(label), "{label}");
        }
        for code in [
            "ALH",
            "K9K E6",
            "112 945",
            "642.980",
            "DV5RCd",
            "204D4",
            "3D3(front);3D7(rear)",
        ] {
            assert!(!label_like(code), "{code}");
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog");
        for file in fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let catalog =
                Catalog::load(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            for entry in catalog.entries {
                for engine in entry.engines {
                    if let Some(code) = engine.code {
                        assert!(
                            !label_like(&code),
                            "{} {}: {code}",
                            catalog.make,
                            entry.model
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn accepts_engines_with_distinct_power_variants_and_adjacent_ranges() {
        assert_eq!(parse(&example()).unwrap().entries[0].engines.len(), 1);
        let mut catalog = example();
        let mut engine = example_engine();
        engine["years"]["end"] = json!(2006);
        let mut higher_power = engine.clone();
        higher_power["power_kw"] = json!(110);
        let mut non_overlapping = engine.clone();
        non_overlapping["years"] = json!({"start": 2007, "end": 2007});
        catalog["entries"][0]["engines"] = json!([non_overlapping, higher_power, engine]);
        let parsed = parse(&catalog).unwrap();
        assert_eq!(parsed.entries[0].engines.len(), 3);

        catalog["entries"][0]["fuel"] = json!("electric");
        let mut motor = example_engine();
        motor["fuel"] = json!("electric");
        motor["power_kw"] = json!(73.5);
        motor.as_object_mut().unwrap().remove("displacement_l");
        catalog["entries"][0]["engines"] = json!([motor]);
        let parsed = parse(&catalog).unwrap();
        assert_eq!(parsed.entries[0].engines[0].power_kw, Some(73.5));
    }

    #[test]
    fn requires_a_nonempty_engine_list_for_each_entry() {
        let mut catalog = example();
        let mut second = catalog["entries"][0].clone();
        second["model"] = json!("Model Two");
        second.as_object_mut().unwrap().remove("engines");
        catalog["entries"].as_array_mut().unwrap().push(second);
        assert!(parse(&catalog)
            .unwrap_err()
            .to_string()
            .contains("missing field `engines`"));

        catalog["entries"][1]["engines"] = Value::Null;
        assert!(parse(&catalog).is_err());

        catalog["entries"][1]["engines"] = json!([]);
        assert_eq!(
            parse(&catalog).unwrap_err().to_string(),
            "catalog entry 2: engine list must not be empty"
        );
    }

    #[test]
    fn rejects_engine_coverage_gaps_at_both_ends_and_between_ranges() {
        for ranges in [
            &[(2005, 2007)][..],
            &[(2004, 2006)],
            &[(2004, 2004), (2006, 2007)],
        ] {
            let mut catalog = example();
            let engines: Vec<_> = ranges
                .iter()
                .map(|&(start, end)| {
                    let mut engine = example_engine();
                    engine["years"] = json!({"start": start, "end": end});
                    engine
                })
                .collect();
            catalog["entries"][0]["engines"] = json!(engines);
            assert_eq!(
                parse(&catalog).unwrap_err().to_string(),
                "catalog entry 1: engine list must cover every entry year",
                "{ranges:?}"
            );
        }
    }

    fn example_engine() -> Value {
        json!({
            "code": "EX 1", "displacement_l": 1.8, "fuel": "petrol-hybrid",
            "power_kw": 100, "years": {"start": 2004, "end": 2007},
            "source": [{"url": "https://example.com/engine", "note": "Engine and model years"}]
        })
    }

    #[test]
    fn rejects_invalid_engine_fields_and_duplicate_ranges() {
        let mut catalog = example();
        let engine = example_engine();
        catalog["entries"][0]["engines"] = json!([]);
        assert!(parse(&catalog).is_err());
        for (field, value) in [
            ("unknown", json!(true)),
            ("code", json!(" ")),
            ("power_kw", json!(0)),
            ("power_kw", json!(-0.5)),
            ("displacement_l", json!(0)),
            ("displacement_l", Value::Null),
            ("fuel", json!("diesel")),
            ("years", json!({"start": 2003, "end": 2006})),
            ("years", json!({"start": 2004, "end": 2008})),
            ("years", json!({"start": 2006, "end": 2005})),
            ("source", json!([])),
            (
                "source",
                json!([{"url": "file:///engine", "note": "Engine"}]),
            ),
            (
                "source",
                json!([{"url": "https://example.com", "note": " "}]),
            ),
        ] {
            let mut invalid_engine = engine.clone();
            invalid_engine[field] = value;
            catalog["entries"][0]["engines"] = json!([invalid_engine]);
            assert!(parse(&catalog).is_err(), "{field}");
        }
        let mut duplicate = engine.clone();
        duplicate["code"] = json!("ex  1");
        duplicate["years"] = json!({"start": 2006, "end": 2007});
        catalog["entries"][0]["engines"] = json!([engine, duplicate]);
        assert!(parse(&catalog).is_err());
    }

    #[test]
    fn rejects_unknown_fields_at_every_level() {
        for path in ["", "/entries/0", "/entries/0/years", "/entries/0/source/0"] {
            let mut catalog = example();
            catalog.pointer_mut(path).unwrap()["unexpected"] = json!("unsupported");
            assert!(parse(&catalog).is_err(), "{path}");
        }
    }

    #[test]
    fn rejects_invalid_metadata_and_sources() {
        for (path, bad) in [
            ("/version", json!(2)),
            ("/make", json!("  ")),
            ("/entries", json!([])),
            ("/entries/0/model", json!("")),
            ("/entries/0/generation", json!("\t")),
            ("/entries/0/markets", json!([])),
            ("/entries/0/markets/0", json!("uk")),
            ("/entries/0/fuel", json!("unknown")),
            ("/entries/0/source", json!([])),
            ("/entries/0/source/0/url", json!("https:///no-host")),
            ("/entries/0/source/0/url", json!("file:///path")),
            (
                "/entries/0/source/0/url",
                json!("https://www.cars.com/research/honda-https://en.wikipedia.org/wiki/Honda_S2000/"),
            ),
            ("/entries/0/source/0/note", json!(" ")),
        ] {
            let mut catalog = example();
            *catalog.pointer_mut(path).unwrap() = bad;
            assert!(parse(&catalog).is_err(), "{path}");
        }
    }

    #[test]
    fn validates_market_and_fuel_cutoffs_and_upper_bound() {
        for (market, fuel, first_year) in [
            ("us", "petrol", 1996),
            ("us", "diesel", 1997),
            ("eu", "petrol-plug-in-hybrid", 2001),
            ("eu", "diesel-hybrid", 2004),
            ("eu", "diesel-plug-in-hybrid", 2004),
            ("eu", "electric", 2001),
            ("us", "hydrogen-fuel-cell", 1996),
        ] {
            let mut catalog = example();
            let entry = &mut catalog["entries"][0];
            entry["fuel"] = json!(fuel);
            entry["markets"] = json!([market]);
            entry["years"] = json!({"start": first_year, "end": 2025});
            entry["engines"][0]["years"] = entry["years"].clone();
            entry["engines"][0]["fuel"] = json!(fuel);
            if matches!(fuel, "electric" | "hydrogen-fuel-cell") {
                entry["engines"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("displacement_l");
            }
            assert!(parse(&catalog).is_ok(), "{market} {fuel}");
            catalog["entries"][0]["years"]["start"] = json!(first_year - 1);
            catalog["entries"][0]["engines"][0]["years"]["start"] = json!(first_year - 1);
            assert!(parse(&catalog).is_err(), "{market} {fuel}");
        }
        let mut catalog = example();
        let years = &mut catalog["entries"][0]["years"];
        years["end"] = json!(2026);
        assert!(parse(&catalog).is_err());
        catalog["entries"][0]["years"]["end"] = json!(2003);
        assert!(parse(&catalog).is_err());
        catalog["entries"][0]["years"] = json!({"start": 2000, "end": 2025});
        catalog["entries"][0]["engines"][0]["years"] = catalog["entries"][0]["years"].clone();
        catalog["entries"][0]["markets"] = json!(["us", "eu"]);
        assert!(parse(&catalog).is_err());
    }

    #[test]
    fn later_phase_in_must_apply_to_the_entry() {
        let mut catalog = example();
        catalog["entries"][0]["obd2_from"] = json!(2003);
        assert!(parse(&catalog).is_ok());
        catalog["entries"][0]["obd2_from"] = json!(2005);
        assert!(parse(&catalog).is_err());
        catalog["entries"][0]["obd2_from"] = json!(2003);
        catalog["entries"][0]["fuel"] = json!("electric");
        catalog["entries"][0]["engines"][0]["fuel"] = json!("electric");
        catalog["entries"][0]["engines"][0]
            .as_object_mut()
            .unwrap()
            .remove("displacement_l");
        assert!(parse(&catalog).is_err());
        catalog["entries"][0]["obd2_from"] = Value::Null;
        let parsed = parse(&catalog).unwrap();
        assert!(!parsed.entries[0].fuel.is_emissions_obd2_applicable());
    }

    #[test]
    fn rejects_duplicates_and_inclusive_overlaps_with_normalized_names() {
        let mut catalog = example();
        let mut second = catalog["entries"][0].clone();
        catalog["entries"]
            .as_array_mut()
            .unwrap()
            .push(second.clone());
        assert!(parse(&catalog).is_err());

        second["model"] = json!(" MODEL   ONE ");
        second["generation"] = json!(" FIRST ");
        second["years"] = json!({"start": 2007, "end": 2010});
        second["engines"][0]["years"] = second["years"].clone();
        catalog["entries"][1] = second;
        assert!(parse(&catalog).is_err());
        catalog["entries"][1]["years"]["start"] = json!(2008);
        catalog["entries"][1]["engines"][0]["years"]["start"] = json!(2008);
        assert!(parse(&catalog).is_ok());

        catalog["entries"][1]["years"]["start"] = json!(2007);
        catalog["entries"][1]["engines"][0]["years"]["start"] = json!(2007);
        catalog["entries"][1]["markets"] = json!(["us"]);
        assert!(parse(&catalog).is_ok());
        catalog["entries"][1]["markets"] = json!(["us", "eu"]);
        assert!(parse(&catalog).is_err());
        catalog["entries"][1]["fuel"] = json!("petrol");
        catalog["entries"][1]["engines"][0]["fuel"] = json!("petrol");
        assert!(parse(&catalog).is_ok());

        catalog["entries"][0]["markets"] = json!(["eu", "eu"]);
        assert!(parse(&catalog).is_err());
    }
}
