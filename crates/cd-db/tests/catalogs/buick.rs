use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "buick";

#[test]
fn loads_buick_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Buick");
    for (model, fuel, year, displacement) in [
        ("Regal", Fuel::Petrol, 1997, 3.8),
        ("LaCrosse", Fuel::PetrolHybrid, 2018, 2.5),
        ("Enclave", Fuel::Petrol, 2025, 2.5),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets == [Market::Us]
                && entry.fuel == fuel
                && entry.engines.iter().any(|engine| {
                    engine.displacement_l == Some(displacement)
                        && (engine.years.start..=engine.years.end).contains(&year)
                })
        }));
    }
}

#[test]
fn buick_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);
    for entry in &catalog.entries {
        assert_eq!(entry.markets, [Market::Us]);
        for year in entry.years.start..=entry.years.end {
            assert!(
                entry
                    .engines
                    .iter()
                    .any(|engine| (engine.years.start..=engine.years.end).contains(&year)),
                "{} {} {:?} {year}",
                entry.model,
                entry.generation,
                entry.fuel,
            );
        }
    }

    let variants = |model: &str, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(|entry| entry.model == model && entry.fuel == fuel)
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .map(|engine| {
                (
                    engine.code.as_deref(),
                    engine.displacement_l,
                    engine.power_kw.unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    use Fuel::{FlexFuel, Petrol, PetrolHybrid};
    assert_eq!(
        variants("Century", Petrol, 1997),
        [(Some("L82"), Some(3.1), 119.0)]
    );
    for (year, ls_kw) in [(1997, 145.0), (1999, 149.0)] {
        assert_eq!(
            variants("Regal", Petrol, year),
            [
                (Some("L36"), Some(3.8), ls_kw),
                (Some("L67"), Some(3.8), 179.0)
            ]
        );
    }
    for (year, code, litres, kw) in [
        (2008, "LY7", 3.6, 205.0),
        (2009, "LLT", 3.6, 215.0),
        (2018, "LFY", 3.6, 231.0),
        (2025, "LK0", 2.5, 245.0),
    ] {
        assert_eq!(
            variants("Enclave", Petrol, year),
            [(Some(code), Some(litres), kw)]
        );
    }
    assert_eq!(
        variants("Riviera", Petrol, 1998),
        [(Some("L67"), Some(3.8), 179.0)]
    );
    assert_eq!(
        variants("Encore", Petrol, 2021),
        [
            (Some("LUV"), Some(1.4), 103.0),
            (Some("LE2"), Some(1.4), 116.0)
        ]
    );
    for model in ["Envista", "Encore GX"] {
        assert_eq!(
            variants(model, FlexFuel, 2025),
            [(Some("LBP"), Some(1.2), 102.0)]
        );
        assert!(variants(model, FlexFuel, 2024).is_empty());
    }
    assert!(variants("Envista", Petrol, 2025).is_empty());
    assert_eq!(
        variants("Encore GX", Petrol, 2025),
        [(Some("L3T"), Some(1.3), 116.0)]
    );
    assert_eq!(
        variants("LaCrosse", Petrol, 2010)
            .into_iter()
            .filter(|spec| spec.1 == Some(3.0))
            .collect::<Vec<_>>(),
        [
            (Some("LF1"), Some(3.0), 190.0),
            (Some("LF1"), Some(3.0), 188.0)
        ]
    );
    assert_eq!(
        variants("LaCrosse", PetrolHybrid, 2016),
        [(Some("LUK"), Some(2.4), 136.0)]
    );
    assert_eq!(
        variants("LaCrosse", PetrolHybrid, 2018),
        [(Some("LHN"), Some(2.5), 145.0)]
    );
    assert_eq!(
        variants("Terraza", Petrol, 2006),
        [
            (Some("LX9"), Some(3.5), 146.0),
            (Some("LX9"), Some(3.5), 150.0),
            (Some("LZ9"), Some(3.9), 179.0),
        ]
    );
    assert!(variants("Terraza", Petrol, 2008).is_empty());
}
