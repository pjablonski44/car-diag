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
    pub engines: Option<Vec<Engine>>,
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
        let Some(engines) = &self.engines else {
            return Ok(());
        };
        if engines.is_empty() {
            return Err("engine list must not be empty when present");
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
                "source": [{"url": "https://example.com/model", "note": "Market and model years"}]
            }]
        })
    }

    fn parse(value: &Value) -> io::Result<Catalog> {
        Catalog::parse(&value.to_string())
    }

    #[test]
    fn loads_toyota_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/toyota.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Toyota");
        for market in [Market::Eu, Market::Us] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "Corolla Cross"
                    && entry.markets.contains(&market)
                    && entry.fuel == Fuel::PetrolHybrid
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn loads_ford_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Ford");
        for (market, model) in [(Market::Eu, "Puma Gen-E"), (Market::Us, "F-150 Lightning")] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == Fuel::Electric
                    && !entry.fuel.is_emissions_obd2_applicable()
                    && entry.years.end == 2025
            }));
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Ranger"
                && entry.markets.contains(&Market::Us)
                && entry.fuel == Fuel::FlexFuel
                && entry.years.start == 1999
                && entry.years.end == 2003
        }));
    }

    #[test]
    fn chevrolet_catalog_covers_early_eu_sedans_and_nubira_wagons() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/chevrolet.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, generation, fuel, first, last) in [
            ("Aveo", "T200/T250", Fuel::Petrol, 2006, 2007),
            ("Cruze", "1. Generation", Fuel::Petrol, 2009, 2010),
            ("Cruze", "1. Generation", Fuel::Diesel, 2009, 2010),
            ("Nubira", "1. Generation", Fuel::Petrol, 2007, 2010),
            ("Nubira", "1. Generation", Fuel::Diesel, 2007, 2010),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets.contains(&Market::Eu)
                        && entry.fuel == fuel
                        && entry.years.start <= first
                        && entry.years.end >= last
                }),
                "{model} {fuel:?}: missing EU coverage for {first}–{last}"
            );
        }
    }

    #[test]
    fn loads_chevrolet_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/chevrolet.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Chevrolet");
        for (market, model, fuel) in [
            (Market::Eu, "Corvette", Fuel::PetrolHybrid),
            (Market::Us, "Equinox EV", Fuel::Electric),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn loads_volkswagen_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/volkswagen.json");
        let catalog = Catalog::load(path).unwrap();
        for (market, model, fuel) in [
            (Market::Eu, "Tayron", Fuel::PetrolPlugInHybrid),
            (Market::Us, "ID. Buzz", Fuel::Electric),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
        assert_eq!(catalog.make, "Volkswagen");
    }

    #[test]
    fn volkswagen_catalog_covers_2020_us_jetta_gli() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/volkswagen.json");
        let catalog = Catalog::load(path).unwrap();
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Jetta GLI"
                && entry.generation == "Mk7"
                && entry.markets.contains(&Market::Us)
                && entry.fuel == Fuel::Petrol
                && (entry.years.start..=entry.years.end).contains(&2020)
        }));
    }

    #[test]
    fn volkswagen_catalog_covers_eu_golf_plus_and_sportsvan() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/volkswagen.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, first, last) in [("Golf Plus", 2005, 2014), ("Golf Sportsvan", 2014, 2020)] {
            for fuel in [Fuel::Petrol, Fuel::Diesel] {
                assert!(catalog.entries.iter().any(|entry| {
                    entry.model == model
                        && entry.markets.contains(&Market::Eu)
                        && entry.fuel == fuel
                        && entry.years.start <= first
                        && entry.years.end >= last
                }));
            }
        }
    }

    #[test]
    fn volkswagen_catalog_uses_period_eu_cc_names() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/volkswagen.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, first, last) in [("Passat CC", 2008, 2011), ("CC", 2012, 2016)] {
            for fuel in [Fuel::Petrol, Fuel::Diesel] {
                let ranges: Vec<_> = catalog
                    .entries
                    .iter()
                    .filter(|entry| {
                        entry.model == model
                            && entry.markets.contains(&Market::Eu)
                            && entry.fuel == fuel
                    })
                    .map(|entry| (entry.years.start, entry.years.end))
                    .collect();
                assert_eq!(ranges, [(first, last)]);
            }
        }
    }

    #[test]
    fn honda_catalog_covers_1997_us_prelude() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/honda.json");
        let catalog = Catalog::load(path).unwrap();
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Prelude"
                && entry.generation == "Fifth generation"
                && entry.markets.contains(&Market::Us)
                && entry.fuel == Fuel::Petrol
                && entry.years.start == 1997
        }));
    }

    #[test]
    fn honda_catalog_covers_eu_civic_hybrid_and_type_r() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/honda.json");
        let catalog = Catalog::load(path).unwrap();
        for (generation, fuel, first, last) in [
            ("8. Generation", Fuel::PetrolHybrid, 2006, 2011),
            ("11. Generation", Fuel::Petrol, 2023, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "Civic"
                    && entry.generation == generation
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == fuel
                    && entry.years.start == first
                    && entry.years.end == last
            }));
        }
    }

    #[test]
    fn loads_honda_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/honda.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Honda");
        for (market, model, fuel) in [
            (Market::Eu, "CR-V", Fuel::PetrolPlugInHybrid),
            (Market::Us, "CR-V e:FCEV", Fuel::HydrogenFuelCell),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn loads_hyundai_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/hyundai.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Hyundai");
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Tucson"
                && entry.generation == "TL"
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == Fuel::DieselHybrid
                && entry.years.start == 2018
        }));
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "H350"
                && entry.generation == "1. Generation"
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == Fuel::Diesel
                && entry.years.start == 2015
        }));
        for (model, generation, year) in [
            ("i20", "2. Generation", 2014),
            ("i30", "2. Generation", 2012),
            ("i40", "1. Generation", 2011),
        ] {
            for fuel in [Fuel::Petrol, Fuel::Diesel] {
                assert!(catalog.entries.iter().any(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets.contains(&Market::Eu)
                        && entry.fuel == fuel
                        && (entry.years.start..=entry.years.end).contains(&year)
                }));
            }
        }
        for (market, model, fuel) in [
            (Market::Eu, "IONIQ 9", Fuel::Electric),
            (Market::Us, "Nexo", Fuel::HydrogenFuelCell),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn accepts_optional_engines_and_distinct_power_variants() {
        assert!(parse(&example()).unwrap().entries[0].engines.is_none());
        let mut catalog = example();
        let engine = example_engine();
        let mut higher_power = engine.clone();
        higher_power["power_kw"] = json!(110);
        let mut non_overlapping = engine.clone();
        non_overlapping["years"] = json!({"start": 2007, "end": 2007});
        catalog["entries"][0]["engines"] = json!([engine, higher_power, non_overlapping]);
        let parsed = parse(&catalog).unwrap();
        assert_eq!(parsed.entries[0].engines.as_ref().unwrap().len(), 3);

        catalog["entries"][0]["fuel"] = json!("electric");
        let mut motor = example_engine();
        motor["fuel"] = json!("electric");
        motor["power_kw"] = json!(73.5);
        motor.as_object_mut().unwrap().remove("displacement_l");
        catalog["entries"][0]["engines"] = json!([motor]);
        let parsed = parse(&catalog).unwrap();
        assert_eq!(
            parsed.entries[0].engines.as_ref().unwrap()[0].power_kw,
            Some(73.5)
        );
    }

    fn example_engine() -> Value {
        json!({
            "code": "EX 1", "displacement_l": 1.8, "fuel": "petrol-hybrid",
            "power_kw": 100, "years": {"start": 2004, "end": 2006},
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
    fn loads_kia_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/kia.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Kia");
        for (model, generation, fuel, start, end) in [
            ("Ceed", "CD", Fuel::DieselHybrid, 2020, 2023),
            ("XCeed", "CD", Fuel::DieselHybrid, 2020, 2023),
            ("Sportage", "QL", Fuel::DieselHybrid, 2018, 2022),
            ("Sportage", "NQ5", Fuel::DieselHybrid, 2022, 2025),
            ("Optima", "JF", Fuel::PetrolPlugInHybrid, 2016, 2019),
            ("Ceed", "CD", Fuel::PetrolPlugInHybrid, 2020, 2024),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == fuel
                    && entry.years.start == start
                    && entry.years.end == end
            }));
        }
        for (generation, year) in [("ED", 2007), ("JD", 2012)] {
            for fuel in [Fuel::Petrol, Fuel::Diesel] {
                assert!(catalog.entries.iter().any(|entry| {
                    entry.model == "Ceed"
                        && entry.generation == generation
                        && entry.markets.contains(&Market::Eu)
                        && entry.fuel == fuel
                        && entry.years.start == year
                }));
            }
        }
        for (market, model, fuel) in [
            (Market::Eu, "EV4", Fuel::Electric),
            (Market::Us, "Carnival", Fuel::PetrolHybrid),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn loads_nissan_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/nissan.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Nissan");
        for (market, model, generation, fuel, start, end) in [
            (Market::Us, "370Z", "Z34", Fuel::Petrol, 2009, 2020),
            (
                Market::Us,
                "Pathfinder",
                "R52",
                Fuel::PetrolHybrid,
                2014,
                2015,
            ),
            (Market::Eu, "Micra", "K15", Fuel::Electric, 2025, 2025),
            (
                Market::Eu,
                "Interstar",
                "NDA/NDB/NDC",
                Fuel::Electric,
                2024,
                2025,
            ),
            (Market::Eu, "NV400", "M*", Fuel::Diesel, 2011, 2022),
            (Market::Eu, "NV200", "M20M/M20N", Fuel::Diesel, 2009, 2020),
            (Market::Eu, "NV200", "M20M/M20N", Fuel::Petrol, 2009, 2019),
            (Market::Eu, "Leaf", "ZE0", Fuel::Electric, 2012, 2018),
            (Market::Eu, "Note", "E12", Fuel::Petrol, 2013, 2017),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets.contains(&market)
                        && entry.fuel == fuel
                        && entry.years.start == start
                        && entry.years.end == end
                }),
                "missing {market:?} {model} {generation} {fuel:?} ({start}–{end})"
            );
        }
        assert!(
            !catalog.entries.iter().any(|entry| {
                entry.model == "370Z"
                    && entry.markets.contains(&Market::Us)
                    && entry.fuel == Fuel::Petrol
                    && (entry.years.start..=entry.years.end).contains(&2021)
            }),
            "unexpected US 370Z for 2021"
        );
        for (model, generation, fuel, year) in [
            ("NV200", "M20M/M20N", Fuel::Diesel, 2009),
            ("NV200", "M20M/M20N", Fuel::Petrol, 2009),
            ("NV400", "M*", Fuel::Diesel, 2011),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == fuel
                    && entry.years.start == year
            }));
        }
        for (market, model, fuel) in [
            (Market::Eu, "Qashqai", Fuel::PetrolHybrid),
            (Market::Us, "Ariya", Fuel::Electric),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn loads_bmw_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/bmw.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "BMW");
        for fuel in [Fuel::Petrol, Fuel::Diesel] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "5 Series"
                    && entry.generation == "F07/F10/F10M/F11"
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == fuel
                    && entry.years.start == 2009
            }));
        }
        for (market, model, fuel) in [
            (Market::Eu, "iX1", Fuel::Electric),
            (Market::Us, "M5", Fuel::PetrolPlugInHybrid),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn loads_mercedes_benz_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/mercedes-benz.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Mercedes-Benz");
        for (generation, year) in [("906", 2014), ("906", 2015), ("907/910", 2018)] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "Sprinter"
                    && entry.generation == generation
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == Fuel::Diesel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
        for (market, model, fuel) in [
            (Market::Eu, "GLC", Fuel::DieselPlugInHybrid),
            (Market::Us, "G 580 with EQ Technology", Fuel::Electric),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.end == 2025
            }));
        }
    }

    #[test]
    fn loads_tesla_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/tesla.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Tesla");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.fuel == Fuel::Electric));
        for (market, model, year) in [
            (Market::Eu, "Model Y", 2025),
            (Market::Us, "Cybertruck", 2024),
            (Market::Us, "Roadster", 2008),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_audi_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/audi.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Audi");
        for (market, model, fuel, year) in [
            (Market::Eu, "Q7", Fuel::DieselPlugInHybrid, 2016),
            (Market::Us, "A6 e-tron", Fuel::Electric, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_jeep_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/jeep.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Jeep");
        for (market, model, fuel, year) in [
            (Market::Eu, "Avenger", Fuel::PetrolHybrid, 2025),
            (Market::Eu, "Wrangler", Fuel::PetrolPlugInHybrid, 2021),
            (Market::Us, "Wagoneer S", Fuel::Electric, 2024),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_subaru_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/subaru.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Subaru");
        for (market, model, fuel, year) in [
            (Market::Eu, "Crosstrek", Fuel::PetrolHybrid, 2025),
            (Market::Us, "Crosstrek", Fuel::PetrolPlugInHybrid, 2022),
            (Market::Us, "Outback", Fuel::Petrol, 2004),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_skoda_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/skoda.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Škoda");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, fuel, year) in [
            ("Citigo", Fuel::Electric, 2020),
            ("Octavia", Fuel::FlexFuel, 2007),
            ("Rapid", Fuel::Diesel, 2012),
            ("Rapid", Fuel::Petrol, 2012),
            ("Superb", Fuel::PetrolPlugInHybrid, 2024),
            ("Elroq", Fuel::Electric, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_renault_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/renault.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Renault");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, fuel, year) in [
            ("Fluence", Fuel::Electric, 2011),
            ("Scénic", Fuel::DieselHybrid, 2017),
            ("R5", Fuel::Electric, 2024),
            ("R4", Fuel::Electric, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_gmc_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/gmc.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "GMC");
        for (market, model, fuel, year) in [
            (Market::Eu, "Sierra 1500", Fuel::Petrol, 2024),
            (Market::Eu, "Yukon", Fuel::Petrol, 2025),
            (Market::Us, "Hummer EV Pickup", Fuel::Electric, 2022),
            (Market::Us, "Sierra EV", Fuel::Electric, 2024),
            (Market::Us, "Savana", Fuel::Cng, 2004),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_peugeot_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/peugeot.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Peugeot");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, fuel, year) in [
            ("106", Fuel::Electric, 2003),
            ("3008", Fuel::DieselHybrid, 2012),
            ("3008", Fuel::PetrolPlugInHybrid, 2022),
            ("408", Fuel::Electric, 2025),
            ("Bipper", Fuel::Diesel, 2008),
            ("Bipper", Fuel::Petrol, 2008),
            ("Expert", Fuel::Electric, 2020),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_mazda_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/mazda.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Mazda");
        for (market, model, fuel, year) in [
            (Market::Eu, "Mazda6e", Fuel::Electric, 2025),
            (Market::Eu, "CX-60", Fuel::DieselHybrid, 2023),
            (Market::Eu, "MX-30", Fuel::PetrolPlugInHybrid, 2025),
            (Market::Us, "CX-5", Fuel::Diesel, 2019),
            (Market::Us, "CX-50", Fuel::PetrolHybrid, 2025),
            (Market::Us, "CX-90", Fuel::PetrolPlugInHybrid, 2024),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_dacia_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/dacia.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Dacia");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, fuel, year) in [
            ("Logan", Fuel::Petrol, 2004),
            ("Logan", Fuel::Petrol, 2025),
            ("Logan Express", Fuel::Diesel, 2012),
            ("Spring", Fuel::Electric, 2021),
            ("Bigster", Fuel::PetrolHybrid, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_ram_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ram.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Ram");
        for (market, model, fuel, year) in [
            (Market::Us, "1500", Fuel::FlexFuel, 2010),
            (Market::Us, "1500 Classic", Fuel::Diesel, 2019),
            (Market::Us, "ProMaster EV", Fuel::Electric, 2025),
            (Market::Eu, "1500", Fuel::FlexFuel, 2019),
            (Market::Eu, "1500 TRX", Fuel::Petrol, 2021),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_volvo_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/volvo.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Volvo");
        for (market, model, fuel, year) in [
            (Market::Eu, "V60", Fuel::DieselPlugInHybrid, 2013),
            (Market::Eu, "V60 Cross Country", Fuel::DieselHybrid, 2022),
            (Market::Eu, "ES90", Fuel::Electric, 2025),
            (Market::Us, "S80", Fuel::Petrol, 2001),
            (Market::Us, "V60", Fuel::PetrolPlugInHybrid, 2024),
            (Market::Us, "EX40", Fuel::Electric, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_lexus_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/lexus.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Lexus");
        for (market, model, fuel, year) in [
            (Market::Eu, "LBX", Fuel::PetrolHybrid, 2025),
            (Market::Eu, "UX", Fuel::Electric, 2025),
            (Market::Eu, "IS", Fuel::Diesel, 2005),
            (Market::Us, "LS", Fuel::Petrol, 1996),
            (Market::Us, "IS C", Fuel::Petrol, 2010),
            (Market::Us, "RX", Fuel::PetrolPlugInHybrid, 2024),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
        assert!(!catalog
            .entries
            .iter()
            .any(|entry| { entry.model == "LBX" && entry.markets.contains(&Market::Us) }));
    }

    #[test]
    fn loads_opel_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/opel.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Opel");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, generation, fuel, year) in [
            ("Astra", "H", Fuel::Petrol, 2004),
            ("Astra", "H", Fuel::Diesel, 2004),
            ("Movano", "B", Fuel::Diesel, 2010),
            ("Ampera", "1. Generation", Fuel::PetrolPlugInHybrid, 2012),
            ("Ampera-e", "1. Generation", Fuel::Electric, 2017),
            ("Grandland", "2. Generation", Fuel::Electric, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_citroen_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/citroen.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Citroën");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, generation, fuel, year) in [
            ("C-Elysee", "1. Generation", Fuel::Diesel, 2012),
            ("C4 X", "1. Generation", Fuel::Electric, 2023),
            ("C4 X", "1. Generation", Fuel::PetrolHybrid, 2025),
            ("DS 5", "1. Generation", Fuel::DieselHybrid, 2012),
            ("Jumpy", "3. Generation", Fuel::HydrogenFuelCell, 2021),
            ("C5 Aircross", "2. Generation", Fuel::Electric, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_fiat_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/fiat.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Fiat");
        for (market, model, generation, fuel, year) in [
            (Market::Eu, "Punto", "199", Fuel::Diesel, 2005),
            (Market::Eu, "Grande Panda", "328", Fuel::Electric, 2025),
            (Market::Eu, "Scudo", "507", Fuel::Diesel, 2022),
            (Market::Us, "500e", "312", Fuel::Electric, 2013),
            (Market::Us, "500e", "F1A", Fuel::Electric, 2024),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_seat_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/seat.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "SEAT");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, generation, fuel, year) in [
            ("Mii", "AA", Fuel::Electric, 2021),
            ("León", "5F", Fuel::Petrol, 2012),
            ("León", "5F", Fuel::Diesel, 2020),
            ("León", "KL", Fuel::PetrolPlugInHybrid, 2025),
            ("Tarraco", "KN", Fuel::PetrolPlugInHybrid, 2021),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_cupra_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/cupra.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Cupra");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for (model, fuel, year) in [
            ("Ateca", Fuel::Petrol, 2018),
            ("Leon", Fuel::PetrolPlugInHybrid, 2020),
            ("Formentor", Fuel::Diesel, 2021),
            ("Born", Fuel::Electric, 2021),
            ("Tavascan", Fuel::Electric, 2024),
            ("Terramar", Fuel::PetrolHybrid, 2025),
            ("Terramar", Fuel::PetrolPlugInHybrid, 2025),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.fuel == fuel
                    && (entry.years.start..=entry.years.end).contains(&year)
            }));
        }
    }

    #[test]
    fn loads_buick_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/buick.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Buick");
        for (model, fuel, year, displacement) in [
            ("Regal", Fuel::Petrol, 1997, 3.8),
            ("LaCrosse", Fuel::PetrolHybrid, 2018, 2.5),
            ("Enclave", Fuel::Petrol, 2025, 2.5),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets == [Market::Us]
                    && entry.fuel == fuel
                    && entry.engines.iter().flatten().any(|engine| {
                        engine.displacement_l == Some(displacement)
                            && (engine.years.start..=engine.years.end).contains(&year)
                    })
            }));
        }
    }

    #[test]
    fn loads_suzuki_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/suzuki.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Suzuki");
        for power in [106.0, 128.0, 135.0] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "e Vitara"
                    && entry.markets == [Market::Eu]
                    && entry.fuel == Fuel::Electric
                    && entry
                        .engines
                        .iter()
                        .flatten()
                        .any(|engine| engine.power_kw == Some(power) && engine.years.start == 2025)
            }));
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Swift"
                && entry.markets == [Market::Us]
                && entry.engines.iter().flatten().any(|engine| {
                    engine.displacement_l == Some(1.3)
                        && (engine.years.start..=engine.years.end).contains(&1999)
                })
        }));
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
            assert!(parse(&catalog).is_ok(), "{market} {fuel}");
            catalog["entries"][0]["years"]["start"] = json!(first_year - 1);
            assert!(parse(&catalog).is_err(), "{market} {fuel}");
        }
        let mut catalog = example();
        let years = &mut catalog["entries"][0]["years"];
        years["end"] = json!(2026);
        assert!(parse(&catalog).is_err());
        catalog["entries"][0]["years"]["end"] = json!(2003);
        assert!(parse(&catalog).is_err());
        catalog["entries"][0]["years"] = json!({"start": 2000, "end": 2025});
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
        catalog["entries"][1] = second;
        assert!(parse(&catalog).is_err());
        catalog["entries"][1]["years"]["start"] = json!(2008);
        assert!(parse(&catalog).is_ok());

        catalog["entries"][1]["years"]["start"] = json!(2007);
        catalog["entries"][1]["markets"] = json!(["us"]);
        assert!(parse(&catalog).is_ok());
        catalog["entries"][1]["markets"] = json!(["us", "eu"]);
        assert!(parse(&catalog).is_err());
        catalog["entries"][1]["fuel"] = json!("petrol");
        assert!(parse(&catalog).is_ok());

        catalog["entries"][0]["markets"] = json!(["eu", "eu"]);
        assert!(parse(&catalog).is_err());
    }
}
