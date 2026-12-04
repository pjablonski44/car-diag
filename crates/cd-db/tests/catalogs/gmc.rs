use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "gmc";

#[test]
fn loads_gmc_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);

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
    assert!(acadia
        .iter()
        .any(|engine| { engine.code.as_deref() == Some("LGX") && engine.power_kw == Some(231.0) }));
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
