use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "dacia";

#[test]
fn loads_dacia_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Dacia");
    assert!(catalog
        .entries
        .iter()
        .all(|entry| entry.markets == [Market::Eu]));
    for (model, fuel, year) in [
        ("Logan", Fuel::Petrol, 2004),
        ("Logan", Fuel::Petrol, 2025),
        ("Logan Express", Fuel::Diesel, 2012),
        ("Spring", Fuel::Electric, 2021),
        ("Bigster", Fuel::PetrolHybrid, 2025),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
}

#[test]
fn dacia_engine_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    let engines = |model, generation, fuel, year| {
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
    let powers = |model, generation, fuel, year| {
        let mut powers: Vec<_> = engines(model, generation, fuel, year)
            .iter()
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        powers.sort_by(f64::total_cmp);
        powers.dedup();
        powers
    };
    let first = "1. Generation";
    let third = "3. Generation";
    assert_eq!(powers("Logan", first, Fuel::Petrol, 2004), [55.0, 64.0]);
    assert_eq!(powers("Logan", first, Fuel::Petrol, 2013), [62.0]);
    assert_eq!(powers("Logan", first, Fuel::Diesel, 2013), [65.0]);
    assert_eq!(powers("Logan", first, Fuel::FlexFuel, 2013), [77.0]);
    assert!(engines("Logan", first, Fuel::Petrol, 2014).is_empty());
    assert_eq!(
        powers("Logan Express", first, Fuel::Diesel, 2009),
        [50.0, 63.0]
    );
    assert_eq!(powers("Logan Express", first, Fuel::Petrol, 2012), [62.0]);
    assert!(engines("Duster", third, Fuel::Petrol, 2024).is_empty());
    assert!(engines("Bigster", first, Fuel::Petrol, 2025).is_empty());
    assert_eq!(
        powers("Duster", third, Fuel::PetrolHybrid, 2024),
        [96.0, 104.0]
    );
    assert_eq!(
        powers("Duster", third, Fuel::PetrolHybrid, 2025),
        [96.0, 103.0, 104.0, 116.0]
    );
    assert_eq!(
        powers("Bigster", first, Fuel::PetrolHybrid, 2025),
        [96.0, 103.0, 116.0]
    );
    assert_eq!(powers("Duster", first, Fuel::FlexFuel, 2010), [77.0]);
    assert!(engines("Duster", first, Fuel::FlexFuel, 2012).is_empty());
    assert_eq!(powers("Spring", first, Fuel::Electric, 2022), [33.0]);
    assert_eq!(powers("Spring", first, Fuel::Electric, 2023), [33.0, 48.0]);
    assert_eq!(powers("Spring", first, Fuel::Electric, 2025), [33.0, 48.0]);
    let spring_codes: Vec<_> = engines("Spring", first, Fuel::Electric, 2024)
        .into_iter()
        .filter(|engine| engine.power_kw == Some(33.0))
        .map(|engine| engine.code.as_deref().unwrap())
        .collect();
    assert_eq!(spring_codes, ["4DB401", "4DB403"]);
}

#[test]
fn dacia_engine_codes_exclude_sales_names() {
    let catalog = super::load(MAKE);
    for entry in &catalog.entries {
        for code in entry
            .engines
            .iter()
            .filter_map(|engine| engine.code.as_deref())
        {
            let code_id = code.replace(' ', "");
            assert!(
                (3..=6).contains(&code_id.len())
                    && code_id.bytes().any(|c| c.is_ascii_digit())
                    && code_id
                        .bytes()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()),
                "{}: {code}",
                entry.model
            );
        }
    }
    for (model, expected) in [
        ("Bigster", &["H5F A6", "H5F E6", "H5P A2"][..]),
        ("Duster", &["H5F A6", "H4M C6", "H5F E6", "H5P A2"]),
        ("Jogger", &["H4M C6"]),
    ] {
        let codes = catalog
            .entries
            .iter()
            .filter(|entry| entry.model == model && entry.fuel == Fuel::PetrolHybrid)
            .flat_map(|entry| entry.engines.iter())
            .map(|engine| engine.code.as_deref().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(codes, expected);
    }
}
