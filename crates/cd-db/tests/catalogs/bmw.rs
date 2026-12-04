use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "bmw";

#[test]
fn bmw_has_sourced_engines_for_every_catalog_year() {
    let catalog = super::load(MAKE);
    for (model, year, expected) in [
        ("i3", 2017, &[125.0][..]),
        ("i3", 2018, &[125.0, 135.0][..]),
        ("i3", 2021, &[125.0, 135.0][..]),
        ("i4", 2023, &[210.0, 250.0, 400.0][..]),
        ("i4", 2024, &[210.0, 250.0, 295.0, 400.0][..]),
        ("i4", 2025, &[250.0, 295.0, 400.0][..]),
        ("iX", 2023, &[385.0, 455.0][..]),
        ("iX", 2025, &[385.0, 455.0][..]),
    ] {
        let mut ratings: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model
                    && entry.markets == [Market::Us]
                    && entry.fuel == Fuel::Electric
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        ratings.sort_by(f64::total_cmp);
        assert_eq!(ratings, expected, "{model} {year}");
    }
}

#[test]
fn bmw_engine_specifications_distinguish_outputs_and_years() {
    let catalog = super::load(MAKE);
    for (model, generation, market, fuel, displacement, year, expected) in [
        (
            "i5",
            "G60",
            Market::Us,
            Fuel::Electric,
            None,
            2024,
            &[250.0, 442.0][..],
        ),
        (
            "i5",
            "G60",
            Market::Us,
            Fuel::Electric,
            None,
            2025,
            &[250.0, 290.0, 442.0][..],
        ),
        (
            "i7",
            "G70",
            Market::Us,
            Fuel::Electric,
            None,
            2023,
            &[400.0][..],
        ),
        (
            "i7",
            "G70",
            Market::Us,
            Fuel::Electric,
            None,
            2025,
            &[335.0, 400.0, 485.0][..],
        ),
        (
            "X5",
            "G05/F95",
            Market::Us,
            Fuel::PetrolPlugInHybrid,
            Some(3.0),
            2023,
            &[290.0][..],
        ),
        (
            "X5",
            "G05/F95",
            Market::Us,
            Fuel::PetrolPlugInHybrid,
            Some(3.0),
            2024,
            &[360.0][..],
        ),
        (
            "5 Series Gran Turismo",
            "F07",
            Market::Us,
            Fuel::Petrol,
            Some(4.4),
            2010,
            &[298.0][..],
        ),
        (
            "5 Series Gran Turismo",
            "F07",
            Market::Us,
            Fuel::Petrol,
            Some(4.4),
            2016,
            &[332.0][..],
        ),
        (
            "5 Series",
            "G30/G31/F90",
            Market::Eu,
            Fuel::PetrolPlugInHybrid,
            Some(2.0),
            2019,
            &[185.0][..],
        ),
        (
            "5 Series",
            "G30/G31/F90",
            Market::Eu,
            Fuel::PetrolPlugInHybrid,
            Some(2.0),
            2021,
            &[215.0][..],
        ),
    ] {
        let mut outputs: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets == [market]
                    && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| {
                engine.displacement_l == displacement
                    && (engine.years.start..=engine.years.end).contains(&year)
            })
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        outputs.sort_by(f64::total_cmp);
        assert_eq!(outputs, expected, "{model} {market:?} {year}");
    }
    let z8 = catalog
        .entries
        .iter()
        .find(|entry| entry.model == "Z8" && entry.markets == [Market::Eu])
        .unwrap();
    let [engine] = z8.engines.as_slice() else {
        panic!("expected one EU Z8 engine");
    };
    assert_eq!(engine.displacement_l, Some(4.9));
    assert_eq!(engine.code.as_deref(), Some("S62B50"));
}

#[test]
fn loads_bmw_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "BMW");
    let mut i4: Vec<_> = catalog
        .entries
        .iter()
        .filter(|entry| entry.model == "i4" && entry.markets == [Market::Us])
        .flat_map(|entry| entry.engines.iter())
        .filter(|engine| (engine.years.start..=engine.years.end).contains(&2022))
        .filter_map(|engine| engine.power_kw)
        .collect();
    i4.sort_by(f64::total_cmp);
    assert_eq!(i4, [250.0, 400.0]);
    for (model, generation, fuel, code, kw, start) in [
        (
            "5 Series",
            "F07/F10/F10M/F11",
            Fuel::Diesel,
            "N57D30A",
            180.0,
            2009,
        ),
        ("iX1", "U11", Fuel::Electric, "HB0002N0", 230.0, 2022),
        ("iX1", "U11", Fuel::Electric, "HB0003N0", 150.0, 2023),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.generation == generation
                && entry.markets == [Market::Eu]
                && entry.fuel == fuel
                && entry.engines.iter().any(|engine| {
                    engine.code.as_deref() == Some(code)
                        && engine.power_kw == Some(kw)
                        && engine.years.start == start
                })
        }));
    }
    assert!(catalog.entries.iter().any(|entry| {
        entry.model == "M5"
            && entry.generation == "G90/G99"
            && entry.markets == [Market::Us]
            && entry.fuel == Fuel::PetrolPlugInHybrid
            && entry.engines.iter().any(|engine| {
                engine.code.as_deref() == Some("S68B44T0")
                    && engine.displacement_l == Some(4.4)
                    && engine.years.start == 2025
            })
    }));
    for fuel in [Fuel::Petrol, Fuel::Diesel] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "5 Series"
                && entry.generation == "F07/F10/F10M/F11"
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == fuel
                && entry.years.start == 2009
        }));
    }
    for (market, model, fuel) in [
        (Market::Eu, "iX1", Fuel::Electric),
        (Market::Us, "M5", Fuel::PetrolPlugInHybrid),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && entry.years.end == 2025
        }));
    }
}
