use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "peugeot";

#[test]
fn loads_peugeot_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Peugeot");
    assert!(catalog
        .entries
        .iter()
        .all(|entry| entry.markets == [Market::Eu]));
    for (model, fuel, year) in [
        ("106", Fuel::Electric, 2003),
        ("3008", Fuel::DieselHybrid, 2012),
        ("3008", Fuel::PetrolPlugInHybrid, 2022),
        ("408", Fuel::Electric, 2025),
        ("Bipper", Fuel::Diesel, 2008),
        ("Bipper", Fuel::Petrol, 2008),
        ("Expert", Fuel::Electric, 2020),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
}

#[test]
fn peugeot_engine_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    let variants = |model, generation, fuel, year| {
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
    for (model, generation, year, expected) in [
        ("106", "1. Generation", 2003, &[20.0][..]),
        ("208", "2. Generation", 2019, &[100.0][..]),
        ("208", "2. Generation", 2024, &[100.0, 115.0][..]),
        ("3008", "3. Generation", 2024, &[157.0][..]),
        ("3008", "3. Generation", 2025, &[157.0, 170.0, 239.0][..]),
        ("Boxer", "2. Generation", 2023, &[90.0][..]),
        ("Boxer", "2. Generation", 2024, &[205.0][..]),
    ] {
        let mut powers: Vec<_> = variants(model, generation, Fuel::Electric, year)
            .iter()
            .map(|engine| {
                assert!(engine.displacement_l.is_none());
                engine.power_kw.unwrap()
            })
            .collect();
        powers.sort_by(f64::total_cmp);
        assert_eq!(powers, expected, "{model} {year}");
    }
    for (model, year) in [("3008", 2011), ("508", 2012)] {
        let hybrid = variants(model, "1. Generation", Fuel::DieselHybrid, year);
        assert_eq!(hybrid.len(), 1);
        assert_eq!(hybrid[0].displacement_l, Some(2.0));
        assert_eq!(hybrid[0].power_kw, Some(147.0));
    }
    for year in [2021, 2025] {
        assert!(
            variants("508", "2. Generation", Fuel::PetrolPlugInHybrid, year)
                .iter()
                .any(|engine| engine.displacement_l == Some(1.6) && engine.power_kw == Some(265.0))
        );
    }
    for (fuel, power) in [(Fuel::Diesel, 50.0), (Fuel::Petrol, 54.0)] {
        assert!(variants("Bipper", "1. Generation", fuel, 2008)
            .iter()
            .any(|engine| engine.displacement_l == Some(1.4) && engine.power_kw == Some(power)));
    }
    for (year, expected) in [
        (2013, &[115.0, 147.0][..]),
        (2014, &[115.0, 147.0, 199.0][..]),
    ] {
        let mut powers: Vec<_> = variants("RCZ", "1. Generation", Fuel::Petrol, year)
            .iter()
            .filter(|engine| engine.displacement_l == Some(1.6))
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        powers.sort_by(f64::total_cmp);
        assert_eq!(powers, expected, "{year}");
    }
}
