use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "jeep";

#[test]
fn loads_jeep_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Jeep");
    for (market, model, fuel, year) in [
        (Market::Eu, "Avenger", Fuel::PetrolHybrid, 2025),
        (Market::Eu, "Wrangler", Fuel::PetrolPlugInHybrid, 2021),
        (Market::Us, "Wagoneer S", Fuel::Electric, 2024),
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
fn jeep_engine_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    let engines = |market, model: &str, generation: &str, fuel, year| {
        catalog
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
            .collect::<Vec<_>>()
    };
    for (model, generation, year, fuel, litres, code, kw) in [
        (
            "Compass",
            "MK",
            2017,
            Fuel::Petrol,
            2.4,
            "World Gas Engine",
            128.0,
        ),
        (
            "Compass",
            "MP",
            2017,
            Fuel::Petrol,
            2.4,
            "Tigershark MultiAir2",
            134.0,
        ),
        (
            "Commander",
            "XK",
            2007,
            Fuel::FlexFuel,
            4.7,
            "PowerTech",
            175.0,
        ),
        (
            "Commander",
            "XK",
            2008,
            Fuel::FlexFuel,
            4.7,
            "PowerTech dual-plug",
            227.0,
        ),
        (
            "Grand Cherokee",
            "WK",
            2008,
            Fuel::Diesel,
            3.0,
            "OM642",
            160.0,
        ),
        (
            "Grand Cherokee",
            "WK2",
            2016,
            Fuel::Diesel,
            3.0,
            "EcoDiesel",
            179.0,
        ),
        (
            "Grand Cherokee",
            "WK2",
            2018,
            Fuel::Diesel,
            3.0,
            "EcoDiesel",
            179.0,
        ),
        (
            "Grand Cherokee",
            "WK2",
            2019,
            Fuel::Diesel,
            3.0,
            "EcoDiesel",
            179.0,
        ),
        (
            "Gladiator",
            "JT",
            2021,
            Fuel::Diesel,
            3.0,
            "EcoDiesel Gen 3",
            194.0,
        ),
        (
            "Wrangler",
            "JL",
            2023,
            Fuel::Diesel,
            3.0,
            "EcoDiesel Gen 3",
            194.0,
        ),
        (
            "Grand Wagoneer",
            "WS",
            2024,
            Fuel::Petrol,
            3.0,
            "Hurricane HO",
            380.0,
        ),
        (
            "Grand Wagoneer",
            "WS",
            2025,
            Fuel::Petrol,
            3.0,
            "Hurricane HO",
            403.0,
        ),
    ] {
        assert!(
            engines(Market::Us, model, generation, fuel, year)
                .iter()
                .any(|e| e.displacement_l == Some(litres)
                    && if code == "OM642" {
                        e.code.as_deref() == Some(code)
                    } else {
                        e.code.is_none()
                            && e.source.iter().any(|s| {
                                s.note
                                    .strip_prefix(code)
                                    .is_some_and(|note| note.starts_with(':'))
                            })
                    }
                    && e.power_kw == Some(kw)),
            "{model} {generation} {year} {code}"
        );
    }

    for (model, generation, year) in [
        ("Grand Cherokee", "WK", 2009),
        ("Grand Cherokee", "WK2", 2017),
        ("Grand Cherokee", "WK2", 2020),
        ("Gladiator", "JT", 2020),
        ("Gladiator", "JT", 2024),
        ("Wrangler", "JL", 2024),
    ] {
        assert!(
            engines(Market::Us, model, generation, Fuel::Diesel, year).is_empty(),
            "{model} {generation} {year}"
        );
    }
    for (model, generation, year, litres) in [
        ("Commander", "XK", 2009, 4.7),
        ("Grand Cherokee", "WK", 2009, 4.7),
        ("Cherokee", "KL", 2022, 2.4),
        ("Grand Wagoneer", "WS", 2024, 6.4),
    ] {
        assert!(
            engines(Market::Us, model, generation, Fuel::Petrol, year)
                .iter()
                .all(|e| e.displacement_l != Some(litres)),
            "{model} {year}"
        );
    }

    for (market, model, generation, fuel, year, expected) in [
        (
            Market::Eu,
            "Avenger",
            "1. Generation",
            Fuel::PetrolHybrid,
            2025,
            &[107.0][..],
        ),
        (
            Market::Eu,
            "Wrangler",
            "JL",
            Fuel::PetrolPlugInHybrid,
            2021,
            &[280.0][..],
        ),
        (
            Market::Us,
            "Wrangler",
            "JL",
            Fuel::PetrolPlugInHybrid,
            2025,
            &[280.0][..],
        ),
        (
            Market::Us,
            "Grand Cherokee",
            "WL",
            Fuel::PetrolPlugInHybrid,
            2025,
            &[280.0][..],
        ),
        (
            Market::Us,
            "Wagoneer S",
            "KM",
            Fuel::Electric,
            2024,
            &[447.0][..],
        ),
        (
            Market::Us,
            "Wagoneer S",
            "KM",
            Fuel::Electric,
            2025,
            &[373.0, 447.0][..],
        ),
    ] {
        let mut outputs: Vec<_> = engines(market, model, generation, fuel, year)
            .iter()
            .filter_map(|e| e.power_kw)
            .collect();
        outputs.sort_by(f64::total_cmp);
        outputs.dedup();
        assert_eq!(outputs, expected, "{model} {year}");
    }
}
