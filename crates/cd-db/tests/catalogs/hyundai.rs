use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "hyundai";

#[test]
fn hyundai_eu_engines_cover_documented_launches() {
    let catalog = super::load(MAKE);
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
                engines.iter().any(
                    |engine| (engine.years.start..=engine.years.end).contains(&applicable_year)
                ),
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
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
