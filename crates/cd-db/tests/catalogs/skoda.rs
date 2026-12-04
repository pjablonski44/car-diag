use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "skoda";

#[test]
fn loads_skoda_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);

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
