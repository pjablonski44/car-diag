use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "toyota";

#[test]
fn loads_toyota_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
