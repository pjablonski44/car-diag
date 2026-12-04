use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "ram";

#[test]
fn loads_ram_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
