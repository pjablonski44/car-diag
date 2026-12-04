use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "audi";

#[test]
fn loads_audi_catalog() {
    let catalog = super::load(MAKE);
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
    let catalog = super::load(MAKE);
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
