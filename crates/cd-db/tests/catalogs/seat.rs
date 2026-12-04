use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "seat";

#[test]
fn loads_seat_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);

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
