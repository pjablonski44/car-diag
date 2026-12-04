use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "kia";

#[test]
fn loads_kia_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Kia");
    for (model, generation, fuel, start, end) in [
        ("Ceed", "CD", Fuel::DieselHybrid, 2020, 2023),
        ("XCeed", "CD", Fuel::DieselHybrid, 2020, 2023),
        ("Sportage", "QL", Fuel::DieselHybrid, 2018, 2022),
        ("Sportage", "NQ5", Fuel::DieselHybrid, 2022, 2025),
        ("Optima", "JF", Fuel::PetrolPlugInHybrid, 2016, 2019),
        ("Ceed", "CD", Fuel::PetrolPlugInHybrid, 2020, 2024),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.generation == generation
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == fuel
                && entry.years.start == start
                && entry.years.end == end
        }));
    }
    for (generation, year) in [("ED", 2007), ("JD", 2012)] {
        for fuel in [Fuel::Petrol, Fuel::Diesel] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == "Ceed"
                    && entry.generation == generation
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == fuel
                    && entry.years.start == year
            }));
        }
    }
    for (market, model, fuel) in [
        (Market::Eu, "EV4", Fuel::Electric),
        (Market::Us, "Carnival", Fuel::PetrolHybrid),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && entry.years.end == 2025
        }));
    }
}

#[test]
fn kia_engine_variants_preserve_outputs_and_sourced_years() {
    let catalog = super::load(MAKE);
    for (market, model, generation, fuel, year, expected) in [
        (
            Market::Us,
            "EV6",
            "CV",
            Fuel::Electric,
            2024,
            &[125.0, 168.0, 239.0, 430.0][..],
        ),
        (
            Market::Us,
            "EV6",
            "CV",
            Fuel::Electric,
            2025,
            &[125.0, 168.0, 239.0, 448.0][..],
        ),
        (
            Market::Us,
            "EV9",
            "MV1",
            Fuel::Electric,
            2025,
            &[150.0, 160.0, 283.0][..],
        ),
        (
            Market::Us,
            "Soul EV",
            "PS derivative",
            Fuel::Electric,
            2019,
            &[81.4][..],
        ),
        (
            Market::Us,
            "K5",
            "DL3",
            Fuel::Petrol,
            2025,
            &[142.0, 216.0][..],
        ),
        (
            Market::Us,
            "Optima",
            "TF",
            Fuel::PetrolHybrid,
            2016,
            &[148.0][..],
        ),
        (
            Market::Us,
            "Sorento",
            "MQ4",
            Fuel::PetrolPlugInHybrid,
            2022,
            &[195.0][..],
        ),
        (
            Market::Eu,
            "PV5 Cargo",
            "First generation",
            Fuel::Electric,
            2025,
            &[89.0, 120.0][..],
        ),
        (
            Market::Eu,
            "Ceed",
            "CD",
            Fuel::PetrolPlugInHybrid,
            2022,
            &[104.0][..],
        ),
        (
            Market::Eu,
            "Ceed",
            "CD",
            Fuel::Diesel,
            2019,
            &[85.0, 100.0][..],
        ),
        (
            Market::Eu,
            "Ceed",
            "CD",
            Fuel::Diesel,
            2020,
            &[85.0, 100.0][..],
        ),
        (Market::Eu, "Ceed", "CD", Fuel::Diesel, 2021, &[85.0][..]),
    ] {
        let mut powers: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.markets == [market]
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        powers.sort_by(f64::total_cmp);
        assert_eq!(powers, expected, "{market:?} {model} {year}");
    }

    for (model, generation, fuel, year, power) in [
        ("Ceed", "ED", Fuel::Diesel, 2012, 85.0),
        ("Ceed", "ED", Fuel::Diesel, 2012, 94.0),
        ("Ceed", "ED", Fuel::Petrol, 2012, 92.0),
        ("Sportage", "QL", Fuel::Diesel, 2021, 85.0),
        ("Sportage", "QL", Fuel::Diesel, 2022, 85.0),
    ] {
        assert!(
            catalog.entries.iter().any(|entry| {
                entry.markets == [Market::Eu]
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
                    && entry.engines.iter().any(|engine| {
                        engine.power_kw == Some(power)
                            && (engine.years.start..=engine.years.end).contains(&year)
                    })
            }),
            "{model} {generation} {year} {power} kW"
        );
    }

    for fuel in [Fuel::Diesel, Fuel::Petrol] {
        for (model, generation, year, expected) in [
            ("Ceed", "ED", 2012, true),
            ("Ceed", "ED", 2013, false),
            ("Ceed", "JD", 2013, true),
            ("ProCeed", "ED", 2013, true),
        ] {
            assert_eq!(
                catalog.entries.iter().any(|entry| {
                    entry.markets == [Market::Eu]
                        && entry.model == model
                        && entry.generation == generation
                        && entry.fuel == fuel
                        && (entry.years.start..=entry.years.end).contains(&year)
                }),
                expected,
                "{model} {generation} {fuel:?} {year}"
            );
        }
    }

    let mut sorento: Vec<_> = catalog
        .entries
        .iter()
        .filter(|entry| {
            entry.markets == [Market::Us] && entry.model == "Sorento" && entry.generation == "BL"
        })
        .flat_map(|entry| entry.engines.iter())
        .filter(|engine| (engine.years.start..=engine.years.end).contains(&2007))
        .map(|engine| engine.displacement_l.unwrap())
        .collect();
    sorento.sort_by(f64::total_cmp);
    assert_eq!(sorento, [3.8]);
}
