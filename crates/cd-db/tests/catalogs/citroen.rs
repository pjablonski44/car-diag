use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "citroen";

#[test]
fn loads_citroen_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);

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
