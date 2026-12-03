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
    fn loads_toyota_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/toyota.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Toyota");
        let us_engines = |model, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(move |entry| {
                    entry.model == model && entry.markets == [Market::Us] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(move |engine| (engine.years.start..=engine.years.end).contains(&year))
        };
        for (model, year, outgoing, retained) in [
            ("GR Supra", 2025, 2.0, 3.0),
            ("Sienna", 2013, 2.7, 3.5),
            ("Corolla", 2011, 2.4, 1.8),
            ("4Runner", 2011, 2.7, 4.0),
        ] {
            assert!(us_engines(model, Fuel::Petrol, year - 1)
                .any(|engine| engine.displacement_l == Some(outgoing)));
            let displacements: Vec<_> = us_engines(model, Fuel::Petrol, year)
                .filter_map(|engine| engine.displacement_l)
                .collect();
            assert_eq!(displacements, [retained], "{model} {year}");
        }
        let mut bz4x: Vec<_> = us_engines("bZ4X", Fuel::Electric, 2025)
            .filter_map(|engine| engine.power_kw)
            .collect();
        bz4x.sort_by(f64::total_cmp);
        assert_eq!(bz4x, [150.0, 160.0]);
        assert_eq!(
            us_engines("Mirai", Fuel::HydrogenFuelCell, 2016)
                .filter_map(|engine| engine.power_kw)
                .collect::<Vec<_>>(),
            [113.0]
        );
        for (model, displacement, code, power) in [
            ("Corolla Cross", 1.8, "2ZR-FXE", 103.0),
            ("Corolla Cross", 2.0, "M20A-FXS", 145.0),
            ("Corolla Cross", 2.0, "M20A-FXS", 132.0),
            ("Yaris Cross", 1.5, "M15A-FXE", 85.0),
            ("Yaris Cross", 1.5, "M15A-FXE", 96.0),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == Fuel::PetrolHybrid
                    && entry.engines.iter().any(|engine| {
                        engine.displacement_l == Some(displacement)
                            && engine.code.as_deref() == Some(code)
                            && engine.power_kw == Some(power)
                            && engine.years.end == 2025
                    })
            }));
        }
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
    fn toyota_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/toyota.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }
        let powers = |model, market, fuel, year| {
            let mut ratings: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            ratings.sort_by(f64::total_cmp);
            ratings
        };
        assert_eq!(
            powers("bZ4X", Market::Eu, Fuel::Electric, 2025),
            [123.0, 150.0, 160.0, 165.0, 252.0]
        );
        assert_eq!(
            powers("Camry", Market::Eu, Fuel::PetrolHybrid, 2023),
            [160.0]
        );
        assert_eq!(
            powers("Camry", Market::Eu, Fuel::PetrolHybrid, 2024),
            [169.0]
        );
        assert_eq!(
            powers("Mirai", Market::Eu, Fuel::HydrogenFuelCell, 2020),
            [113.0]
        );
        assert_eq!(
            powers("Mirai", Market::Eu, Fuel::HydrogenFuelCell, 2021),
            [134.0]
        );
        assert_eq!(powers("RAV4 EV", Market::Us, Fuel::Electric, 1998), [50.0]);
    }

    #[test]
    fn toyota_proace_city_2020_petrol_codes_match_the_launch_specs() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/toyota.json");
        let catalog = Catalog::load(path).unwrap();
        let mut variants: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == "Proace City"
                    && entry.markets == [Market::Eu]
                    && entry.fuel == Fuel::Petrol
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2020))
            .map(|engine| (engine.code.as_deref(), engine.power_kw))
            .collect();
        variants.sort_by_key(|(code, _)| *code);
        assert_eq!(
            variants,
            [(Some("EB2ADT"), Some(81.0)), (Some("EB2ADTS"), Some(96.0))]
        );
    }

    #[test]
    fn ford_e_series_v8s_become_flex_fuel_in_2009() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        for (year, fuel, expected) in [
            (2008, Fuel::Petrol, &[168.0, 190.0, 227.0][..]),
            (2008, Fuel::FlexFuel, &[][..]),
            (2009, Fuel::Petrol, &[227.0][..]),
            (2009, Fuel::FlexFuel, &[168.0, 190.0][..]),
            (2010, Fuel::Petrol, &[227.0][..]),
            (2010, Fuel::FlexFuel, &[168.0, 190.0][..]),
        ] {
            let mut outputs: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == "E-Series" && entry.markets == [Market::Us] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            outputs.sort_by(f64::total_cmp);
            assert_eq!(outputs, expected, "{year} {fuel:?}");
        }
    }

    #[test]
    fn ford_eu_transit_diesels_overlap_in_2016() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, generation) in [
            ("Transit", "7. Generation"),
            ("Transit Custom", "1. Generation"),
        ] {
            let entry = catalog
                .entries
                .iter()
                .find(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets == [Market::Eu]
                        && entry.fuel == Fuel::Diesel
                })
                .unwrap();
            let engines = &entry.engines;
            let mut outputs: Vec<_> = engines
                .iter()
                .filter(|engine| {
                    engine.displacement_l == Some(2.2)
                        && (engine.years.start..=engine.years.end).contains(&2016)
                })
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            outputs.sort_by(f64::total_cmp);
            assert_eq!(outputs, [74.0, 92.0, 114.0], "{model}");
            assert!(engines.iter().any(|engine| {
                engine.displacement_l == Some(2.0)
                    && (engine.years.start..=engine.years.end).contains(&2016)
            }));
            assert!(engines
                .iter()
                .filter(|engine| engine.displacement_l == Some(2.2))
                .all(|engine| engine.years.end == 2016));
        }
    }

    #[test]
    fn ford_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }

        let powers = |model, market, fuel, year| {
            let mut powers: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            powers.sort_by(f64::total_cmp);
            powers
        };
        assert_eq!(
            powers("Capri", Market::Eu, Fuel::Electric, 2024),
            [210.0, 250.0]
        );
        assert_eq!(
            powers("Capri", Market::Eu, Fuel::Electric, 2025),
            [125.0, 210.0, 250.0]
        );
        assert_eq!(
            powers("E-Transit", Market::Eu, Fuel::Electric, 2025),
            [135.0, 198.0]
        );
        assert_eq!(
            powers("E-Transit", Market::Us, Fuel::Electric, 2025),
            [198.0]
        );
        assert_eq!(
            powers("C-Max Energi", Market::Eu, Fuel::PetrolPlugInHybrid, 2015),
            [136.0]
        );
        assert_eq!(
            powers("Mustang Mach-E", Market::Us, Fuel::Electric, 2024),
            [197.0, 216.0, 242.0, 272.0, 358.0]
        );
        for (generation, start) in [("I", 2005), ("II", 2018)] {
            let starts: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == "GT"
                        && entry.generation == generation
                        && entry.markets == [Market::Eu]
                })
                .map(|entry| entry.years.start)
                .collect();
            assert_eq!(starts, [start], "EU GT {generation}");
        }
    }

    #[test]
    fn ford_freestar_2005_matches_the_owner_guide() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        let mut displacements: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == "Freestar"
                    && entry.markets == [Market::Us]
                    && entry.fuel == Fuel::Petrol
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2005))
            .filter_map(|engine| engine.displacement_l)
            .collect();
        displacements.sort_by(f64::total_cmp);
        assert_eq!(displacements, [3.9, 4.2]);
    }

    #[test]
    fn ford_fiesta_vii_excludes_lpg_from_petrol_engines() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        let mut ranges: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == "Fiesta"
                    && entry.generation == "VII"
                    && entry.markets == [Market::Eu]
                    && entry.fuel == Fuel::Petrol
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| engine.displacement_l == Some(1.4))
            .map(|engine| (engine.years.start, engine.years.end))
            .collect();
        ranges.sort_unstable();
        assert_eq!(ranges, [(2008, 2012)]);
    }

    #[test]
    fn ford_escape_phev_has_the_2024_engine() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        let displacements: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == "Escape"
                    && entry.markets == [Market::Us]
                    && entry.fuel == Fuel::PetrolPlugInHybrid
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2024))
            .filter_map(|engine| engine.displacement_l)
            .collect();
        assert_eq!(displacements, [2.5]);
    }

    #[test]
    fn loads_ford_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ford.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Ford");
        let mut mach_e: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == "Mustang Mach-E"
                    && entry.markets == [Market::Us]
                    && entry.fuel == Fuel::Electric
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2025))
            .filter_map(|engine| engine.power_kw)
            .collect();
        mach_e.sort_by(f64::total_cmp);
        assert_eq!(mach_e, [197.0, 203.0, 242.0, 276.0, 358.0]);
        for displacement in [2.3, 2.7, 3.0] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "Ranger"
                    && entry.markets.contains(&Market::Us)
                    && entry.fuel == Fuel::Petrol
                    && entry.engines.iter().any(|engine| {
                        engine.displacement_l == Some(displacement) && engine.years.end == 2025
                    })
            }));
        }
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
    fn chevrolet_eu_cruze_combines_dated_evidence_for_each_variant() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/chevrolet.json");
        let catalog = Catalog::load(path).unwrap();
        for (fuel, displacement, power, code, first, last) in [
            (Fuel::Diesel, 1.7, 96.0, Some("A17DTS"), 2012, 2014),
            (Fuel::Diesel, 2.0, 120.0, Some("Z20D1"), 2011, 2014),
            (Fuel::Petrol, 1.8, 104.0, None, 2009, 2012),
        ] {
            let variants: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == "Cruze"
                        && entry.generation == "1. Generation"
                        && entry.markets == [Market::Eu]
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| {
                    engine.displacement_l == Some(displacement)
                        && (engine.power_kw.is_none() || engine.power_kw == Some(power))
                })
                .map(|engine| {
                    (
                        engine.code.as_deref(),
                        engine.power_kw,
                        engine.years.start,
                        engine.years.end,
                    )
                })
                .collect();
            assert_eq!(variants, [(code, Some(power), first, last)]);
        }
    }

    #[test]
    fn chevrolet_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/chevrolet.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }

        for (model, market, fuel, year, expected) in [
            (
                "Corvette",
                Market::Eu,
                Fuel::PetrolHybrid,
                2025,
                &[473.0][..],
            ),
            (
                "Volt",
                Market::Eu,
                Fuel::PetrolPlugInHybrid,
                2011,
                &[111.0][..],
            ),
            (
                "Monte Carlo",
                Market::Us,
                Fuel::Petrol,
                1997,
                &[119.0, 160.0][..],
            ),
            (
                "Monte Carlo",
                Market::Us,
                Fuel::Petrol,
                1998,
                &[119.0, 149.0][..],
            ),
            (
                "Silverado EV",
                Market::Us,
                Fuel::Electric,
                2024,
                &[380.0, 562.0][..],
            ),
        ] {
            let mut power: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets == [market] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            power.sort_by(f64::total_cmp);
            assert_eq!(power, expected, "{model} {year}");
        }
    }

    #[test]
    fn loads_chevrolet_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/chevrolet.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Chevrolet");
        for (model, expected) in [("Lumina", &[3.1][..]), ("Monte Carlo", &[3.4, 3.8][..])] {
            let mut displacements: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.markets == [Market::Us]
                        && entry.fuel == Fuel::Petrol
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&2000))
                .filter_map(|engine| engine.displacement_l)
                .collect();
            displacements.sort_by(f64::total_cmp);
            assert_eq!(displacements, expected, "{model} 2000");
        }
        for model in ["Avalanche", "Suburban"] {
            let engines: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.markets == [Market::Us]
                        && entry.fuel == Fuel::FlexFuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&2010))
                .filter_map(|engine| engine.displacement_l)
                .collect();
            assert_eq!(engines, [5.3], "{model} 2010");
        }
        for (model, year, ratings) in [
            ("Bolt EV", 2023, &[150.0][..]),
            ("Bolt EUV", 2023, &[150.0][..]),
            ("Silverado EV", 2025, &[380.0, 481.0, 567.0][..]),
        ] {
            let mut power: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.markets == [Market::Us]
                        && entry.fuel == Fuel::Electric
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            power.sort_by(f64::total_cmp);
            assert_eq!(power, ratings, "{model} {year}");
        }
        for (fuel, displacement) in [
            (Fuel::Petrol, 2.7),
            (Fuel::Petrol, 6.2),
            (Fuel::Diesel, 3.0),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "Silverado 1500"
                    && entry.markets.contains(&Market::Us)
                    && entry.fuel == fuel
                    && entry.engines.iter().any(|engine| {
                        engine.displacement_l == Some(displacement) && engine.years.end == 2025
                    })
            }));
        }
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
    fn volkswagen_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/volkswagen.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }

        for (model, fuel, year, expected) in [
            ("ABT e-Transporter", Fuel::Electric, 2020, &[83.0][..]),
            (
                "Caravelle",
                Fuel::Electric,
                2025,
                &[100.0, 160.0, 210.0][..],
            ),
            (
                "Transporter",
                Fuel::Electric,
                2025,
                &[85.0, 100.0, 160.0, 210.0][..],
            ),
            ("e-Golf", Fuel::Electric, 2017, &[85.0, 100.0][..]),
            ("XL1", Fuel::DieselPlugInHybrid, 2014, &[51.0][..]),
        ] {
            let mut outputs: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets == [Market::Eu] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            outputs.sort_by(f64::total_cmp);
            assert_eq!(outputs, expected, "{model} {year}");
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
        let us_engines = |model, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(move |entry| {
                    entry.model == model && entry.markets == [Market::Us] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(move |engine| (engine.years.start..=engine.years.end).contains(&year))
        };
        assert!(
            us_engines("CC", Fuel::Petrol, 2016).any(|engine| engine.displacement_l == Some(3.6))
        );
        assert_eq!(
            us_engines("CC", Fuel::Petrol, 2017)
                .filter_map(|engine| engine.displacement_l)
                .collect::<Vec<_>>(),
            [2.0]
        );
        for (model, year, ratings) in [
            ("e-Golf", 2016, &[85.0][..]),
            ("e-Golf", 2017, &[100.0][..]),
            ("ID.4", 2023, &[150.0, 220.0][..]),
            ("ID.4", 2025, &[150.0, 210.0, 250.0][..]),
            ("ID. Buzz", 2025, &[210.0, 250.0][..]),
        ] {
            let mut power: Vec<_> = us_engines(model, Fuel::Electric, year)
                .filter_map(|engine| engine.power_kw)
                .collect();
            power.sort_by(f64::total_cmp);
            assert_eq!(power, ratings, "{model} {year}");
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Jetta GLI"
                && entry.markets.contains(&Market::Us)
                && entry.engines.iter().any(|engine| {
                    engine.displacement_l == Some(2.0)
                        && (engine.years.start..=engine.years.end).contains(&2020)
                })
        }));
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
    fn honda_us_prelude_sportshift_output_increases_in_1999() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/honda.json");
        let catalog = Catalog::load(path).unwrap();
        let prelude = catalog
            .entries
            .iter()
            .find(|entry| {
                entry.model == "Prelude"
                    && entry.generation == "Fifth generation"
                    && entry.markets == [Market::Us]
                    && entry.fuel == Fuel::Petrol
            })
            .unwrap();
        for year in 1997..=2001 {
            let mut outputs: Vec<_> = prelude
                .engines
                .iter()
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            outputs.sort_by(f64::total_cmp);
            let expected = if year < 1999 {
                [142.0, 145.0]
            } else {
                [145.0, 149.0]
            };
            assert_eq!(outputs, expected, "MY{year}");
        }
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
    fn honda_eu_engine_variants_use_adac_displacement_and_output() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/honda.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, generation, fuel, displacement, expected) in [
            (
                "Civic",
                "8. Generation",
                Fuel::Petrol,
                1.3,
                &[("L13A7", 61.0, 2005, 2008), ("L13Z1", 73.0, 2009, 2011)][..],
            ),
            (
                "Civic",
                "9. Generation",
                Fuel::Petrol,
                1.3,
                &[("L13Z4", 73.0, 2012, 2017)][..],
            ),
            (
                "Civic",
                "10. Generation",
                Fuel::Petrol,
                1.0,
                &[("P10A2", 95.0, 2017, 2018), ("P10A2", 93.0, 2018, 2022)][..],
            ),
            (
                "CR-V",
                "3. Generation",
                Fuel::Diesel,
                2.2,
                &[("N22A2", 103.0, 2007, 2010), ("N22B4", 110.0, 2010, 2012)][..],
            ),
            (
                "CR-Z",
                "1. Generation",
                Fuel::PetrolHybrid,
                1.5,
                &[("LEA1", 91.0, 2010, 2012), ("LEA3", 101.0, 2013, 2013)][..],
            ),
            (
                "Jazz",
                "2. Generation",
                Fuel::Petrol,
                1.3,
                &[("L13A1", 61.0, 2002, 2004), ("L13A6", 61.0, 2004, 2008)][..],
            ),
            (
                "Jazz",
                "3. Generation",
                Fuel::Petrol,
                1.3,
                &[("L13Z2", 73.0, 2008, 2015)][..],
            ),
            (
                "Jazz",
                "5. Generation",
                Fuel::PetrolHybrid,
                1.5,
                &[("LEB8", 80.0, 2020, 2023), ("LEB8", 90.0, 2023, 2025)][..],
            ),
        ] {
            let engines = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets == [Market::Eu]
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .collect::<Vec<_>>();
            assert!(
                displacement != 1.3
                    || engines
                        .iter()
                        .all(|engine| engine.displacement_l != Some(1.4))
            );
            let mut variants = engines
                .into_iter()
                .filter(|engine| engine.displacement_l == Some(displacement))
                .map(|engine| {
                    (
                        engine.code.as_deref().unwrap(),
                        engine.power_kw.unwrap(),
                        engine.years.start,
                        engine.years.end,
                    )
                })
                .collect::<Vec<_>>();
            variants.sort_by_key(|variant| variant.2);
            assert_eq!(variants, expected, "{model} {generation}");
        }
    }

    #[test]
    fn honda_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/honda.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }
        for (model, fuel, year, power) in [
            ("Civic", Fuel::PetrolHybrid, 2003, 69.0),
            ("Civic", Fuel::PetrolHybrid, 2006, 85.0),
            ("NSX", Fuel::PetrolHybrid, 2022, 427.0),
            ("e", Fuel::Electric, 2020, 100.0),
            ("e", Fuel::Electric, 2020, 113.0),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.model == model
                        && entry.markets == [Market::Eu]
                        && entry.fuel == fuel
                        && entry.engines.iter().any(|engine| {
                            engine.power_kw == Some(power)
                                && (engine.years.start..=engine.years.end).contains(&year)
                        })
                }),
                "{model} {year} {power} kW"
            );
        }
    }

    #[test]
    fn loads_honda_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/honda.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Honda");
        for (model, fuel, year, ratings) in [
            ("EV Plus", Fuel::Electric, 1997, &[49.0][..]),
            ("FCX", Fuel::HydrogenFuelCell, 2002, &[60.0][..]),
            ("FCX Clarity", Fuel::HydrogenFuelCell, 2014, &[100.0][..]),
            ("Fit EV", Fuel::Electric, 2014, &[92.0][..]),
            ("Clarity", Fuel::Electric, 2019, &[120.0][..]),
            ("Clarity", Fuel::HydrogenFuelCell, 2021, &[130.0][..]),
            ("CR-V e:FCEV", Fuel::HydrogenFuelCell, 2025, &[130.0][..]),
            ("Prologue", Fuel::Electric, 2024, &[158.0, 215.0][..]),
            ("Prologue", Fuel::Electric, 2025, &[164.0, 224.0][..]),
        ] {
            let mut power: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets == [Market::Us] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            power.sort_by(f64::total_cmp);
            assert_eq!(power, ratings, "{model} {year}");
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Civic"
                && entry.generation == "11. Generation"
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == Fuel::Petrol
                && entry
                    .engines
                    .iter()
                    .any(|engine| engine.displacement_l == Some(2.0) && engine.years.start == 2023)
        }));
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
    fn hyundai_eu_engines_cover_documented_launches() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/hyundai.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, generation, fuel, year, expected) in [
            (
                "i20",
                "2. Generation",
                Fuel::Diesel,
                2014,
                &[(1.1, 55.0)][..],
            ),
            (
                "i20",
                "2. Generation",
                Fuel::Petrol,
                2014,
                &[(1.2, 62.0)][..],
            ),
            (
                "i20",
                "2. Generation",
                Fuel::Petrol,
                2017,
                &[(1.2, 62.0)][..],
            ),
            (
                "i20",
                "2. Generation",
                Fuel::Petrol,
                2018,
                &[(1.2, 55.0), (1.2, 62.0)][..],
            ),
            (
                "i30",
                "2. Generation",
                Fuel::Diesel,
                2012,
                &[(1.6, 94.0)][..],
            ),
            (
                "i30",
                "2. Generation",
                Fuel::Petrol,
                2012,
                &[(1.6, 99.0)][..],
            ),
            (
                "i40",
                "1. Generation",
                Fuel::Diesel,
                2011,
                &[(1.7, 85.0), (1.7, 100.0)][..],
            ),
            (
                "i40",
                "1. Generation",
                Fuel::Petrol,
                2011,
                &[(1.6, 99.0), (2.0, 130.0)][..],
            ),
            (
                "H350",
                "1. Generation",
                Fuel::Diesel,
                2015,
                &[(2.5, 110.0), (2.5, 125.0)][..],
            ),
        ] {
            let entry = catalog
                .entries
                .iter()
                .find(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets == [Market::Eu]
                        && entry.fuel == fuel
                })
                .unwrap();
            let engines = &entry.engines;
            for applicable_year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end)
                            .contains(&applicable_year)),
                    "{model} {fuel:?}: no engine for {applicable_year}"
                );
            }
            let mut variants = engines
                .iter()
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| Some((engine.displacement_l?, engine.power_kw?)))
                .collect::<Vec<_>>();
            variants.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
            assert_eq!(variants, expected, "{model} {fuel:?} {year}");
        }
    }

    #[test]
    fn hyundai_powertrain_variants_cover_every_catalog_year() {
        let catalog =
            Catalog::load(Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/hyundai.json"))
                .unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }
        for (model, fuel, year, power) in [
            ("IONIQ", Fuel::PetrolPlugInHybrid, 2022, 104.0),
            ("IONIQ 5", Fuel::Electric, 2024, 448.0),
            ("IONIQ 5", Fuel::Electric, 2025, 448.0),
            ("IONIQ 5", Fuel::Electric, 2025, 239.0),
            ("IONIQ 9", Fuel::Electric, 2025, 315.0),
            ("ix35 Fuel Cell", Fuel::HydrogenFuelCell, 2015, 100.0),
            ("Nexo", Fuel::HydrogenFuelCell, 2024, 120.0),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.model == model
                        && entry.markets == [Market::Eu]
                        && entry.fuel == fuel
                        && entry.engines.iter().any(|engine| {
                            engine.power_kw == Some(power)
                                && (engine.years.start..=engine.years.end).contains(&year)
                        })
                }),
                "{model} {year} {power} kW"
            );
        }
    }

    #[test]
    fn hyundai_eu_ioniq_uses_documented_motor_codes() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/hyundai.json");
        let catalog = Catalog::load(path).unwrap();
        for (fuel, power, code) in [
            (Fuel::Electric, 88.0, "EM10"),
            (Fuel::PetrolHybrid, 104.0, "G4LE"),
            (Fuel::PetrolPlugInHybrid, 104.0, "G4LE"),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.model == "IONIQ"
                        && entry.markets == [Market::Eu]
                        && entry.fuel == fuel
                        && entry.engines.iter().any(|engine| {
                            engine.power_kw == Some(power) && engine.code.as_deref() == Some(code)
                        })
                }),
                "{fuel:?} {power} kW {code}"
            );
        }
    }

    #[test]
    fn loads_hyundai_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/hyundai.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Hyundai");
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "i30"
                && entry.generation == "3. Generation"
                && entry.markets == [Market::Eu]
                && entry.fuel == Fuel::Petrol
                && entry.engines.iter().any(|engine| {
                    engine.displacement_l == Some(1.0)
                        && (engine.years.start..=engine.years.end).contains(&2021)
                })
        }));
        for (model, fuel, year, ratings) in [
            ("IONIQ", Fuel::Electric, 2019, &[88.0][..]),
            ("IONIQ", Fuel::Electric, 2020, &[100.0][..]),
            ("IONIQ 5", Fuel::Electric, 2023, &[125.0, 168.0, 239.0][..]),
            (
                "IONIQ 5",
                Fuel::Electric,
                2025,
                &[125.0, 168.0, 239.0, 448.0][..],
            ),
            ("IONIQ 6", Fuel::Electric, 2025, &[111.0, 168.0, 239.0][..]),
            ("Kona", Fuel::Electric, 2023, &[150.0][..]),
            ("Kona", Fuel::Electric, 2025, &[99.0, 150.0][..]),
            ("Nexo", Fuel::HydrogenFuelCell, 2025, &[120.0][..]),
            (
                "Tucson Fuel Cell",
                Fuel::HydrogenFuelCell,
                2017,
                &[100.0][..],
            ),
        ] {
            let mut power: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets == [Market::Us] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            power.sort_by(f64::total_cmp);
            assert_eq!(power, ratings, "{model} {year}");
        }
        for (displacement, start) in [(1.6, 2019), (2.0, 2018)] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "Tucson"
                    && entry.generation == "TL"
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == Fuel::DieselHybrid
                    && entry.engines.iter().any(|engine| {
                        engine.displacement_l == Some(displacement)
                            && engine.years.start == start
                            && engine.years.end == 2020
                    })
            }));
        }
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
    fn kia_engine_variants_preserve_outputs_and_sourced_years() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/kia.json");
        let catalog = Catalog::load(path).unwrap();
        for (market, model, generation, fuel, year, expected) in [
            (
                Market::Us,
                "EV6",
                "CV",
                Fuel::Electric,
                2024,
                &[125.0, 168.0, 239.0, 430.0][..],
            ),
            (
                Market::Us,
                "EV6",
                "CV",
                Fuel::Electric,
                2025,
                &[125.0, 168.0, 239.0, 448.0][..],
            ),
            (
                Market::Us,
                "EV9",
                "MV1",
                Fuel::Electric,
                2025,
                &[150.0, 160.0, 283.0][..],
            ),
            (
                Market::Us,
                "Soul EV",
                "PS derivative",
                Fuel::Electric,
                2019,
                &[81.4][..],
            ),
            (
                Market::Us,
                "K5",
                "DL3",
                Fuel::Petrol,
                2025,
                &[142.0, 216.0][..],
            ),
            (
                Market::Us,
                "Optima",
                "TF",
                Fuel::PetrolHybrid,
                2016,
                &[148.0][..],
            ),
            (
                Market::Us,
                "Sorento",
                "MQ4",
                Fuel::PetrolPlugInHybrid,
                2022,
                &[195.0][..],
            ),
            (
                Market::Eu,
                "PV5 Cargo",
                "First generation",
                Fuel::Electric,
                2025,
                &[89.0, 120.0][..],
            ),
            (
                Market::Eu,
                "Ceed",
                "CD",
                Fuel::PetrolPlugInHybrid,
                2022,
                &[104.0][..],
            ),
            (
                Market::Eu,
                "Ceed",
                "CD",
                Fuel::Diesel,
                2019,
                &[85.0, 100.0][..],
            ),
            (
                Market::Eu,
                "Ceed",
                "CD",
                Fuel::Diesel,
                2020,
                &[85.0, 100.0][..],
            ),
            (Market::Eu, "Ceed", "CD", Fuel::Diesel, 2021, &[85.0][..]),
        ] {
            let mut powers: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets == [market]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            powers.sort_by(f64::total_cmp);
            assert_eq!(powers, expected, "{market:?} {model} {year}");
        }

        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "no Kia engine for {:?} {} {} {:?} {year}",
                    entry.markets,
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        for (model, generation, fuel, year, power) in [
            ("Ceed", "ED", Fuel::Diesel, 2012, 85.0),
            ("Ceed", "ED", Fuel::Diesel, 2012, 94.0),
            ("Ceed", "ED", Fuel::Petrol, 2012, 92.0),
            ("Sportage", "QL", Fuel::Diesel, 2021, 85.0),
            ("Sportage", "QL", Fuel::Diesel, 2022, 85.0),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.markets == [Market::Eu]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                        && entry.engines.iter().any(|engine| {
                            engine.power_kw == Some(power)
                                && (engine.years.start..=engine.years.end).contains(&year)
                        })
                }),
                "{model} {generation} {year} {power} kW"
            );
        }

        for fuel in [Fuel::Diesel, Fuel::Petrol] {
            for (model, generation, year, expected) in [
                ("Ceed", "ED", 2012, true),
                ("Ceed", "ED", 2013, false),
                ("Ceed", "JD", 2013, true),
                ("ProCeed", "ED", 2013, true),
            ] {
                assert_eq!(
                    catalog.entries.iter().any(|entry| {
                        entry.markets == [Market::Eu]
                            && entry.model == model
                            && entry.generation == generation
                            && entry.fuel == fuel
                            && (entry.years.start..=entry.years.end).contains(&year)
                    }),
                    expected,
                    "{model} {generation} {fuel:?} {year}"
                );
            }
        }

        let mut sorento: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.markets == [Market::Us]
                    && entry.model == "Sorento"
                    && entry.generation == "BL"
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2007))
            .map(|engine| engine.displacement_l.unwrap())
            .collect();
        sorento.sort_by(f64::total_cmp);
        assert_eq!(sorento, [3.8]);
    }

    #[test]
    fn nissan_engine_variants_preserve_outputs_and_sourced_years() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/nissan.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "no Nissan engine for {:?} {} {} {:?} {year}",
                    entry.markets,
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let variants = |market, model, generation, fuel, year| {
            let mut rows: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets == [market]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| (engine.displacement_l, engine.power_kw))
                .collect();
            rows.sort_by(|a, b| a.partial_cmp(b).unwrap());
            rows
        };
        for (market, model, generation, year, expected) in [
            (
                Market::Us,
                "Ariya",
                "FE0",
                2025,
                &[160.0, 178.0, 250.0, 290.0][..],
            ),
            (Market::Us, "Leaf", "ZE1", 2018, &[110.0][..]),
            (Market::Us, "Leaf", "ZE1", 2025, &[110.0, 160.0][..]),
            (Market::Eu, "Micra", "K15", 2025, &[90.0, 110.0][..]),
            (
                Market::Eu,
                "Interstar",
                "NDA/NDB/NDC",
                2025,
                &[96.0, 105.0][..],
            ),
            (Market::Eu, "Leaf", "ZE0", 2018, &[80.0][..]),
        ] {
            let actual: Vec<_> = variants(market, model, generation, Fuel::Electric, year)
                .into_iter()
                .map(|(displacement, power)| {
                    assert_eq!(displacement, None);
                    power.unwrap()
                })
                .collect();
            assert_eq!(actual, expected, "{market:?} {model} {year}");
        }
        assert_eq!(
            variants(Market::Us, "200SX", "B14 coupe", Fuel::Petrol, 1996),
            [(Some(1.6), Some(86.0)), (Some(2.0), Some(104.0))]
        );
        assert_eq!(
            variants(Market::Us, "Sentra", "B14", Fuel::Petrol, 1996),
            [(Some(1.6), Some(86.0))]
        );
        assert_eq!(
            variants(Market::Us, "Versa", "C11", Fuel::Petrol, 2012),
            [(Some(1.8), Some(91.0))]
        );
        assert_eq!(
            variants(Market::Us, "Versa", "N17", Fuel::Petrol, 2012),
            [(Some(1.6), None)]
        );
        assert_eq!(
            variants(Market::Us, "Pathfinder", "R50", Fuel::Petrol, 2002),
            [(Some(3.5), None)]
        );
        assert_eq!(
            variants(Market::Us, "Pathfinder", "R52", Fuel::PetrolHybrid, 2014),
            [(Some(2.5), Some(186.0))]
        );
        assert_eq!(
            variants(Market::Us, "Pathfinder", "R52", Fuel::PetrolHybrid, 2015),
            [(Some(2.5), None)]
        );
        assert_eq!(
            variants(Market::Us, "GT-R", "R35", Fuel::Petrol, 2024),
            [(Some(3.8), Some(421.0)), (Some(3.8), Some(447.0))]
        );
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
    fn bmw_has_sourced_engines_for_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/bmw.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {} {:?} {:?}: no engine for {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }
        for (model, year, expected) in [
            ("i3", 2017, &[125.0][..]),
            ("i3", 2018, &[125.0, 135.0][..]),
            ("i3", 2021, &[125.0, 135.0][..]),
            ("i4", 2023, &[210.0, 250.0, 400.0][..]),
            ("i4", 2024, &[210.0, 250.0, 295.0, 400.0][..]),
            ("i4", 2025, &[250.0, 295.0, 400.0][..]),
            ("iX", 2023, &[385.0, 455.0][..]),
            ("iX", 2025, &[385.0, 455.0][..]),
        ] {
            let mut ratings: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.markets == [Market::Us]
                        && entry.fuel == Fuel::Electric
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            ratings.sort_by(f64::total_cmp);
            assert_eq!(ratings, expected, "{model} {year}");
        }
    }

    #[test]
    fn bmw_engine_specifications_distinguish_outputs_and_years() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/bmw.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, generation, market, fuel, displacement, year, expected) in [
            (
                "i5",
                "G60",
                Market::Us,
                Fuel::Electric,
                None,
                2024,
                &[250.0, 442.0][..],
            ),
            (
                "i5",
                "G60",
                Market::Us,
                Fuel::Electric,
                None,
                2025,
                &[250.0, 290.0, 442.0][..],
            ),
            (
                "i7",
                "G70",
                Market::Us,
                Fuel::Electric,
                None,
                2023,
                &[400.0][..],
            ),
            (
                "i7",
                "G70",
                Market::Us,
                Fuel::Electric,
                None,
                2025,
                &[335.0, 400.0, 485.0][..],
            ),
            (
                "X5",
                "G05/F95",
                Market::Us,
                Fuel::PetrolPlugInHybrid,
                Some(3.0),
                2023,
                &[290.0][..],
            ),
            (
                "X5",
                "G05/F95",
                Market::Us,
                Fuel::PetrolPlugInHybrid,
                Some(3.0),
                2024,
                &[360.0][..],
            ),
            (
                "5 Series Gran Turismo",
                "F07",
                Market::Us,
                Fuel::Petrol,
                Some(4.4),
                2010,
                &[298.0][..],
            ),
            (
                "5 Series Gran Turismo",
                "F07",
                Market::Us,
                Fuel::Petrol,
                Some(4.4),
                2016,
                &[332.0][..],
            ),
            (
                "5 Series",
                "G30/G31/F90",
                Market::Eu,
                Fuel::PetrolPlugInHybrid,
                Some(2.0),
                2019,
                &[185.0][..],
            ),
            (
                "5 Series",
                "G30/G31/F90",
                Market::Eu,
                Fuel::PetrolPlugInHybrid,
                Some(2.0),
                2021,
                &[215.0][..],
            ),
        ] {
            let mut outputs: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets == [market]
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| {
                    engine.displacement_l == displacement
                        && (engine.years.start..=engine.years.end).contains(&year)
                })
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            outputs.sort_by(f64::total_cmp);
            assert_eq!(outputs, expected, "{model} {market:?} {year}");
        }
        let z8 = catalog
            .entries
            .iter()
            .find(|entry| entry.model == "Z8" && entry.markets == [Market::Eu])
            .unwrap();
        let [engine] = z8.engines.as_slice() else {
            panic!("expected one EU Z8 engine");
        };
        assert_eq!(engine.displacement_l, Some(4.9));
        assert_eq!(engine.code.as_deref(), Some("S62B50"));
    }

    #[test]
    fn loads_bmw_catalog() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/bmw.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "BMW");
        let mut i4: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| entry.model == "i4" && entry.markets == [Market::Us])
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2022))
            .filter_map(|engine| engine.power_kw)
            .collect();
        i4.sort_by(f64::total_cmp);
        assert_eq!(i4, [250.0, 400.0]);
        for (model, generation, fuel, code, kw, start) in [
            (
                "5 Series",
                "F07/F10/F10M/F11",
                Fuel::Diesel,
                "N57D30A",
                180.0,
                2009,
            ),
            ("iX1", "U11", Fuel::Electric, "HB0002N0", 230.0, 2022),
            ("iX1", "U11", Fuel::Electric, "HB0003N0", 150.0, 2023),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets == [Market::Eu]
                    && entry.fuel == fuel
                    && entry.engines.iter().any(|engine| {
                        engine.code.as_deref() == Some(code)
                            && engine.power_kw == Some(kw)
                            && engine.years.start == start
                    })
            }));
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "M5"
                && entry.generation == "G90/G99"
                && entry.markets == [Market::Us]
                && entry.fuel == Fuel::PetrolPlugInHybrid
                && entry.engines.iter().any(|engine| {
                    engine.code.as_deref() == Some("S68B44T0")
                        && engine.displacement_l == Some(4.4)
                        && engine.years.start == 2025
                })
        }));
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
    fn mercedes_benz_us_diesel_ranges_follow_brochures_and_settlement() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/mercedes-benz.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, generation, first, last, litres) in [
            ("GL-Class", "X164", 2007, 2012, 3.0),
            ("GL-Class", "X166", 2013, 2016, 3.0),
            ("M-Class", "W164", 2007, 2011, 3.0),
            ("M-Class", "W166", 2012, 2014, 3.0),
            ("M-Class", "W166", 2015, 2015, 2.1),
            ("R-Class", "251 series", 2007, 2012, 3.0),
            ("E-Class", "212/207 series", 2011, 2013, 3.0),
            ("E-Class", "212/207 series", 2014, 2016, 2.1),
            ("S-Class", "W221", 2012, 2013, 3.0),
        ] {
            let entry = catalog
                .entries
                .iter()
                .find(|entry| {
                    entry.markets == [Market::Us]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == Fuel::Diesel
                })
                .unwrap();
            for year in first..=last {
                assert!(
                    entry.engines.iter().any(|engine| {
                        engine.displacement_l == Some(litres)
                            && (engine.years.start..=engine.years.end).contains(&year)
                    }),
                    "{model} {generation} {year}"
                );
            }
        }
    }

    #[test]
    fn mercedes_benz_us_v8_and_v12_families_are_not_merged_by_badge() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/mercedes-benz.json");
        let catalog = Catalog::load(path).unwrap();
        for (model, generation, year, expected) in [
            ("G-Class", "W463", 2015, &[("M157", 5.5), ("M273", 5.5)][..]),
            ("G-Class", "W463", 2016, &[("M157", 5.5), ("M279", 6.0)][..]),
            (
                "SL",
                "R230",
                2009,
                &[("M273", 5.5), ("M275", 5.5), ("M275", 6.0), ("M275", 6.0)][..],
            ),
            ("SLK", "R171", 2010, &[("M113", 5.4)][..]),
            ("SLK", "R172", 2012, &[("M152", 5.5)][..]),
            (
                "CL-Class",
                "C216",
                2009,
                &[("M273", 5.5), ("M275", 5.5), ("M275", 6.0)][..],
            ),
            (
                "S-Class",
                "222 series",
                2015,
                &[("M157", 5.5), ("M277", 6.0), ("M279", 6.0)][..],
            ),
        ] {
            let mut variants = Vec::new();
            for engine in catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets == [Market::Us]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == Fuel::Petrol
                })
                .flat_map(|entry| entry.engines.iter())
            {
                if let Some(displacement @ (5.4 | 5.5 | 6.0)) = engine
                    .displacement_l
                    .filter(|_| (engine.years.start..=engine.years.end).contains(&year))
                {
                    variants.push((engine.code.as_deref().unwrap_or_default(), displacement));
                }
            }
            variants.sort_by(|a, b| a.0.cmp(b.0).then(a.1.total_cmp(&b.1)));
            assert_eq!(variants, expected, "{model} {generation} {year}");
        }
    }

    #[test]
    fn mercedes_benz_rounds_1950_cc_diesels_up_to_two_litres() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/mercedes-benz.json");
        let catalog = Catalog::load(path).unwrap();
        let engines: Vec<_> = catalog
            .entries
            .iter()
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| engine.source.iter().any(|s| s.note.contains("1950 cc")))
            .collect();
        assert!(!engines.is_empty());
        assert!(engines
            .iter()
            .all(|engine| engine.displacement_l == Some(2.0)));
    }

    #[test]
    fn mercedes_benz_engine_variants_preserve_sourced_years_and_outputs() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/mercedes-benz.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "no Mercedes-Benz engine for {:?} {} {} {:?} {year}",
                    entry.markets,
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }
        for (market, model, generation, fuel, year, expected) in [
            (
                Market::Us,
                "EQB",
                "X243",
                Fuel::Electric,
                2022,
                &[168.0, 215.0][..],
            ),
            (
                Market::Us,
                "EQB",
                "X243",
                Fuel::Electric,
                2023,
                &[140.0, 168.0, 215.0][..],
            ),
            (
                Market::Us,
                "EQS SUV",
                "X296",
                Fuel::Electric,
                2023,
                &[265.0, 400.0][..],
            ),
            (
                Market::Eu,
                "eSprinter",
                "907/910",
                Fuel::Electric,
                2023,
                &[85.0][..],
            ),
            (
                Market::Eu,
                "eSprinter",
                "907/910",
                Fuel::Electric,
                2024,
                &[100.0, 150.0][..],
            ),
            (
                Market::Us,
                "GLC",
                "254 series",
                Fuel::PetrolPlugInHybrid,
                2025,
                &[233.0, 500.0][..],
            ),
        ] {
            let mut powers: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets == [market]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            powers.sort_by(f64::total_cmp);
            assert_eq!(powers, expected, "{market:?} {model} {year}");
        }
        for (model, generation, year, displacement) in [
            ("GL-Class", "X164", 2008, 4.7),
            ("C-Class", "204 series", 2010, 6.2),
        ] {
            let engines: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets == [Market::Us]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == Fuel::Petrol
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.displacement_l)
                .collect();
            assert!(engines.contains(&displacement), "{model} {year}");
            assert!(
                !engines.contains(&4.6) && !engines.contains(&6.3),
                "{model} {year}"
            );
        }
        let clk430_generations: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| entry.markets == [Market::Us] && entry.model == "CLK-Class")
            .filter(|entry| {
                entry.engines.iter().any(|engine| {
                    engine.displacement_l == Some(4.3)
                        && (engine.years.start..=engine.years.end).contains(&2003)
                })
            })
            .map(|entry| entry.generation.as_str())
            .collect();
        assert_eq!(clk430_generations, ["208 series"]);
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
    fn tesla_motor_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/tesla.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry.engines.iter().any(|engine| {
                        engine.displacement_l.is_none()
                            && (engine.years.start..=engine.years.end).contains(&year)
                    }),
                    "{:?} {} {year}",
                    entry.markets,
                    entry.model
                );
            }
        }
        for (market, model, year, expected) in [
            (Market::Us, "Roadster", 2008, &[185.0][..]),
            (Market::Us, "Roadster", 2012, &[215.0][..]),
            (Market::Us, "Cybertruck", 2024, &[447.0, 630.0][..]),
            (Market::Us, "Cybertruck", 2025, &[235.0, 447.0, 630.0][..]),
            (Market::Us, "Model S", 2022, &[500.0, 761.0][..]),
            (Market::Us, "Model X", 2021, &[386.0][..]),
            (Market::Us, "Model X", 2022, &[500.0, 761.0][..]),
            (Market::Us, "Model 3", 2020, &[147.0, 188.0, 211.0][..]),
            (Market::Us, "Model 3", 2021, &[211.0, 258.0, 336.0][..]),
            (Market::Us, "Model 3", 2024, &[192.0, 225.0, 380.0][..]),
            (Market::Us, "Model Y", 2020, &[286.0, 318.0][..]),
            (Market::Us, "Model Y", 2025, &[220.0, 286.0, 340.0][..]),
        ] {
            let mut outputs: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| entry.markets == [market] && entry.model == model)
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            outputs.sort_by(f64::total_cmp);
            outputs.dedup();
            assert_eq!(outputs, expected, "{model} {year}");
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
    fn audi_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/audi.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{:?} {} {} {:?} {year}",
                    entry.markets,
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }
        for (model, generation, year, fuel, displacement, power, code) in [
            ("A3", "8V", 2015, Fuel::Diesel, Some(2.0), 112.0, None),
            ("Q5", "8R", 2016, Fuel::Diesel, Some(3.0), 179.0, None),
            ("Q7", "4L", 2009, Fuel::Diesel, Some(3.0), 168.0, None),
            ("Q7", "4L", 2015, Fuel::Diesel, Some(3.0), 179.0, None),
            ("A6", "C6", 2009, Fuel::Petrol, Some(3.1), 190.0, None),
            ("A6", "C6", 2010, Fuel::Petrol, Some(3.2), 198.0, None),
            (
                "S4",
                "B8",
                2016,
                Fuel::Petrol,
                Some(3.0),
                248.0,
                Some("EA837"),
            ),
            (
                "S4",
                "B9",
                2018,
                Fuel::Petrol,
                Some(3.0),
                264.0,
                Some("EA839"),
            ),
            ("R8", "4S", 2023, Fuel::Petrol, Some(5.2), 419.0, None),
            ("R8", "4S", 2023, Fuel::Petrol, Some(5.2), 449.0, None),
            (
                "Q5",
                "FY",
                2024,
                Fuel::PetrolPlugInHybrid,
                Some(2.0),
                270.0,
                None,
            ),
            ("Q4 e-tron", "FZ", 2025, Fuel::Electric, None, 210.0, None),
            ("Q4 e-tron", "FZ", 2025, Fuel::Electric, None, 250.0, None),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.markets == [Market::Us]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                        && entry.engines.iter().any(|engine| {
                            engine.displacement_l == displacement
                                && engine.power_kw == Some(power)
                                && engine.code.as_deref() == code
                                && (engine.years.start..=engine.years.end).contains(&year)
                        })
                }),
                "{model} {generation} {year} {power}"
            );
        }
        assert!(!catalog.entries.iter().any(|entry| {
            entry.markets == [Market::Us]
                && entry.fuel == Fuel::Diesel
                && (entry.model == "A3" || entry.model == "Q7")
                && (entry.years.start..=entry.years.end).contains(&2016)
        }));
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
    fn jeep_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/jeep.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|e| (e.years.start..=e.years.end).contains(&year)),
                    "{:?} {} {} {:?} {year}",
                    entry.markets,
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let engines = |market, model: &str, generation: &str, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets == [market]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        for (model, generation, year, fuel, litres, code, kw) in [
            (
                "Compass",
                "MK",
                2017,
                Fuel::Petrol,
                2.4,
                "World Gas Engine",
                128.0,
            ),
            (
                "Compass",
                "MP",
                2017,
                Fuel::Petrol,
                2.4,
                "Tigershark MultiAir2",
                134.0,
            ),
            (
                "Commander",
                "XK",
                2007,
                Fuel::FlexFuel,
                4.7,
                "PowerTech",
                175.0,
            ),
            (
                "Commander",
                "XK",
                2008,
                Fuel::FlexFuel,
                4.7,
                "PowerTech dual-plug",
                227.0,
            ),
            (
                "Grand Cherokee",
                "WK",
                2008,
                Fuel::Diesel,
                3.0,
                "OM642",
                160.0,
            ),
            (
                "Grand Cherokee",
                "WK2",
                2016,
                Fuel::Diesel,
                3.0,
                "EcoDiesel",
                179.0,
            ),
            (
                "Grand Cherokee",
                "WK2",
                2018,
                Fuel::Diesel,
                3.0,
                "EcoDiesel",
                179.0,
            ),
            (
                "Grand Cherokee",
                "WK2",
                2019,
                Fuel::Diesel,
                3.0,
                "EcoDiesel",
                179.0,
            ),
            (
                "Gladiator",
                "JT",
                2021,
                Fuel::Diesel,
                3.0,
                "EcoDiesel Gen 3",
                194.0,
            ),
            (
                "Wrangler",
                "JL",
                2023,
                Fuel::Diesel,
                3.0,
                "EcoDiesel Gen 3",
                194.0,
            ),
            (
                "Grand Wagoneer",
                "WS",
                2024,
                Fuel::Petrol,
                3.0,
                "Hurricane HO",
                380.0,
            ),
            (
                "Grand Wagoneer",
                "WS",
                2025,
                Fuel::Petrol,
                3.0,
                "Hurricane HO",
                403.0,
            ),
        ] {
            assert!(
                engines(Market::Us, model, generation, fuel, year)
                    .iter()
                    .any(|e| e.displacement_l == Some(litres)
                        && if code == "OM642" {
                            e.code.as_deref() == Some(code)
                        } else {
                            e.code.is_none()
                                && e.source.iter().any(|s| {
                                    s.note
                                        .strip_prefix(code)
                                        .is_some_and(|note| note.starts_with(':'))
                                })
                        }
                        && e.power_kw == Some(kw)),
                "{model} {generation} {year} {code}"
            );
        }

        for (model, generation, year) in [
            ("Grand Cherokee", "WK", 2009),
            ("Grand Cherokee", "WK2", 2017),
            ("Grand Cherokee", "WK2", 2020),
            ("Gladiator", "JT", 2020),
            ("Gladiator", "JT", 2024),
            ("Wrangler", "JL", 2024),
        ] {
            assert!(
                engines(Market::Us, model, generation, Fuel::Diesel, year).is_empty(),
                "{model} {generation} {year}"
            );
        }
        for (model, generation, year, litres) in [
            ("Commander", "XK", 2009, 4.7),
            ("Grand Cherokee", "WK", 2009, 4.7),
            ("Cherokee", "KL", 2022, 2.4),
            ("Grand Wagoneer", "WS", 2024, 6.4),
        ] {
            assert!(
                engines(Market::Us, model, generation, Fuel::Petrol, year)
                    .iter()
                    .all(|e| e.displacement_l != Some(litres)),
                "{model} {year}"
            );
        }

        for (market, model, generation, fuel, year, expected) in [
            (
                Market::Eu,
                "Avenger",
                "1. Generation",
                Fuel::PetrolHybrid,
                2025,
                &[107.0][..],
            ),
            (
                Market::Eu,
                "Wrangler",
                "JL",
                Fuel::PetrolPlugInHybrid,
                2021,
                &[280.0][..],
            ),
            (
                Market::Us,
                "Wrangler",
                "JL",
                Fuel::PetrolPlugInHybrid,
                2025,
                &[280.0][..],
            ),
            (
                Market::Us,
                "Grand Cherokee",
                "WL",
                Fuel::PetrolPlugInHybrid,
                2025,
                &[280.0][..],
            ),
            (
                Market::Us,
                "Wagoneer S",
                "KM",
                Fuel::Electric,
                2024,
                &[447.0][..],
            ),
            (
                Market::Us,
                "Wagoneer S",
                "KM",
                Fuel::Electric,
                2025,
                &[373.0, 447.0][..],
            ),
        ] {
            let mut outputs: Vec<_> = engines(market, model, generation, fuel, year)
                .iter()
                .filter_map(|e| e.power_kw)
                .collect();
            outputs.sort_by(f64::total_cmp);
            outputs.dedup();
            assert_eq!(outputs, expected, "{model} {year}");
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
    fn subaru_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/subaru.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|e| (e.years.start..=e.years.end).contains(&year)),
                    "{:?} {} {} {:?} {year}",
                    entry.markets,
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let engines = |market, model: &str, generation: &str, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets == [market]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|e| (e.years.start..=e.years.end).contains(&year))
                .collect::<Vec<_>>()
        };

        for (model, generation, year, expected) in [
            (
                "Forester",
                "First generation",
                1998,
                &[(2.5, "EJ25 DOHC", 123.0)][..],
            ),
            (
                "Forester",
                "First generation",
                1999,
                &[(2.5, "EJ25 SOHC", 123.0)][..],
            ),
            (
                "Forester",
                "Third generation",
                2010,
                &[(2.5, "EJ25 SOHC", 127.0), (2.5, "EJ255", 167.0)][..],
            ),
            (
                "Forester",
                "Third generation",
                2011,
                &[(2.5, "FB25", 127.0), (2.5, "EJ255", 167.0)][..],
            ),
            (
                "Forester",
                "Fifth generation",
                2025,
                &[(2.5, "FB25", 136.0)][..],
            ),
            (
                "Forester",
                "Sixth generation",
                2025,
                &[(2.5, "FB25", 134.0)][..],
            ),
            (
                "Legacy",
                "Third generation",
                2003,
                &[(2.5, "EJ25 SOHC", 123.0)][..],
            ),
            (
                "Outback",
                "First generation",
                1996,
                &[(2.2, "EJ22", 101.0), (2.5, "EJ25 DOHC", 116.0)][..],
            ),
            (
                "Outback",
                "Second generation",
                2003,
                &[(2.5, "EJ25 SOHC", 123.0), (3.0, "EZ30", 158.0)][..],
            ),
            (
                "BRZ",
                "First generation",
                2017,
                &[(2.0, "FA20", 149.0), (2.0, "FA20", 153.0)][..],
            ),
        ] {
            let actual = engines(Market::Us, model, generation, Fuel::Petrol, year);
            assert_eq!(actual.len(), expected.len(), "{model} {generation} {year}");
            for (litres, code, kw) in expected {
                let family = code.split_once(' ').map_or(*code, |(family, _)| family);
                assert!(
                    actual.iter().any(|e| e.displacement_l == Some(*litres)
                        && e.code.as_deref() == Some(family)
                        && (family == *code || e.source.iter().any(|s| s.note.starts_with(code)))
                        && e.power_kw == Some(*kw)),
                    "{model} {generation} {year} {code} {kw}"
                );
            }
        }

        for (model, generation, fuel, year, displacement, output) in [
            (
                "Crosstrek",
                "First generation",
                Fuel::PetrolHybrid,
                2015,
                Some(2.0),
                119.0,
            ),
            (
                "Crosstrek",
                "Second generation",
                Fuel::PetrolPlugInHybrid,
                2022,
                Some(2.0),
                110.0,
            ),
            (
                "Forester",
                "Sixth generation",
                Fuel::PetrolHybrid,
                2025,
                Some(2.5),
                145.0,
            ),
            (
                "Solterra",
                "First generation",
                Fuel::Electric,
                2025,
                None,
                160.0,
            ),
        ] {
            let actual = engines(Market::Us, model, generation, fuel, year);
            assert_eq!(actual.len(), 1, "{model} {year}");
            assert_eq!(actual[0].displacement_l, displacement, "{model} {year}");
            assert_eq!(actual[0].power_kw, Some(output), "{model} {year}");
        }

        for (year, litres, code) in [(2018, 1.6, "FB16"), (2020, 2.0, "FB20")] {
            assert!(
                engines(Market::Eu, "Levorg", "1. Generation", Fuel::Petrol, year)
                    .iter()
                    .any(|e| e.displacement_l == Some(litres) && e.code.as_deref() == Some(code)),
                "EU Levorg {year}"
            );
        }
        for year in 2012..=2014 {
            let carryovers = engines(
                Market::Us,
                "Impreza",
                "Third generation",
                Fuel::Petrol,
                year,
            );
            assert_eq!(carryovers.len(), 2, "third-generation Impreza {year}");
            for (code, power) in [("EJ255", 198.0), ("EJ257", 227.0)] {
                assert!(
                    carryovers
                        .iter()
                        .any(|engine| engine.code.as_deref() == Some(code)
                            && engine.displacement_l == Some(2.5)
                            && engine.power_kw == Some(power)),
                    "third-generation Impreza {year} {code}"
                );
            }
            let redesigned = engines(
                Market::Us,
                "Impreza",
                "Fourth generation",
                Fuel::Petrol,
                year,
            );
            assert_eq!(redesigned.len(), 1, "fourth-generation Impreza {year}");
            assert_eq!(redesigned[0].code.as_deref(), Some("FB20"));
        }
        assert!(engines(
            Market::Us,
            "Impreza",
            "Third generation",
            Fuel::Petrol,
            2015
        )
        .is_empty());
        for (year, expected) in [
            (2008, &["EJ20"][..]),
            (2009, &["EJ20"][..]),
            (2010, &["EJ20"][..]),
            (2011, &["EJ20", "FB20"][..]),
            (2012, &["FB20"][..]),
            (2013, &["FB20"][..]),
        ] {
            let mut codes: Vec<_> = engines(Market::Eu, "Forester", "III", Fuel::Petrol, year)
                .iter()
                .filter(|engine| {
                    engine.displacement_l == Some(2.0) && engine.power_kw == Some(110.0)
                })
                .filter_map(|engine| engine.code.as_deref())
                .collect();
            codes.sort_unstable();
            assert_eq!(codes, expected, "EU Forester 2.0X {year}");
        }
        assert!(catalog
            .entries
            .iter()
            .all(|entry| { entry.markets != [Market::Us] || entry.fuel != Fuel::Diesel }));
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
    fn skoda_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/skoda.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let engines = |model: &str, generation: &str, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.generation == generation && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        let outputs = |model: &str, generation: &str, fuel, year| {
            let mut outputs: Vec<_> = engines(model, generation, fuel, year)
                .iter()
                .filter_map(|engine| engine.power_kw)
                .collect();
            outputs.sort_by(f64::total_cmp);
            outputs.dedup();
            outputs
        };

        for year in 2001..=2003 {
            let early = engines("Octavia", "1. Generation", Fuel::Petrol, year);
            for (code, power) in [("AUM", 110.0), ("AUQ", 132.0)] {
                assert!(
                    early
                        .iter()
                        .any(|engine| engine.code.as_deref() == Some(code)
                            && engine.displacement_l == Some(1.8)
                            && engine.power_kw == Some(power)),
                    "first-generation Octavia {year} {code}"
                );
            }
        }
        assert!(!outputs("Octavia", "1. Generation", Fuel::Petrol, 2006).contains(&132.0));

        for (model, generation, fuel, year, expected) in [
            ("Citigo", "1. Generation", Fuel::Electric, 2020, &[61.0][..]),
            ("Rapid", "2. Generation", Fuel::Diesel, 2012, &[77.0][..]),
            (
                "Rapid",
                "2. Generation",
                Fuel::Petrol,
                2012,
                &[55.0, 63.0, 77.0, 90.0][..],
            ),
            (
                "Octavia",
                "2. Generation",
                Fuel::FlexFuel,
                2007,
                &[75.0][..],
            ),
            (
                "Octavia",
                "4. Generation",
                Fuel::PetrolPlugInHybrid,
                2020,
                &[150.0, 180.0][..],
            ),
            (
                "Superb",
                "4. Generation",
                Fuel::PetrolPlugInHybrid,
                2024,
                &[150.0][..],
            ),
            (
                "Enyaq",
                "1. Generation",
                Fuel::Electric,
                2022,
                &[109.0, 132.0, 150.0, 195.0, 220.0][..],
            ),
            (
                "Enyaq",
                "1. Generation",
                Fuel::Electric,
                2024,
                &[132.0, 210.0, 250.0][..],
            ),
            (
                "Enyaq",
                "1. Generation",
                Fuel::Electric,
                2025,
                &[150.0, 210.0, 250.0][..],
            ),
            (
                "Elroq",
                "1. Generation",
                Fuel::Electric,
                2025,
                &[125.0, 150.0, 210.0, 250.0][..],
            ),
        ] {
            assert_eq!(
                outputs(model, generation, fuel, year),
                expected,
                "{model} {year}"
            );
        }

        for (year, code, displacement, power) in [
            (2012, "*CBZ*", 1.2, 77.0),
            (2015, "*CJZ*", 1.2, 81.0),
            (2017, "*DKR*", 1.0, 81.0),
        ] {
            assert!(
                engines("Rapid", "2. Generation", Fuel::Petrol, year)
                    .iter()
                    .any(|engine| engine.code.as_deref() == Some(code)
                        && engine.displacement_l == Some(displacement)
                        && engine.power_kw == Some(power)),
                "Rapid {year} {code}"
            );
        }
        for drive in ["Enyaq 85 RWD", "Enyaq 85x AWD"] {
            assert!(
                engines("Enyaq", "1. Generation", Fuel::Electric, 2025)
                    .iter()
                    .any(|engine| engine.code.is_none()
                        && engine.source.iter().any(|s| s.note.contains(drive))
                        && engine.displacement_l.is_none()
                        && engine.power_kw == Some(210.0)),
                "{drive}"
            );
        }
        for year in 2013..=2014 {
            let mut codes: Vec<_> = engines("Roomster", "1. Generation", Fuel::Diesel, year)
                .into_iter()
                .filter(|engine| engine.displacement_l == Some(1.6))
                .map(|engine| (engine.code.as_deref(), engine.power_kw))
                .collect();
            codes.sort_unstable_by_key(|(code, _)| *code);
            assert_eq!(
                codes,
                [(Some("CAYB"), Some(66.0)), (Some("CAYC"), Some(77.0))]
            );
        }
        for (model, generation, year, displacement, power, expected) in [
            ("Fabia", "1. Generation", 2004, 1.9, 74.0, &["ATD"][..]),
            (
                "Fabia",
                "1. Generation",
                2005,
                1.9,
                74.0,
                &["ATD", "AXR"][..],
            ),
            ("Fabia", "1. Generation", 2006, 1.9, 74.0, &["AXR"][..]),
            (
                "Karoq",
                "1. Generation",
                2021,
                2.0,
                85.0,
                &["DTRB", "DTRD"][..],
            ),
        ] {
            let mut codes: Vec<_> = engines(model, generation, Fuel::Diesel, year)
                .iter()
                .filter(|engine| {
                    engine.displacement_l == Some(displacement) && engine.power_kw == Some(power)
                })
                .filter_map(|engine| engine.code.as_deref())
                .collect();
            codes.sort_unstable();
            assert_eq!(codes, expected, "{model} {year}");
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
    fn renault_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/renault.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }
        let engines = |model: &str, generation: &str, fuel: Fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.generation == generation && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        let outputs = |model, generation, fuel, year| {
            let mut values: Vec<_> = engines(model, generation, fuel, year)
                .iter()
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            values.sort_by(f64::total_cmp);
            values
        };
        for (model, generation, year, expected) in [
            ("R5", "III", 2024, &[90.0, 110.0][..]),
            ("R5", "III", 2025, &[70.0, 90.0, 110.0][..]),
            ("R4", "2. Generation", 2025, &[90.0, 110.0][..]),
            ("Master", "IV", 2025, &[96.0, 105.0][..]),
            ("Scénic", "V", 2024, &[125.0, 160.0][..]),
            ("Zoe", "1. Generation", 2024, &[80.0, 100.0][..]),
        ] {
            assert_eq!(
                outputs(model, generation, Fuel::Electric, year),
                expected,
                "{model} {year}"
            );
        }
        for year in 2021..=2022 {
            assert!(engines("Arkana", "1. Generation", Fuel::Petrol, year).is_empty());
            assert!(engines("Arkana", "1. Generation", Fuel::PetrolHybrid, year)
                .iter()
                .any(|engine| engine.code.as_deref() == Some("H5H E4")
                    && engine.displacement_l == Some(1.3)
                    && engine.power_kw == Some(103.0)));
        }
        assert_eq!(outputs("Captur", "II", Fuel::PetrolHybrid, 2020), [103.0]);
        assert!(engines("Captur", "II", Fuel::PetrolHybrid, 2021)
            .iter()
            .any(|engine| engine.displacement_l == Some(1.6) && engine.power_kw == Some(105.0)));
        for year in 2006..=2008 {
            assert_eq!(outputs("Clio", "II", Fuel::Petrol, year), [44.0, 55.0]);
        }
        for (year, expected) in [(2006, &[50.0][..]), (2007, &[48.0, 50.0]), (2008, &[48.0])] {
            assert_eq!(outputs("Clio", "II", Fuel::Diesel, year), expected);
        }
        for year in 2011..=2012 {
            assert!(engines("Latitude", "1. Generation", Fuel::Petrol, year).is_empty());
            assert_eq!(
                outputs("Latitude", "1. Generation", Fuel::FlexFuel, year),
                [103.0]
            );
        }
        assert_eq!(outputs("Laguna", "III", Fuel::Petrol, 2011), [125.0]);
        assert_eq!(outputs("Laguna", "III", Fuel::FlexFuel, 2011), [103.0]);
        assert!(!outputs("Captur", "II", Fuel::Petrol, 2020).contains(&103.0));
        for (model, generation) in [("Captur", "II"), ("Symbioz", "1. Generation")] {
            assert!(engines(model, generation, Fuel::PetrolHybrid, 2025)
                .iter()
                .any(|engine| engine.code.as_deref() == Some("H5P A2")
                    && engine.displacement_l == Some(1.8)
                    && engine.power_kw == Some(116.0)));
        }
        assert_eq!(
            outputs("Rafale", "1. Generation", Fuel::PetrolPlugInHybrid, 2025),
            [221.0]
        );
        assert_eq!(outputs("Scénic", "IV", Fuel::DieselHybrid, 2017), [81.0]);
        let mut scenic_diesel: Vec<_> = engines("Scénic", "IV", Fuel::Diesel, 2020)
            .into_iter()
            .filter(|engine| engine.code.as_deref() == Some("R9N A4"))
            .map(|engine| (engine.displacement_l, engine.power_kw.unwrap()))
            .collect();
        scenic_diesel.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(scenic_diesel, [(Some(1.7), 88.0), (Some(1.7), 110.0)]);
        assert_eq!(outputs("Thalia", "II", Fuel::Petrol, 2008), [55.0, 77.0]);
        assert!(engines("Thalia", "II", Fuel::Petrol, 2008)
            .iter()
            .any(|engine| engine.displacement_l == Some(1.1) && engine.power_kw == Some(55.0)));
        assert_eq!(
            outputs("Thalia", "II", Fuel::Petrol, 2009),
            [55.0, 72.0, 77.0]
        );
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
    fn gmc_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/gmc.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let engines = |model: &str, generation: &str, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                        && entry.markets.contains(&Market::Us)
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };

        for (model, generation, year, code, litres) in [
            ("Sierra 1500", "GMT400", 1997, "L56", 6.5),
            ("Yukon", "GMT400", 1999, "L56", 6.5),
            ("Canyon", "Second generation", 2016, "LWN", 2.8),
            ("Canyon", "Second generation", 2022, "LWN", 2.8),
            ("Terrain", "Second generation", 2018, "LH7", 1.6),
            ("Terrain", "Second generation", 2019, "LH7", 1.6),
            ("Sierra 1500", "T1XX", 2022, "LM2", 3.0),
            ("Sierra 1500", "T1XX", 2023, "LZ0", 3.0),
            ("Yukon", "T1XX", 2024, "LM2", 3.0),
            ("Yukon", "T1XX", 2025, "LZ0", 3.0),
            ("Yukon XL", "T1XX", 2024, "LM2", 3.0),
            ("Yukon XL", "T1XX", 2025, "LZ0", 3.0),
        ] {
            let variants = engines(model, generation, Fuel::Diesel, year);
            assert_eq!(variants.len(), 1, "{model} {year}");
            assert_eq!(variants[0].code.as_deref(), Some(code));
            assert_eq!(variants[0].displacement_l, Some(litres));
        }
        for (model, generation, year) in [
            ("Canyon", "Second generation", 2015),
            ("Canyon", "Third generation", 2023),
            ("Terrain", "Second generation", 2020),
            ("Sierra 1500", "T1XX", 2019),
            ("Yukon", "GMT800", 2000),
        ] {
            assert!(engines(model, generation, Fuel::Diesel, year).is_empty());
        }

        for (model, generation, year, code) in [
            ("Sierra 1500 Classic", "GMT400 carryover", 1999, "L30"),
            ("Sierra 1500 Classic", "GMT400 carryover", 1999, "L31"),
            ("Sierra 1500 Limited", "K2XX carryover", 2019, "L83"),
            ("Sierra 1500", "T1XX", 2019, "L82"),
            ("Sierra 1500", "T1XX", 2019, "L84"),
            ("Yukon Denali", "GMT400 carryover", 2000, "L31"),
            ("Canyon", "Second generation", 2016, "LFX"),
            ("Canyon", "Second generation", 2017, "LGZ"),
            ("Canyon", "Third generation", 2023, "L3B"),
        ] {
            assert!(
                engines(model, generation, Fuel::Petrol, year)
                    .iter()
                    .any(|engine| engine.code.as_deref() == Some(code)),
                "{model} {generation} {year} {code}"
            );
        }
        for year in [2015, 2016] {
            let mut llt_outputs: Vec<_> = engines("Acadia", "First generation", Fuel::Petrol, year)
                .into_iter()
                .filter(|engine| {
                    engine.code.as_deref() == Some("LLT") && engine.displacement_l == Some(3.6)
                })
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            llt_outputs.sort_by(f64::total_cmp);
            assert_eq!(llt_outputs, [210.0, 215.0], "{year}");
        }
        let acadia = engines("Acadia", "Second generation", Fuel::Petrol, 2017);
        assert!(acadia.iter().any(|engine| {
            engine.code.as_deref() == Some("LGX") && engine.power_kw == Some(231.0)
        }));
        let limited = engines(
            "Acadia Limited",
            "First generation carryover",
            Fuel::Petrol,
            2017,
        );
        assert_eq!(limited[0].code.as_deref(), Some("LLT"));
        assert_eq!(limited[0].power_kw, Some(210.0));
        for year in [2007, 2008] {
            assert!(engines("Yukon XL", "GMT900", Fuel::Petrol, year)
                .iter()
                .any(|engine| {
                    engine.code.as_deref() == Some("L92")
                        && engine.displacement_l == Some(6.2)
                        && engine.power_kw == Some(283.0)
                }));
        }
        for (model, year) in [("Sierra 1500", 1999), ("Yukon", 2000), ("Yukon XL", 2000)] {
            assert!(engines(model, "GMT800", Fuel::Petrol, year)
                .iter()
                .all(|engine| !matches!(engine.displacement_l, Some(5.0 | 5.7))));
        }
        assert_eq!(engines("Envoy XUV", "GMT305", Fuel::Petrol, 2004).len(), 2);

        for (model, year, expected) in [
            ("Hummer EV Pickup", 2022, &[746.0][..]),
            ("Hummer EV Pickup", 2025, &[425.0, 746.0][..]),
            ("Hummer EV SUV", 2024, &[425.0, 619.0][..]),
            ("Hummer EV SUV", 2025, &[425.0, 619.0][..]),
            ("Sierra EV", 2024, &[562.0][..]),
            ("Sierra EV", 2025, &[481.0, 567.0][..]),
        ] {
            let mut powers = engines(model, "First generation", Fuel::Electric, year)
                .iter()
                .map(|engine| {
                    assert!(engine.displacement_l.is_none());
                    engine.power_kw.unwrap()
                })
                .collect::<Vec<_>>();
            powers.sort_by(f64::total_cmp);
            assert_eq!(powers, expected, "{model} {year}");
        }
        let suv = engines("Hummer EV SUV", "First generation", Fuel::Electric, 2024);
        for label in ["Edition 1", "3X"] {
            assert!(suv.iter().any(|e| {
                e.code.is_none()
                    && e.power_kw == Some(619.0)
                    && e.source.iter().any(|s| s.note.contains(label))
            }));
        }
        for (model, first_year) in [("Sierra 1500", 2009), ("Yukon", 2008)] {
            for year in first_year..=2013 {
                let variants = engines(model, "GMT900", Fuel::PetrolHybrid, year);
                assert_eq!(variants.len(), 1, "{model} {year}");
                assert!(variants[0].code.is_none());
                assert!(variants[0]
                    .source
                    .iter()
                    .any(|s| { s.note.starts_with("Two-mode Hybrid (gasoline V8 rating):") }));
                assert_eq!(variants[0].power_kw, Some(248.0));
            }
        }
        let eassist = engines("Sierra 1500", "K2XX", Fuel::PetrolHybrid, 2018);
        assert_eq!(eassist[0].code.as_deref(), Some("L8B"));
        assert!(eassist[0]
            .source
            .iter()
            .any(|s| s.note.starts_with("L8B eAssist:")));
        assert_eq!(eassist[0].power_kw, None);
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
    fn peugeot_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/peugeot.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let variants = |model, generation, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.generation == generation && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        for (model, generation, year, expected) in [
            ("106", "1. Generation", 2003, &[20.0][..]),
            ("208", "2. Generation", 2019, &[100.0][..]),
            ("208", "2. Generation", 2024, &[100.0, 115.0][..]),
            ("3008", "3. Generation", 2024, &[157.0][..]),
            ("3008", "3. Generation", 2025, &[157.0, 170.0, 239.0][..]),
            ("Boxer", "2. Generation", 2023, &[90.0][..]),
            ("Boxer", "2. Generation", 2024, &[205.0][..]),
        ] {
            let mut powers: Vec<_> = variants(model, generation, Fuel::Electric, year)
                .iter()
                .map(|engine| {
                    assert!(engine.displacement_l.is_none());
                    engine.power_kw.unwrap()
                })
                .collect();
            powers.sort_by(f64::total_cmp);
            assert_eq!(powers, expected, "{model} {year}");
        }
        for (model, year) in [("3008", 2011), ("508", 2012)] {
            let hybrid = variants(model, "1. Generation", Fuel::DieselHybrid, year);
            assert_eq!(hybrid.len(), 1);
            assert_eq!(hybrid[0].displacement_l, Some(2.0));
            assert_eq!(hybrid[0].power_kw, Some(147.0));
        }
        for year in [2021, 2025] {
            assert!(
                variants("508", "2. Generation", Fuel::PetrolPlugInHybrid, year)
                    .iter()
                    .any(|engine| engine.displacement_l == Some(1.6)
                        && engine.power_kw == Some(265.0))
            );
        }
        for (fuel, power) in [(Fuel::Diesel, 50.0), (Fuel::Petrol, 54.0)] {
            assert!(
                variants("Bipper", "1. Generation", fuel, 2008)
                    .iter()
                    .any(|engine| engine.displacement_l == Some(1.4)
                        && engine.power_kw == Some(power))
            );
        }
        for (year, expected) in [
            (2013, &[115.0, 147.0][..]),
            (2014, &[115.0, 147.0, 199.0][..]),
        ] {
            let mut powers: Vec<_> = variants("RCZ", "1. Generation", Fuel::Petrol, year)
                .iter()
                .filter(|engine| engine.displacement_l == Some(1.6))
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            powers.sort_by(f64::total_cmp);
            assert_eq!(powers, expected, "{year}");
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
    fn mazda_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/mazda.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let engines = |market, model, generation, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.markets.contains(&market)
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        let powers = |market, model, generation, fuel, year| {
            let mut powers: Vec<_> = engines(market, model, generation, fuel, year)
                .iter()
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            powers.sort_by(f64::total_cmp);
            powers
        };

        let diesel = |year| engines(Market::Us, "CX-5", "KF", Fuel::Diesel, year);
        assert!(diesel(2018).is_empty());
        assert!(diesel(2020).is_empty());
        assert_eq!(diesel(2019).len(), 1);
        assert_eq!(diesel(2019)[0].displacement_l, Some(2.2));
        assert_eq!(diesel(2019)[0].power_kw, Some(125.0));
        let cx5 = |generation, year| powers(Market::Us, "CX-5", generation, Fuel::Petrol, year);
        assert_eq!(cx5("KE", 2016), [116.0, 137.0]);
        assert!(cx5("KE", 2017).is_empty());
        assert_eq!(cx5("KF", 2017), [139.0]);
        assert_eq!(cx5("KF", 2019), [139.0, 169.0, 186.0]);
        assert_eq!(cx5("KF", 2022), [139.0, 169.0, 191.0]);

        let mazdaspeed6 = |year| powers(Market::Us, "Mazdaspeed6", "GG", Fuel::Petrol, year);
        assert_eq!(mazdaspeed6(2006), [204.0]);
        assert_eq!(mazdaspeed6(2007), [201.0]);

        let mazda3 =
            |generation, year| engines(Market::Us, "Mazda3", generation, Fuel::Petrol, year);
        for (year, expected) in [(2005, 110.0), (2006, 112.0), (2007, 110.0)] {
            let federal = mazda3("BK", year)
                .into_iter()
                .filter(|engine| {
                    engine.code.is_none()
                        && engine.source.iter().any(|s| s.note.starts_with("MZR 2.0:"))
                })
                .map(|engine| engine.power_kw.unwrap())
                .collect::<Vec<_>>();
            assert_eq!(federal, [expected]);
        }
        assert!(mazda3("BK", 2006).iter().any(|engine| {
            engine.code.is_none()
                && engine.power_kw == Some(108.0)
                && engine
                    .source
                    .iter()
                    .any(|s| s.note.starts_with("MZR 2.0 PZEV:"))
        }));
        let two_litre_names = |generation, year| {
            mazda3(generation, year)
                .into_iter()
                .filter(|engine| engine.displacement_l == Some(2.0))
                .map(|engine| {
                    assert!(engine.code.is_none());
                    engine.source[0].note.split_once(": ").unwrap().0
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(two_litre_names("BL", 2011), ["MZR 2.0"]);
        assert_eq!(two_litre_names("BL", 2012), ["MZR 2.0", "Skyactiv-G 2.0"]);
        assert_eq!(two_litre_names("BP", 2022), ["Skyactiv-G 2.0"]);
        assert!(two_litre_names("BP", 2023).is_empty());

        use Fuel::{Electric, PetrolHybrid, PetrolPlugInHybrid};
        use Market::{Eu, Us};
        for (market, model, generation, fuel, year, expected) in [
            (Eu, "Mazda6e", "GN", Electric, 2025, &[180.0, 190.0][..]),
            (Eu, "MX-30", "DR", Electric, 2020, &[107.0]),
            (Us, "MX-30", "DR", Electric, 2023, &[107.0]),
            (Us, "MX-30", "DR", Electric, 2024, &[]),
            (Eu, "MX-30", "DR", PetrolPlugInHybrid, 2023, &[125.0]),
            (Eu, "CX-60", "KH", PetrolPlugInHybrid, 2022, &[241.0]),
            (
                Us,
                "CX-50",
                "First generation",
                PetrolHybrid,
                2025,
                &[163.0],
            ),
            (
                Us,
                "CX-70",
                "First generation",
                PetrolPlugInHybrid,
                2025,
                &[241.0],
            ),
            (
                Us,
                "CX-90",
                "First generation",
                PetrolPlugInHybrid,
                2024,
                &[241.0],
            ),
            (
                Us,
                "Tribute",
                "Second generation",
                PetrolHybrid,
                2008,
                &[116.0],
            ),
            (
                Us,
                "Tribute",
                "Second generation",
                PetrolHybrid,
                2011,
                &[132.0],
            ),
        ] {
            assert_eq!(powers(market, model, generation, fuel, year), expected);
        }
        for model in ["CX-70", "CX-90"] {
            let turbo = engines(Us, model, "First generation", PetrolHybrid, 2025);
            assert_eq!(
                powers(Us, model, "First generation", PetrolHybrid, 2025),
                [209.0, 254.0]
            );
            let high_output = turbo
                .iter()
                .find(|engine| engine.power_kw == Some(254.0))
                .unwrap();
            assert!(high_output.code.is_none());
            assert!(high_output
                .source
                .iter()
                .any(|s| s.note.starts_with("e-Skyactiv G 3.3 Turbo S:")));
            assert!(high_output
                .source
                .iter()
                .any(|source| source.note.contains("91 AKI")));
        }
        assert!(catalog
            .entries
            .iter()
            .flat_map(|entry| entry.engines.iter())
            .all(|engine| engine
                .code
                .as_deref()
                .is_none_or(|code| !code.contains("AKI"))));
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
    fn dacia_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/dacia.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let engines = |model, generation, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.generation == generation && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        let powers = |model, generation, fuel, year| {
            let mut powers: Vec<_> = engines(model, generation, fuel, year)
                .iter()
                .map(|engine| engine.power_kw.unwrap())
                .collect();
            powers.sort_by(f64::total_cmp);
            powers.dedup();
            powers
        };
        let first = "1. Generation";
        let third = "3. Generation";
        assert_eq!(powers("Logan", first, Fuel::Petrol, 2004), [55.0, 64.0]);
        assert_eq!(powers("Logan", first, Fuel::Petrol, 2013), [62.0]);
        assert_eq!(powers("Logan", first, Fuel::Diesel, 2013), [65.0]);
        assert_eq!(powers("Logan", first, Fuel::FlexFuel, 2013), [77.0]);
        assert!(engines("Logan", first, Fuel::Petrol, 2014).is_empty());
        assert_eq!(
            powers("Logan Express", first, Fuel::Diesel, 2009),
            [50.0, 63.0]
        );
        assert_eq!(powers("Logan Express", first, Fuel::Petrol, 2012), [62.0]);
        assert!(engines("Duster", third, Fuel::Petrol, 2024).is_empty());
        assert!(engines("Bigster", first, Fuel::Petrol, 2025).is_empty());
        assert_eq!(
            powers("Duster", third, Fuel::PetrolHybrid, 2024),
            [96.0, 104.0]
        );
        assert_eq!(
            powers("Duster", third, Fuel::PetrolHybrid, 2025),
            [96.0, 103.0, 104.0, 116.0]
        );
        assert_eq!(
            powers("Bigster", first, Fuel::PetrolHybrid, 2025),
            [96.0, 103.0, 116.0]
        );
        assert_eq!(powers("Duster", first, Fuel::FlexFuel, 2010), [77.0]);
        assert!(engines("Duster", first, Fuel::FlexFuel, 2012).is_empty());
        assert_eq!(powers("Spring", first, Fuel::Electric, 2022), [33.0]);
        assert_eq!(powers("Spring", first, Fuel::Electric, 2023), [33.0, 48.0]);
        assert_eq!(powers("Spring", first, Fuel::Electric, 2025), [33.0, 48.0]);
        let spring_codes: Vec<_> = engines("Spring", first, Fuel::Electric, 2024)
            .into_iter()
            .filter(|engine| engine.power_kw == Some(33.0))
            .map(|engine| engine.code.as_deref().unwrap())
            .collect();
        assert_eq!(spring_codes, ["4DB401", "4DB403"]);
    }

    #[test]
    fn dacia_engine_codes_exclude_sales_names() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/dacia.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for code in entry
                .engines
                .iter()
                .filter_map(|engine| engine.code.as_deref())
            {
                let code_id = code.replace(' ', "");
                assert!(
                    (3..=6).contains(&code_id.len())
                        && code_id.bytes().any(|c| c.is_ascii_digit())
                        && code_id
                            .bytes()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()),
                    "{}: {code}",
                    entry.model
                );
            }
        }
        for (model, expected) in [
            ("Bigster", &["H5F A6", "H5F E6", "H5P A2"][..]),
            ("Duster", &["H5F A6", "H4M C6", "H5F E6", "H5P A2"]),
            ("Jogger", &["H4M C6"]),
        ] {
            let codes = catalog
                .entries
                .iter()
                .filter(|entry| entry.model == model && entry.fuel == Fuel::PetrolHybrid)
                .flat_map(|entry| entry.engines.iter())
                .map(|engine| engine.code.as_deref().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(codes, expected);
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
    fn ram_engine_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/ram.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }
        let engines = |market, model, generation, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.markets.contains(&market)
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        let powers = |market, model, generation, fuel, year| {
            let mut powers = engines(market, model, generation, fuel, year)
                .into_iter()
                .filter_map(|engine| engine.power_kw)
                .collect::<Vec<_>>();
            powers.sort_by(f64::total_cmp);
            powers
        };
        let fourth = "Fourth generation";
        let fifth = "Fifth generation";
        let us = Market::Us;
        for year in 2013..=2018 {
            let variants = engines(us, "2500", fourth, Fuel::Cng, year);
            assert_eq!(variants.len(), 1);
            assert_eq!(variants[0].code.as_deref(), Some("EZF"));
            assert_eq!(variants[0].power_kw, Some(286.0));
        }
        assert!(engines(us, "2500", fifth, Fuel::Cng, 2019).is_empty());
        assert_eq!(
            powers(us, "2500", fourth, Fuel::Diesel, 2018),
            [261.0, 276.0]
        );
        assert_eq!(
            powers(us, "3500", fourth, Fuel::Diesel, 2018),
            [261.0, 276.0, 287.0]
        );
        assert_eq!(
            powers(us, "3500", fifth, Fuel::Diesel, 2019),
            [276.0, 298.0]
        );
        assert_eq!(
            powers(us, "3500", fifth, Fuel::Diesel, 2021),
            [276.0, 313.0]
        );
        assert_eq!(powers(us, "2500", fifth, Fuel::Diesel, 2025), [321.0]);
        assert!(engines(us, "3500", fourth, Fuel::Diesel, 2019).is_empty());
        assert_eq!(powers(us, "1500", "DS", Fuel::Diesel, 2017), [179.0]);
        for year in 2015..=2016 {
            assert_eq!(
                powers(Market::Eu, "1500", "DS", Fuel::Petrol, year),
                [295.0]
            );
            assert_eq!(
                powers(Market::Eu, "1500", "DS", Fuel::Diesel, year),
                [179.0]
            );
        }
        assert!(engines(us, "1500", "DT", Fuel::Diesel, 2019).is_empty());
        assert_eq!(
            powers(us, "1500 Classic", "DS", Fuel::Diesel, 2019),
            [179.0]
        );
        assert_eq!(powers(us, "1500", "DT", Fuel::Diesel, 2020), [194.0]);
        let hemi = engines(us, "1500", "DT", Fuel::Petrol, 2023);
        assert_eq!(hemi.len(), 1);
        assert_eq!(hemi[0].code.as_deref(), Some("EZH"));
        assert_eq!(hemi[0].power_kw, Some(295.0));
        assert!(engines(us, "1500", "DT", Fuel::Petrol, 2024).is_empty());
        assert_eq!(
            powers(Market::Eu, "1500", "DT", Fuel::Petrol, 2018),
            [295.0]
        );
        assert_eq!(powers(us, "ProMaster", "VF", Fuel::Diesel, 2017), [130.0]);
        assert!(engines(us, "ProMaster", "VF", Fuel::Diesel, 2018).is_empty());
        assert_eq!(powers(us, "1500", "DT", Fuel::Petrol, 2025), [313.0, 403.0]);
        for entry in &catalog.entries {
            assert!(!entry.model.contains("Chassis Cab"));
            assert!(!matches!(entry.model.as_str(), "4500" | "5500"));
            if matches!(entry.model.as_str(), "2500" | "3500" | "ProMaster") {
                assert_eq!(entry.markets, [us]);
                assert_eq!(entry.obd2_from, Some(entry.years.start));
                assert!(entry
                    .source
                    .iter()
                    .any(|source| source.note.contains("GVWR")));
            }
            if entry.model == "ProMaster EV" {
                assert_eq!(entry.obd2_from, None);
                assert!(entry.engines.iter().all(|engine| {
                    engine.displacement_l.is_none() && engine.power_kw == Some(200.0)
                }));
            }
        }
    }

    #[test]
    fn volvo_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/volvo.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Volvo");
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {:?} {:?} {year}",
                    entry.model,
                    entry.markets,
                    entry.fuel
                );
            }
        }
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
        let powers = |market, model, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            powers(Market::Us, "EX30", Fuel::Electric, 2025),
            vec![315.0]
        );
        assert_eq!(
            powers(Market::Us, "C40 Recharge", Fuel::Electric, 2023),
            vec![300.0]
        );
        assert!(powers(Market::Us, "C40 Recharge", Fuel::Electric, 2024).contains(&185.0));
        assert!(!catalog
            .entries
            .iter()
            .any(|entry| { entry.markets.contains(&Market::Us) && entry.model == "EC40" }));
        assert!(powers(Market::Eu, "V60", Fuel::DieselPlugInHybrid, 2018).contains(&212.0));
        assert!(powers(Market::Us, "V60", Fuel::PetrolPlugInHybrid, 2024).contains(&339.0));
        assert_eq!(
            powers(Market::Us, "XC40", Fuel::PetrolHybrid, 2023),
            [145.0, 184.0]
        );
        for year in 2024..=2025 {
            assert_eq!(
                powers(Market::Us, "XC40", Fuel::PetrolHybrid, year),
                [184.0]
            );
        }
        let v40_d3_codes = |year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == "V40"
                        && entry.markets.contains(&Market::Eu)
                        && entry.fuel == Fuel::Diesel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| {
                    engine.power_kw == Some(110.0)
                        && (engine.years.start..=engine.years.end).contains(&year)
                })
                .filter_map(|engine| engine.code.as_deref())
                .collect::<Vec<_>>()
        };
        assert_eq!(v40_d3_codes(2014), ["D5204T6"]);
        assert_eq!(v40_d3_codes(2015), ["D5204T6", "D4204T9"]);
        assert_eq!(v40_d3_codes(2018), ["D4204T9", "D4204T16"]);
        assert_eq!(v40_d3_codes(2019), ["D4204T16"]);
        for (model, fuel, year, kw, code) in [
            ("S60", Fuel::Petrol, 2006, 191.0, "B5244T5"),
            ("S60", Fuel::Petrol, 2006, 220.0, "B5254T4"),
            ("S80", Fuel::Diesel, 2009, 100.0, "D4204T"),
            ("V70", Fuel::Diesel, 2009, 100.0, "D4204T"),
            ("S80", Fuel::Diesel, 2013, 100.0, "D5204T7"),
            ("V70", Fuel::Diesel, 2013, 100.0, "D5204T7"),
        ] {
            let codes: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.markets.contains(&Market::Eu)
                        && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| {
                    engine.power_kw == Some(kw)
                        && (engine.years.start..=engine.years.end).contains(&year)
                })
                .map(|engine| engine.code.as_deref())
                .collect();
            assert_eq!(codes, [Some(code)], "{model} {year} {kw} kW");
        }
    }

    #[test]
    fn lexus_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/lexus.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Lexus");
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {:?} {:?} {year}",
                    entry.model,
                    entry.markets,
                    entry.fuel
                );
            }
        }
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
        let variants = |market, model, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .collect::<Vec<_>>()
        };
        for year in 2024..=2025 {
            let lbx = variants(Market::Eu, "LBX", Fuel::PetrolHybrid, year);
            assert_eq!(lbx.len(), 1);
            assert_eq!(lbx[0].code.as_deref(), Some("M15A-FXE"));
            assert_eq!(lbx[0].displacement_l, Some(1.5));
            assert_eq!(lbx[0].power_kw, Some(100.0));
        }
        let powers = |market, model, fuel, year| {
            let mut powers = variants(market, model, fuel, year)
                .iter()
                .filter_map(|engine| engine.power_kw)
                .collect::<Vec<_>>();
            powers.sort_by(f64::total_cmp);
            powers
        };
        assert_eq!(powers(Market::Us, "UX", Fuel::PetrolHybrid, 2024), [135.0]);
        assert_eq!(powers(Market::Us, "UX", Fuel::PetrolHybrid, 2025), [146.0]);
        for year in 2010..=2015 {
            let expected = if year < 2012 { 205.0 } else { 201.0 };
            assert_eq!(powers(Market::Us, "RX", Fuel::Petrol, year), [expected]);
        }
        assert_eq!(
            powers(Market::Us, "TX", Fuel::PetrolPlugInHybrid, 2024),
            [301.0]
        );
        assert_eq!(
            powers(Market::Us, "RX", Fuel::PetrolPlugInHybrid, 2024),
            [227.0]
        );
        assert_eq!(powers(Market::Us, "RZ", Fuel::Electric, 2023), [230.0]);
        assert_eq!(
            powers(Market::Us, "RZ", Fuel::Electric, 2024),
            [150.0, 230.0]
        );
        assert_eq!(powers(Market::Eu, "UX", Fuel::Electric, 2025), [150.0]);
    }

    #[test]
    fn opel_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/opel.json");
        let catalog = Catalog::load(path).unwrap();
        assert_eq!(catalog.make, "Opel");
        assert!(catalog
            .entries
            .iter()
            .all(|entry| entry.markets == [Market::Eu]));
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
            if entry.fuel == Fuel::Petrol {
                assert!(entry
                    .engines
                    .iter()
                    .flat_map(|engine| &engine.source)
                    .all(|source| !["LPG", "E85", "Autogas", "Benzinbetrieb", "CNG"]
                        .iter()
                        .any(|marker| source.note.contains(marker))));
            }
        }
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
        let powers = |model: &str, generation: &str, fuel, year| {
            let mut ratings: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.generation == generation && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            ratings.sort_by(f64::total_cmp);
            ratings.dedup();
            ratings
        };
        assert_eq!(powers("Corsa", "F", Fuel::Electric, 2022), [100.0]);
        assert_eq!(powers("Corsa", "F", Fuel::Electric, 2023), [100.0, 115.0]);
        assert_eq!(
            powers("Grandland", "2. Generation", Fuel::Electric, 2024),
            [157.0]
        );
        assert_eq!(
            powers("Grandland", "2. Generation", Fuel::Electric, 2025),
            [157.0, 170.0, 239.0]
        );
        assert_eq!(powers("Vivaro", "C", Fuel::HydrogenFuelCell, 2021), [100.0]);
        assert_eq!(
            powers("Frontera", "3. Generation", Fuel::Electric, 2024),
            [83.0]
        );
        assert_eq!(powers("Vectra", "C", Fuel::Petrol, 2002), [108.0]);
        for (model, generation, year, code) in [
            ("Vivaro", "C", 2020, None),
            ("Vivaro", "C", 2021, None),
            ("Vivaro", "C", 2022, Some("ZK01")),
            ("Zafira Life", "V", 2020, None),
            ("Zafira Life", "V", 2021, Some("ZK01")),
            ("Zafira Life", "V", 2022, Some("ZK01")),
            ("Zafira Life", "V", 2023, None),
        ] {
            let codes: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.fuel == Fuel::Electric
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| {
                    engine.power_kw == Some(100.0)
                        && (engine.years.start..=engine.years.end).contains(&year)
                })
                .map(|engine| engine.code.as_deref())
                .collect();
            assert_eq!(codes, [code], "{model} {year}");
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Corsa"
                && entry.generation == "D"
                && entry.fuel == Fuel::Diesel
                && entry.engines.iter().any(|engine| {
                    engine.code.as_deref() == Some("Z13DTJ")
                        && engine.power_kw == Some(55.0)
                        && (engine.years.start..=engine.years.end).contains(&2010)
                })
        }));

        for (model, generation, fuel, year, code, litres, kw) in [
            ("Astra", "G", Fuel::Petrol, 2009, None, 1.4, 66.0),
            ("Astra", "H", Fuel::Petrol, 2004, Some("Z16XEP"), 1.6, 77.0),
            ("Astra", "H", Fuel::Diesel, 2004, Some("Z17DTH"), 1.7, 74.0),
            ("Astra", "K", Fuel::Cng, 2017, Some("LFE"), 1.4, 81.0),
            (
                "Insignia",
                "A",
                Fuel::FlexFuel,
                2011,
                Some("A20NHT"),
                2.0,
                162.0,
            ),
            ("Movano", "B", Fuel::Diesel, 2010, None, 2.3, 107.0),
            (
                "Grandland",
                "2. Generation",
                Fuel::PetrolPlugInHybrid,
                2025,
                Some("5G11"),
                1.6,
                143.0,
            ),
        ] {
            assert!(
                catalog.entries.iter().any(|entry| {
                    entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                        && entry.engines.iter().any(|engine| {
                            engine.code.as_deref() == code
                                && engine.displacement_l == Some(litres)
                                && engine.power_kw == Some(kw)
                                && (engine.years.start..=engine.years.end).contains(&year)
                        })
                }),
                "{model} {generation} {fuel:?} {year} {kw} kW"
            );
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
    fn citroen_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/citroen.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel,
                );
            }
        }

        let powers = |model: &str, fuel, year| {
            let mut powers: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| entry.model == model && entry.fuel == fuel)
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            powers.sort_by(f64::total_cmp);
            powers.dedup();
            powers
        };
        for (model, fuel, year, expected) in [
            ("Berlingo", Fuel::Electric, 2013, &[49.0][..]),
            ("Berlingo", Fuel::Electric, 2021, &[100.0]),
            ("C-Elysee", Fuel::Diesel, 2012, &[68.0]),
            ("C-Elysee", Fuel::Diesel, 2017, &[73.0]),
            ("C-Elysee", Fuel::Diesel, 2018, &[73.0, 75.0]),
            ("C-Elysee", Fuel::Diesel, 2019, &[75.0]),
            ("C-Elysee", Fuel::Petrol, 2018, &[60.0, 85.0]),
            ("C-Elysee", Fuel::Petrol, 2019, &[60.0]),
            ("C4", Fuel::Electric, 2022, &[100.0]),
            ("C4", Fuel::Electric, 2023, &[100.0, 115.0]),
            ("C4 X", Fuel::Electric, 2023, &[100.0, 115.0]),
            ("C4 X", Fuel::PetrolHybrid, 2024, &[100.0]),
            ("C4 X", Fuel::PetrolHybrid, 2025, &[107.0]),
            ("C5 Aircross", Fuel::PetrolPlugInHybrid, 2021, &[165.0]),
            ("DS 5", Fuel::DieselHybrid, 2014, &[147.0]),
            ("C4 SpaceTourer", Fuel::Diesel, 2022, &[]),
            (
                "Grand C4 SpaceTourer",
                Fuel::Diesel,
                2018,
                &[73.0, 88.0, 96.0, 110.0, 120.0],
            ),
            ("Grand C4 SpaceTourer", Fuel::Petrol, 2018, &[96.0, 121.0]),
            ("Grand C4 SpaceTourer", Fuel::Diesel, 2022, &[96.0]),
            ("Grand C4 SpaceTourer", Fuel::Petrol, 2022, &[96.0]),
            ("Jumper", Fuel::Cng, 2004, &[71.0]),
            ("Jumper", Fuel::Electric, 2024, &[90.0, 100.0, 205.0]),
            ("Jumper", Fuel::Electric, 2025, &[205.0]),
            ("Jumpy", Fuel::Petrol, 2001, &[100.0]),
            ("Jumpy", Fuel::Petrol, 2006, &[100.0, 103.0]),
            ("Jumpy", Fuel::Petrol, 2007, &[103.0]),
            ("Jumpy", Fuel::HydrogenFuelCell, 2021, &[100.0]),
            ("Saxo", Fuel::Electric, 2003, &[20.0]),
        ] {
            assert_eq!(powers(model, fuel, year), expected, "{model} {year}");
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Jumpy"
                && entry.generation == "1. Generation"
                && entry.fuel == Fuel::Petrol
                && entry.years.end == 2006
        }));
        assert!(!catalog
            .entries
            .iter()
            .any(|entry| entry.model == "Xantia" && entry.fuel == Fuel::Diesel));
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
    fn fiat_powertrain_variants_cover_every_catalog_year() {
        use Fuel::{Cng, Diesel, Electric, Petrol, PetrolHybrid};
        use Market::{Eu, Us};

        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/fiat.json");
        let catalog = Catalog::load(path).unwrap();
        assert!(catalog.entries.iter().all(|entry| entry.markets.len() == 1));
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel,
                );
            }
        }

        let powers = |market, model: &str, fuel, year| {
            let mut powers: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .filter_map(|engine| engine.power_kw)
                .collect();
            powers.sort_by(f64::total_cmp);
            powers.dedup();
            powers
        };
        for (market, model, fuel, year, expected) in [
            (Us, "124 Spider", Petrol, 2020, &[119.0, 122.0][..]),
            (Eu, "124 Spider", Petrol, 2019, &[103.0]),
            (Eu, "124 Spider", Petrol, 2020, &[]),
            (Us, "500", Petrol, 2013, &[75.0, 101.0]),
            (Us, "500", Petrol, 2016, &[75.0, 101.0]),
            (Us, "500", Petrol, 2017, &[75.0]),
            (Us, "500", Petrol, 2018, &[101.0]),
            (Us, "500 Abarth", Petrol, 2014, &[119.0]),
            (Us, "500 Abarth", Petrol, 2015, &[117.0, 119.0]),
            (Us, "500X", Petrol, 2018, &[119.0, 134.0]),
            (Us, "500X", Petrol, 2019, &[132.0]),
            (Us, "500e", Electric, 2019, &[83.0]),
            (Us, "500e", Electric, 2020, &[]),
            (Us, "500e", Electric, 2024, &[87.0]),
            (Eu, "500e", Electric, 2023, &[70.0, 87.0]),
            (Eu, "500e", Electric, 2024, &[70.0, 87.0]),
            (Eu, "500e", Electric, 2025, &[70.0, 87.0]),
            (Eu, "600", Electric, 2025, &[115.0]),
            (Eu, "600", PetrolHybrid, 2025, &[81.0, 107.0]),
            (Eu, "Doblò", Diesel, 2005, &[62.0, 77.0, 88.0]),
            (Eu, "Doblò", Diesel, 2006, &[62.0, 77.0, 88.0]),
            (Eu, "Doblò", Diesel, 2024, &[75.0, 96.0]),
            (Eu, "Doblò", Petrol, 2024, &[81.0]),
            (Eu, "Doblò", Electric, 2024, &[100.0]),
            (Eu, "Grande Panda", Electric, 2025, &[83.0]),
            (Eu, "Grande Panda", Petrol, 2025, &[74.0]),
            (Eu, "Grande Panda", PetrolHybrid, 2025, &[81.0]),
            (Eu, "Ducato", Petrol, 2020, &[]),
            (Eu, "Ducato", Cng, 2009, &[100.0]),
            (Eu, "Ducato", Cng, 2020, &[100.0]),
            (Eu, "Ducato", Electric, 2023, &[90.0]),
            (Eu, "Ducato", Electric, 2024, &[200.0]),
            (Eu, "Pandina", PetrolHybrid, 2024, &[51.0]),
            (Eu, "Pandina", PetrolHybrid, 2025, &[48.0, 51.0]),
            (
                Eu,
                "Scudo",
                Diesel,
                2025,
                &[88.0, 106.0, 110.0, 130.0, 132.0],
            ),
            (Eu, "Scudo", Electric, 2025, &[100.0]),
            (Eu, "Seicento", Electric, 2002, &[30.0]),
            (Eu, "Ulysse", Electric, 2025, &[100.0]),
        ] {
            assert_eq!(
                powers(market, model, fuel, year),
                expected,
                "{model} {year}"
            );
        }
        for (market, model, generation, year, kw, displacement) in [
            (Eu, "Barchetta", "183", 2003, 96.0, 1.7),
            (Us, "500X", "334", 2018, 134.0, 2.4),
            (Us, "500X", "334", 2019, 132.0, 1.3),
        ] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets == [market]
                    && entry.fuel == Petrol
                    && entry.engines.iter().any(|engine| {
                        engine.power_kw == Some(kw)
                            && engine.displacement_l == Some(displacement)
                            && (engine.years.start..=engine.years.end).contains(&year)
                    })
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
    fn seat_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/seat.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            let engines = &entry.engines;
            for year in entry.years.start..=entry.years.end {
                assert!(
                    engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel
                );
            }
        }

        let specs = |model: &str, generation: &str, fuel, year| {
            let mut specs: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.generation == generation && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| (engine.displacement_l, engine.power_kw.unwrap()))
                .collect();
            specs.sort_by(|a, b| {
                a.0.unwrap_or_default()
                    .total_cmp(&b.0.unwrap_or_default())
                    .then_with(|| a.1.total_cmp(&b.1))
            });
            specs.dedup();
            specs
        };

        assert_eq!(specs("Mii", "AA", Fuel::Electric, 2021), [(None, 61.0)]);
        assert_eq!(specs("Mii", "AA", Fuel::Electric, 2019), [(None, 61.0)]);
        assert!(specs("Mii", "AA", Fuel::Electric, 2018).is_empty());
        assert_eq!(
            specs("Mii", "AA", Fuel::Petrol, 2011),
            [(Some(1.0), 44.0), (Some(1.0), 55.0)]
        );
        assert!(specs("Mii", "AA", Fuel::Petrol, 2021).is_empty());
        assert_eq!(specs("Mii", "AA", Fuel::Cng, 2019), [(Some(1.0), 50.0)]);
        assert_eq!(specs("León", "5F", Fuel::Cng, 2017), [(Some(1.4), 81.0)]);
        assert_eq!(specs("León", "5F", Fuel::Cng, 2020), [(Some(1.5), 96.0)]);
        assert!(specs("León", "5F", Fuel::Petrol, 2020).contains(&(Some(2.0), 213.0)));
        assert_eq!(
            specs("León", "KL", Fuel::PetrolPlugInHybrid, 2023),
            [(Some(1.4), 150.0)]
        );
        assert_eq!(
            specs("León", "KL", Fuel::PetrolPlugInHybrid, 2024),
            [(Some(1.4), 150.0), (Some(1.5), 150.0)]
        );
        assert_eq!(
            specs("León", "KL", Fuel::PetrolPlugInHybrid, 2025),
            [(Some(1.5), 150.0)]
        );
        assert_eq!(
            specs("Tarraco", "KN", Fuel::PetrolPlugInHybrid, 2021),
            [(Some(1.4), 180.0)]
        );
        assert_eq!(specs("Inca", "9K", Fuel::Diesel, 2004), [(Some(1.9), 47.0)]);
        assert!(specs("Inca", "9K", Fuel::Diesel, 2003).is_empty());
        assert!(specs("Inca", "9K", Fuel::Diesel, 2005).is_empty());
        assert_eq!(
            specs("Toledo", "NH", Fuel::Diesel, 2012),
            [(Some(1.6), 77.0)]
        );
        assert_eq!(
            specs("Toledo", "NH", Fuel::Petrol, 2019),
            [(Some(1.0), 70.0), (Some(1.0), 81.0)]
        );
        assert!(specs("Toledo", "NH", Fuel::Petrol, 2020).is_empty());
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
    fn cupra_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/cupra.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {:?} {year}",
                    entry.model,
                    entry.fuel,
                );
            }
        }

        let variants = |model: &str, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| entry.model == model && entry.fuel == fuel)
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| {
                    (
                        engine.code.as_deref(),
                        engine.displacement_l,
                        engine.power_kw.unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        };
        use Fuel::{Diesel, Electric, Petrol, PetrolHybrid, PetrolPlugInHybrid};
        assert_eq!(
            variants("Ateca", Petrol, 2018),
            [(Some("DNU"), Some(2.0), 221.0)]
        );
        assert!(variants("Ateca", Petrol, 2023).contains(&(Some("DXD"), Some(1.5), 110.0)));
        assert_eq!(
            variants("Born", Electric, 2021),
            [(Some("EBJ"), None, 150.0)]
        );
        assert!(variants("Born", Electric, 2024).contains(&(Some("EEW"), None, 240.0)));
        assert_eq!(
            variants("Tavascan", Electric, 2024),
            [(Some("EDF"), None, 210.0), (None, None, 250.0)]
        );
        assert_eq!(
            variants("Leon", PetrolPlugInHybrid, 2020),
            [(Some("DGEA"), Some(1.4), 180.0)]
        );
        assert!(variants("Leon", Petrol, 2021).contains(&(None, Some(2.0), 228.0)));
        assert!(variants("Leon", Petrol, 2025).contains(&(Some("DNF"), Some(2.0), 245.0)));
        assert!(variants("Leon", Petrol, 2025).contains(&(None, Some(2.0), 150.0)));
        assert!(variants("Leon", Petrol, 2025).iter().all(|v| v.2 != 239.0));
        assert!(variants("Formentor", Petrol, 2024).contains(&(Some("DNW"), Some(2.5), 287.0)));
        assert!(variants("Formentor", Petrol, 2025)
            .iter()
            .all(|v| v.2 != 287.0));
        assert_eq!(
            variants("Formentor", PetrolHybrid, 2024),
            [(Some("DXD"), Some(1.5), 110.0)]
        );
        assert!(!variants("Formentor", Diesel, 2024).is_empty());
        assert_eq!(
            variants("Formentor", PetrolPlugInHybrid, 2024),
            [
                (Some("DGE"), Some(1.4), 150.0),
                (Some("DGE"), Some(1.4), 180.0),
                (Some("DUC"), Some(1.5), 150.0),
                (Some("DUC"), Some(1.5), 200.0),
            ]
        );
        assert_eq!(
            variants("Terramar", PetrolPlugInHybrid, 2024),
            [
                (Some("DUC"), Some(1.5), 150.0),
                (Some("DUC"), Some(1.5), 200.0)
            ]
        );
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
                    && entry.engines.iter().any(|engine| {
                        engine.displacement_l == Some(displacement)
                            && (engine.years.start..=engine.years.end).contains(&year)
                    })
            }));
        }
    }

    #[test]
    fn buick_powertrain_variants_cover_every_catalog_year() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/buick.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            assert_eq!(entry.markets, [Market::Us]);
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                    "{} {} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.fuel,
                );
            }
        }

        let variants = |model: &str, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| entry.model == model && entry.fuel == fuel)
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| {
                    (
                        engine.code.as_deref(),
                        engine.displacement_l,
                        engine.power_kw.unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        };
        use Fuel::{FlexFuel, Petrol, PetrolHybrid};
        assert_eq!(
            variants("Century", Petrol, 1997),
            [(Some("L82"), Some(3.1), 119.0)]
        );
        for (year, ls_kw) in [(1997, 145.0), (1999, 149.0)] {
            assert_eq!(
                variants("Regal", Petrol, year),
                [
                    (Some("L36"), Some(3.8), ls_kw),
                    (Some("L67"), Some(3.8), 179.0)
                ]
            );
        }
        for (year, code, litres, kw) in [
            (2008, "LY7", 3.6, 205.0),
            (2009, "LLT", 3.6, 215.0),
            (2018, "LFY", 3.6, 231.0),
            (2025, "LK0", 2.5, 245.0),
        ] {
            assert_eq!(
                variants("Enclave", Petrol, year),
                [(Some(code), Some(litres), kw)]
            );
        }
        assert_eq!(
            variants("Riviera", Petrol, 1998),
            [(Some("L67"), Some(3.8), 179.0)]
        );
        assert_eq!(
            variants("Encore", Petrol, 2021),
            [
                (Some("LUV"), Some(1.4), 103.0),
                (Some("LE2"), Some(1.4), 116.0)
            ]
        );
        for model in ["Envista", "Encore GX"] {
            assert_eq!(
                variants(model, FlexFuel, 2025),
                [(Some("LBP"), Some(1.2), 102.0)]
            );
            assert!(variants(model, FlexFuel, 2024).is_empty());
        }
        assert!(variants("Envista", Petrol, 2025).is_empty());
        assert_eq!(
            variants("Encore GX", Petrol, 2025),
            [(Some("L3T"), Some(1.3), 116.0)]
        );
        assert_eq!(
            variants("LaCrosse", Petrol, 2010)
                .into_iter()
                .filter(|spec| spec.1 == Some(3.0))
                .collect::<Vec<_>>(),
            [
                (Some("LF1"), Some(3.0), 190.0),
                (Some("LF1"), Some(3.0), 188.0)
            ]
        );
        assert_eq!(
            variants("LaCrosse", PetrolHybrid, 2016),
            [(Some("LUK"), Some(2.4), 136.0)]
        );
        assert_eq!(
            variants("LaCrosse", PetrolHybrid, 2018),
            [(Some("LHN"), Some(2.5), 145.0)]
        );
        assert_eq!(
            variants("Terraza", Petrol, 2006),
            [
                (Some("LX9"), Some(3.5), 146.0),
                (Some("LX9"), Some(3.5), 150.0),
                (Some("LZ9"), Some(3.9), 179.0),
            ]
        );
        assert!(variants("Terraza", Petrol, 2008).is_empty());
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
                        .any(|engine| engine.power_kw == Some(power) && engine.years.start == 2025)
            }));
        }
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Swift"
                && entry.markets == [Market::Us]
                && entry.engines.iter().any(|engine| {
                    engine.displacement_l == Some(1.3)
                        && (engine.years.start..=engine.years.end).contains(&1999)
                })
        }));
    }

    #[test]
    fn suzuki_powertrain_variants_cover_every_catalog_year() {
        use Fuel::{Diesel, Petrol, PetrolHybrid, PetrolPlugInHybrid};

        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog/suzuki.json");
        let catalog = Catalog::load(path).unwrap();
        for entry in &catalog.entries {
            for year in entry.years.start..=entry.years.end {
                assert!(
                    entry
                        .engines
                        .iter()
                        .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                    "{} {} {:?} {:?} {year}",
                    entry.model,
                    entry.generation,
                    entry.markets,
                    entry.fuel
                );
            }
        }

        let specs = |model: &str, market, fuel, year| {
            catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model && entry.markets == [market] && entry.fuel == fuel
                })
                .flat_map(|entry| entry.engines.iter())
                .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
                .map(|engine| {
                    (
                        engine.code.as_deref(),
                        engine.displacement_l,
                        engine.power_kw,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            specs("Swift", Market::Eu, Diesel, 2005),
            [(None, Some(1.2), Some(51.0))]
        );
        assert!(specs("Swift", Market::Us, Diesel, 2005).is_empty());
        assert!(specs("Swift", Market::Eu, Petrol, 2012).contains(&(
            Some("M16A"),
            Some(1.6),
            Some(100.0),
        )));
        assert!(specs("Swift", Market::Eu, PetrolHybrid, 2024).contains(&(
            Some("K14D"),
            Some(1.4),
            Some(95.0),
        )));
        assert_eq!(
            specs("Swace", Market::Eu, PetrolHybrid, 2023),
            [
                (Some("2ZR-FXE"), Some(1.8), Some(90.0)),
                (Some("2ZR-FXE"), Some(1.8), Some(103.0)),
            ]
        );
        assert_eq!(
            specs("Across", Market::Eu, PetrolPlugInHybrid, 2025),
            [(Some("A25A-FXS"), Some(2.5), Some(225.0))]
        );
        assert_eq!(
            specs("S-Cross", Market::Eu, PetrolHybrid, 2021),
            [(Some("K14D"), Some(1.4), Some(95.0))]
        );
        assert_eq!(
            specs("SX4", Market::Eu, Diesel, 2014),
            [
                (None, Some(2.0), Some(99.0)),
                (Some("D16AA"), Some(1.6), Some(88.0)),
            ]
        );
        assert_eq!(
            specs("Liana", Market::Eu, Petrol, 2001),
            [(None, Some(1.3), Some(66.0)), (None, Some(1.6), Some(76.0))]
        );
        assert_eq!(
            specs("Liana", Market::Eu, Petrol, 2008),
            [(None, Some(1.6), Some(79.0))]
        );
        assert_eq!(
            specs("Liana", Market::Eu, Diesel, 2007),
            [(None, Some(1.4), Some(66.0))]
        );
        assert!(specs("Liana", Market::Eu, Diesel, 2008).is_empty());
        assert!(specs("Ignis", Market::Eu, Petrol, 2006).contains(&(None, Some(1.5), Some(80.0))));
        assert!(!specs("Ignis", Market::Eu, Petrol, 2007).contains(&(None, Some(1.5), Some(80.0))));
        assert_eq!(
            specs("Grand Vitara XL-7", Market::Eu, Petrol, 2004),
            [
                (None, Some(2.7), Some(127.0)),
                (None, Some(2.7), Some(135.0))
            ]
        );
        for year in 2005..=2006 {
            assert_eq!(
                specs("Grand Vitara XL-7", Market::Eu, Petrol, year),
                [
                    (None, Some(2.7), Some(127.0)),
                    (None, Some(2.7), Some(135.0))
                ],
                "{year}"
            );
        }
        assert_eq!(
            specs("Grand Vitara XL-7", Market::Eu, Diesel, 2006),
            [(None, Some(2.0), Some(80.0))]
        );
        assert!(specs("Grand Vitara XL-7", Market::Eu, Diesel, 2003).is_empty());
        assert!(specs("Grand Vitara XL-7", Market::Us, Petrol, 2004).is_empty());
        assert_eq!(
            specs("Esteem", Market::Us, Petrol, 1997),
            [(None, Some(1.6), Some(73.0))]
        );
        assert_eq!(
            specs("Esteem", Market::Us, Petrol, 1998),
            [(None, Some(1.6), Some(71.0))]
        );
        assert!(specs("Esteem", Market::Us, Petrol, 1999)
            .iter()
            .all(|spec| spec.1 != Some(2.0)));
        assert_eq!(
            specs("SX4", Market::Us, Petrol, 2010),
            [
                (None, Some(2.0), Some(110.0)),
                (None, Some(2.0), Some(112.0))
            ]
        );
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
