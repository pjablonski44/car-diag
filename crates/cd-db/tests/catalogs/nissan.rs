use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "nissan";

#[test]
fn nissan_engine_variants_preserve_outputs_and_sourced_years() {
    let catalog = super::load(MAKE);

    let variants = |market, model, generation, fuel, year| {
        let mut rows: Vec<_> = catalog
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
            .map(|engine| (engine.displacement_l, engine.power_kw))
            .collect();
        rows.sort_by(|a, b| a.partial_cmp(b).unwrap());
        rows
    };
    for (market, model, generation, year, expected) in [
        (
            Market::Us,
            "Ariya",
            "FE0",
            2025,
            &[160.0, 178.0, 250.0, 290.0][..],
        ),
        (Market::Us, "Leaf", "ZE1", 2018, &[110.0][..]),
        (Market::Us, "Leaf", "ZE1", 2025, &[110.0, 160.0][..]),
        (Market::Eu, "Micra", "K15", 2025, &[90.0, 110.0][..]),
        (
            Market::Eu,
            "Interstar",
            "NDA/NDB/NDC",
            2025,
            &[96.0, 105.0][..],
        ),
        (Market::Eu, "Leaf", "ZE0", 2018, &[80.0][..]),
    ] {
        let actual: Vec<_> = variants(market, model, generation, Fuel::Electric, year)
            .into_iter()
            .map(|(displacement, power)| {
                assert_eq!(displacement, None);
                power.unwrap()
            })
            .collect();
        assert_eq!(actual, expected, "{market:?} {model} {year}");
    }
    assert_eq!(
        variants(Market::Us, "200SX", "B14 coupe", Fuel::Petrol, 1996),
        [(Some(1.6), Some(86.0)), (Some(2.0), Some(104.0))]
    );
    assert_eq!(
        variants(Market::Us, "Sentra", "B14", Fuel::Petrol, 1996),
        [(Some(1.6), Some(86.0))]
    );
    assert_eq!(
        variants(Market::Us, "Versa", "C11", Fuel::Petrol, 2012),
        [(Some(1.8), Some(91.0))]
    );
    assert_eq!(
        variants(Market::Us, "Versa", "N17", Fuel::Petrol, 2012),
        [(Some(1.6), None)]
    );
    assert_eq!(
        variants(Market::Us, "Pathfinder", "R50", Fuel::Petrol, 2002),
        [(Some(3.5), None)]
    );
    assert_eq!(
        variants(Market::Us, "Pathfinder", "R52", Fuel::PetrolHybrid, 2014),
        [(Some(2.5), Some(186.0))]
    );
    assert_eq!(
        variants(Market::Us, "Pathfinder", "R52", Fuel::PetrolHybrid, 2015),
        [(Some(2.5), None)]
    );
    assert_eq!(
        variants(Market::Us, "GT-R", "R35", Fuel::Petrol, 2024),
        [(Some(3.8), Some(421.0)), (Some(3.8), Some(447.0))]
    );
}

#[test]
fn loads_nissan_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Nissan");
    for (market, model, generation, fuel, start, end) in [
        (Market::Us, "370Z", "Z34", Fuel::Petrol, 2009, 2020),
        (
            Market::Us,
            "Pathfinder",
            "R52",
            Fuel::PetrolHybrid,
            2014,
            2015,
        ),
        (Market::Eu, "Micra", "K15", Fuel::Electric, 2025, 2025),
        (
            Market::Eu,
            "Interstar",
            "NDA/NDB/NDC",
            Fuel::Electric,
            2024,
            2025,
        ),
        (Market::Eu, "NV400", "M*", Fuel::Diesel, 2011, 2022),
        (Market::Eu, "NV200", "M20M/M20N", Fuel::Diesel, 2009, 2020),
        (Market::Eu, "NV200", "M20M/M20N", Fuel::Petrol, 2009, 2019),
        (Market::Eu, "Leaf", "ZE0", Fuel::Electric, 2012, 2018),
        (Market::Eu, "Note", "E12", Fuel::Petrol, 2013, 2017),
    ] {
        assert!(
            catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets.contains(&market)
                    && entry.fuel == fuel
                    && entry.years.start == start
                    && entry.years.end == end
            }),
            "missing {market:?} {model} {generation} {fuel:?} ({start}–{end})"
        );
    }
    assert!(
        !catalog.entries.iter().any(|entry| {
            entry.model == "370Z"
                && entry.markets.contains(&Market::Us)
                && entry.fuel == Fuel::Petrol
                && (entry.years.start..=entry.years.end).contains(&2021)
        }),
        "unexpected US 370Z for 2021"
    );
    for (model, generation, fuel, year) in [
        ("NV200", "M20M/M20N", Fuel::Diesel, 2009),
        ("NV200", "M20M/M20N", Fuel::Petrol, 2009),
        ("NV400", "M*", Fuel::Diesel, 2011),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.generation == generation
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == fuel
                && entry.years.start == year
        }));
    }
    for (market, model, fuel) in [
        (Market::Eu, "Qashqai", Fuel::PetrolHybrid),
        (Market::Us, "Ariya", Fuel::Electric),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && entry.years.end == 2025
        }));
    }
}
