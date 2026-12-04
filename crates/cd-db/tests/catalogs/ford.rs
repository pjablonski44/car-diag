use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "ford";

#[test]
fn ford_e_series_v8s_become_flex_fuel_in_2009() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);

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
    let catalog = super::load(MAKE);
    let mut displacements: Vec<_> = catalog
        .entries
        .iter()
        .filter(|entry| {
            entry.model == "Freestar" && entry.markets == [Market::Us] && entry.fuel == Fuel::Petrol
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
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
