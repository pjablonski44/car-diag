use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "renault";

#[test]
fn loads_renault_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
