use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "suzuki";

#[test]
fn loads_suzuki_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Suzuki");
    for power in [106.0, 128.0, 135.0] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "e Vitara"
                && entry.markets == [Market::Eu]
                && entry.fuel == Fuel::Electric
                && entry
                    .engines
                    .iter()
                    .any(|engine| engine.power_kw == Some(power) && engine.years.start == 2025)
        }));
    }
    assert!(catalog.entries.iter().any(|entry| {
        entry.model == "Swift"
            && entry.markets == [Market::Us]
            && entry.engines.iter().any(|engine| {
                engine.displacement_l == Some(1.3)
                    && (engine.years.start..=engine.years.end).contains(&1999)
            })
    }));
}

#[test]
fn suzuki_powertrain_variants_cover_every_catalog_year() {
    use Fuel::{Diesel, Petrol, PetrolHybrid, PetrolPlugInHybrid};

    let catalog = super::load(MAKE);

    let specs = |model: &str, market, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(|entry| entry.model == model && entry.markets == [market] && entry.fuel == fuel)
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .map(|engine| {
                (
                    engine.code.as_deref(),
                    engine.displacement_l,
                    engine.power_kw,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        specs("Swift", Market::Eu, Diesel, 2005),
        [(None, Some(1.2), Some(51.0))]
    );
    assert!(specs("Swift", Market::Us, Diesel, 2005).is_empty());
    assert!(specs("Swift", Market::Eu, Petrol, 2012).contains(&(
        Some("M16A"),
        Some(1.6),
        Some(100.0),
    )));
    assert!(specs("Swift", Market::Eu, PetrolHybrid, 2024).contains(&(
        Some("K14D"),
        Some(1.4),
        Some(95.0),
    )));
    assert_eq!(
        specs("Swace", Market::Eu, PetrolHybrid, 2023),
        [
            (Some("2ZR-FXE"), Some(1.8), Some(90.0)),
            (Some("2ZR-FXE"), Some(1.8), Some(103.0)),
        ]
    );
    assert_eq!(
        specs("Across", Market::Eu, PetrolPlugInHybrid, 2025),
        [(Some("A25A-FXS"), Some(2.5), Some(225.0))]
    );
    assert_eq!(
        specs("S-Cross", Market::Eu, PetrolHybrid, 2021),
        [(Some("K14D"), Some(1.4), Some(95.0))]
    );
    assert_eq!(
        specs("SX4", Market::Eu, Diesel, 2014),
        [
            (None, Some(2.0), Some(99.0)),
            (Some("D16AA"), Some(1.6), Some(88.0)),
        ]
    );
    assert_eq!(
        specs("Liana", Market::Eu, Petrol, 2001),
        [(None, Some(1.3), Some(66.0)), (None, Some(1.6), Some(76.0))]
    );
    assert_eq!(
        specs("Liana", Market::Eu, Petrol, 2008),
        [(None, Some(1.6), Some(79.0))]
    );
    assert_eq!(
        specs("Liana", Market::Eu, Diesel, 2007),
        [(None, Some(1.4), Some(66.0))]
    );
    assert!(specs("Liana", Market::Eu, Diesel, 2008).is_empty());
    assert!(specs("Ignis", Market::Eu, Petrol, 2006).contains(&(None, Some(1.5), Some(80.0))));
    assert!(!specs("Ignis", Market::Eu, Petrol, 2007).contains(&(None, Some(1.5), Some(80.0))));
    assert_eq!(
        specs("Grand Vitara XL-7", Market::Eu, Petrol, 2004),
        [
            (None, Some(2.7), Some(127.0)),
            (None, Some(2.7), Some(135.0))
        ]
    );
    for year in 2005..=2006 {
        assert_eq!(
            specs("Grand Vitara XL-7", Market::Eu, Petrol, year),
            [
                (None, Some(2.7), Some(127.0)),
                (None, Some(2.7), Some(135.0))
            ],
            "{year}"
        );
    }
    assert_eq!(
        specs("Grand Vitara XL-7", Market::Eu, Diesel, 2006),
        [(None, Some(2.0), Some(80.0))]
    );
    assert!(specs("Grand Vitara XL-7", Market::Eu, Diesel, 2003).is_empty());
    assert!(specs("Grand Vitara XL-7", Market::Us, Petrol, 2004).is_empty());
    assert_eq!(
        specs("Esteem", Market::Us, Petrol, 1997),
        [(None, Some(1.6), Some(73.0))]
    );
    assert_eq!(
        specs("Esteem", Market::Us, Petrol, 1998),
        [(None, Some(1.6), Some(71.0))]
    );
    assert!(specs("Esteem", Market::Us, Petrol, 1999)
        .iter()
        .all(|spec| spec.1 != Some(2.0)));
    assert_eq!(
        specs("SX4", Market::Us, Petrol, 2010),
        [
            (None, Some(2.0), Some(110.0)),
            (None, Some(2.0), Some(112.0))
        ]
    );
}
