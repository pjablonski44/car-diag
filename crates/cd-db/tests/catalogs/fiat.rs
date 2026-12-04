use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "fiat";

#[test]
fn loads_fiat_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Fiat");
    for (market, model, generation, fuel, year) in [
        (Market::Eu, "Punto", "199", Fuel::Diesel, 2005),
        (Market::Eu, "Grande Panda", "328", Fuel::Electric, 2025),
        (Market::Eu, "Scudo", "507", Fuel::Diesel, 2022),
        (Market::Us, "500e", "312", Fuel::Electric, 2013),
        (Market::Us, "500e", "F1A", Fuel::Electric, 2024),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.generation == generation
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
}

#[test]
fn fiat_powertrain_variants_cover_every_catalog_year() {
    use Fuel::{Cng, Diesel, Electric, Petrol, PetrolHybrid};
    use Market::{Eu, Us};

    let catalog = super::load(MAKE);
    assert!(catalog.entries.iter().all(|entry| entry.markets.len() == 1));

    let powers = |market, model: &str, fuel, year| {
        let mut powers: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect();
        powers.sort_by(f64::total_cmp);
        powers.dedup();
        powers
    };
    for (market, model, fuel, year, expected) in [
        (Us, "124 Spider", Petrol, 2020, &[119.0, 122.0][..]),
        (Eu, "124 Spider", Petrol, 2019, &[103.0]),
        (Eu, "124 Spider", Petrol, 2020, &[]),
        (Us, "500", Petrol, 2013, &[75.0, 101.0]),
        (Us, "500", Petrol, 2016, &[75.0, 101.0]),
        (Us, "500", Petrol, 2017, &[75.0]),
        (Us, "500", Petrol, 2018, &[101.0]),
        (Us, "500 Abarth", Petrol, 2014, &[119.0]),
        (Us, "500 Abarth", Petrol, 2015, &[117.0, 119.0]),
        (Us, "500X", Petrol, 2018, &[119.0, 134.0]),
        (Us, "500X", Petrol, 2019, &[132.0]),
        (Us, "500e", Electric, 2019, &[83.0]),
        (Us, "500e", Electric, 2020, &[]),
        (Us, "500e", Electric, 2024, &[87.0]),
        (Eu, "500e", Electric, 2023, &[70.0, 87.0]),
        (Eu, "500e", Electric, 2024, &[70.0, 87.0]),
        (Eu, "500e", Electric, 2025, &[70.0, 87.0]),
        (Eu, "600", Electric, 2025, &[115.0]),
        (Eu, "600", PetrolHybrid, 2025, &[81.0, 107.0]),
        (Eu, "Doblò", Diesel, 2005, &[62.0, 77.0, 88.0]),
        (Eu, "Doblò", Diesel, 2006, &[62.0, 77.0, 88.0]),
        (Eu, "Doblò", Diesel, 2024, &[75.0, 96.0]),
        (Eu, "Doblò", Petrol, 2024, &[81.0]),
        (Eu, "Doblò", Electric, 2024, &[100.0]),
        (Eu, "Grande Panda", Electric, 2025, &[83.0]),
        (Eu, "Grande Panda", Petrol, 2025, &[74.0]),
        (Eu, "Grande Panda", PetrolHybrid, 2025, &[81.0]),
        (Eu, "Ducato", Petrol, 2020, &[]),
        (Eu, "Ducato", Cng, 2009, &[100.0]),
        (Eu, "Ducato", Cng, 2020, &[100.0]),
        (Eu, "Ducato", Electric, 2023, &[90.0]),
        (Eu, "Ducato", Electric, 2024, &[200.0]),
        (Eu, "Pandina", PetrolHybrid, 2024, &[51.0]),
        (Eu, "Pandina", PetrolHybrid, 2025, &[48.0, 51.0]),
        (
            Eu,
            "Scudo",
            Diesel,
            2025,
            &[88.0, 106.0, 110.0, 130.0, 132.0],
        ),
        (Eu, "Scudo", Electric, 2025, &[100.0]),
        (Eu, "Seicento", Electric, 2002, &[30.0]),
        (Eu, "Ulysse", Electric, 2025, &[100.0]),
    ] {
        assert_eq!(
            powers(market, model, fuel, year),
            expected,
            "{model} {year}"
        );
    }
    for (market, model, generation, year, kw, displacement) in [
        (Eu, "Barchetta", "183", 2003, 96.0, 1.7),
        (Us, "500X", "334", 2018, 134.0, 2.4),
        (Us, "500X", "334", 2019, 132.0, 1.3),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.generation == generation
                && entry.markets == [market]
                && entry.fuel == Petrol
                && entry.engines.iter().any(|engine| {
                    engine.power_kw == Some(kw)
                        && engine.displacement_l == Some(displacement)
                        && (engine.years.start..=engine.years.end).contains(&year)
                })
        }));
    }
}
