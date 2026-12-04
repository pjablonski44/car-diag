use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "volvo";

#[test]
fn volvo_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Volvo");
    for (market, model, fuel, year) in [
        (Market::Eu, "V60", Fuel::DieselPlugInHybrid, 2013),
        (Market::Eu, "V60 Cross Country", Fuel::DieselHybrid, 2022),
        (Market::Eu, "ES90", Fuel::Electric, 2025),
        (Market::Us, "S80", Fuel::Petrol, 2001),
        (Market::Us, "V60", Fuel::PetrolPlugInHybrid, 2024),
        (Market::Us, "EX40", Fuel::Electric, 2025),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
    let powers = |market, model, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        powers(Market::Us, "EX30", Fuel::Electric, 2025),
        vec![315.0]
    );
    assert_eq!(
        powers(Market::Us, "C40 Recharge", Fuel::Electric, 2023),
        vec![300.0]
    );
    assert!(powers(Market::Us, "C40 Recharge", Fuel::Electric, 2024).contains(&185.0));
    assert!(!catalog
        .entries
        .iter()
        .any(|entry| { entry.markets.contains(&Market::Us) && entry.model == "EC40" }));
    assert!(powers(Market::Eu, "V60", Fuel::DieselPlugInHybrid, 2018).contains(&212.0));
    assert!(powers(Market::Us, "V60", Fuel::PetrolPlugInHybrid, 2024).contains(&339.0));
    assert_eq!(
        powers(Market::Us, "XC40", Fuel::PetrolHybrid, 2023),
        [145.0, 184.0]
    );
    for year in 2024..=2025 {
        assert_eq!(
            powers(Market::Us, "XC40", Fuel::PetrolHybrid, year),
            [184.0]
        );
    }
    let v40_d3_codes = |year| {
        catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == "V40"
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == Fuel::Diesel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| {
                engine.power_kw == Some(110.0)
                    && (engine.years.start..=engine.years.end).contains(&year)
            })
            .filter_map(|engine| engine.code.as_deref())
            .collect::<Vec<_>>()
    };
    assert_eq!(v40_d3_codes(2014), ["D5204T6"]);
    assert_eq!(v40_d3_codes(2015), ["D5204T6", "D4204T9"]);
    assert_eq!(v40_d3_codes(2018), ["D4204T9", "D4204T16"]);
    assert_eq!(v40_d3_codes(2019), ["D4204T16"]);
    for (model, fuel, year, kw, code) in [
        ("S60", Fuel::Petrol, 2006, 191.0, "B5244T5"),
        ("S60", Fuel::Petrol, 2006, 220.0, "B5254T4"),
        ("S80", Fuel::Diesel, 2009, 100.0, "D4204T"),
        ("V70", Fuel::Diesel, 2009, 100.0, "D4204T"),
        ("S80", Fuel::Diesel, 2013, 100.0, "D5204T7"),
        ("V70", Fuel::Diesel, 2013, 100.0, "D5204T7"),
    ] {
        let codes: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.markets.contains(&Market::Eu) && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| {
                engine.power_kw == Some(kw)
                    && (engine.years.start..=engine.years.end).contains(&year)
            })
            .map(|engine| engine.code.as_deref())
            .collect();
        assert_eq!(codes, [Some(code)], "{model} {year} {kw} kW");
    }
}
