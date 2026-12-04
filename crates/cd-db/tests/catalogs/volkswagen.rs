use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "volkswagen";

#[test]
fn volkswagen_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    for (model, fuel, year, expected) in [
        ("ABT e-Transporter", Fuel::Electric, 2020, &[83.0][..]),
        (
            "Caravelle",
            Fuel::Electric,
            2025,
            &[100.0, 160.0, 210.0][..],
        ),
        (
            "Transporter",
            Fuel::Electric,
            2025,
            &[85.0, 100.0, 160.0, 210.0][..],
        ),
        ("e-Golf", Fuel::Electric, 2017, &[85.0, 100.0][..]),
        ("XL1", Fuel::DieselPlugInHybrid, 2014, &[51.0][..]),
    ] {
        let mut outputs: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.markets == [Market::Eu] && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect();
        outputs.sort_by(f64::total_cmp);
        assert_eq!(outputs, expected, "{model} {year}");
    }
}

#[test]
fn loads_volkswagen_catalog() {
    let catalog = super::load(MAKE);
    for (market, model, fuel) in [
        (Market::Eu, "Tayron", Fuel::PetrolPlugInHybrid),
        (Market::Us, "ID. Buzz", Fuel::Electric),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && entry.years.end == 2025
        }));
    }
    assert_eq!(catalog.make, "Volkswagen");
    let us_engines = |model, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(move |entry| {
                entry.model == model && entry.markets == [Market::Us] && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(move |engine| (engine.years.start..=engine.years.end).contains(&year))
    };
    assert!(us_engines("CC", Fuel::Petrol, 2016).any(|engine| engine.displacement_l == Some(3.6)));
    assert_eq!(
        us_engines("CC", Fuel::Petrol, 2017)
            .filter_map(|engine| engine.displacement_l)
            .collect::<Vec<_>>(),
        [2.0]
    );
    for (model, year, ratings) in [
        ("e-Golf", 2016, &[85.0][..]),
        ("e-Golf", 2017, &[100.0][..]),
        ("ID.4", 2023, &[150.0, 220.0][..]),
        ("ID.4", 2025, &[150.0, 210.0, 250.0][..]),
        ("ID. Buzz", 2025, &[210.0, 250.0][..]),
    ] {
        let mut power: Vec<_> = us_engines(model, Fuel::Electric, year)
            .filter_map(|engine| engine.power_kw)
            .collect();
        power.sort_by(f64::total_cmp);
        assert_eq!(power, ratings, "{model} {year}");
    }
    assert!(catalog.entries.iter().any(|entry| {
        entry.model == "Jetta GLI"
            && entry.markets.contains(&Market::Us)
            && entry.engines.iter().any(|engine| {
                engine.displacement_l == Some(2.0)
                    && (engine.years.start..=engine.years.end).contains(&2020)
            })
    }));
}

#[test]
fn volkswagen_catalog_covers_2020_us_jetta_gli() {
    let catalog = super::load(MAKE);
    assert!(catalog.entries.iter().any(|entry| {
        entry.model == "Jetta GLI"
            && entry.generation == "Mk7"
            && entry.markets.contains(&Market::Us)
            && entry.fuel == Fuel::Petrol
            && (entry.years.start..=entry.years.end).contains(&2020)
    }));
}

#[test]
fn volkswagen_catalog_covers_eu_golf_plus_and_sportsvan() {
    let catalog = super::load(MAKE);
    for (model, first, last) in [("Golf Plus", 2005, 2014), ("Golf Sportsvan", 2014, 2020)] {
        for fuel in [Fuel::Petrol, Fuel::Diesel] {
            assert!(catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == fuel
                    && entry.years.start <= first
                    && entry.years.end >= last
            }));
        }
    }
}

#[test]
fn volkswagen_catalog_uses_period_eu_cc_names() {
    let catalog = super::load(MAKE);
    for (model, first, last) in [("Passat CC", 2008, 2011), ("CC", 2012, 2016)] {
        for fuel in [Fuel::Petrol, Fuel::Diesel] {
            let ranges: Vec<_> = catalog
                .entries
                .iter()
                .filter(|entry| {
                    entry.model == model
                        && entry.markets.contains(&Market::Eu)
                        && entry.fuel == fuel
                })
                .map(|entry| (entry.years.start, entry.years.end))
                .collect();
            assert_eq!(ranges, [(first, last)]);
        }
    }
}
