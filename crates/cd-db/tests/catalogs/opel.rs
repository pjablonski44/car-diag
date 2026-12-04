use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "opel";

#[test]
fn opel_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Opel");
    assert!(catalog
        .entries
        .iter()
        .all(|entry| entry.markets == [Market::Eu]));
    for entry in &catalog.entries {
        for year in entry.years.start..=entry.years.end {
            assert!(
                entry
                    .engines
                    .iter()
                    .any(|engine| { (engine.years.start..=engine.years.end).contains(&year) }),
                "{} {} {:?} {year}",
                entry.model,
                entry.generation,
                entry.fuel
            );
        }
        if entry.fuel == Fuel::Petrol {
            assert!(entry
                .engines
                .iter()
                .flat_map(|engine| &engine.source)
                .all(|source| !["LPG", "E85", "Autogas", "Benzinbetrieb", "CNG"]
                    .iter()
                    .any(|marker| source.note.contains(marker))));
        }
    }
    for (model, generation, fuel, year) in [
        ("Astra", "H", Fuel::Petrol, 2004),
        ("Astra", "H", Fuel::Diesel, 2004),
        ("Movano", "B", Fuel::Diesel, 2010),
        ("Ampera", "1. Generation", Fuel::PetrolPlugInHybrid, 2012),
        ("Ampera-e", "1. Generation", Fuel::Electric, 2017),
        ("Grandland", "2. Generation", Fuel::Electric, 2025),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.generation == generation
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
    let powers = |model: &str, generation: &str, fuel, year| {
        let mut ratings: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.generation == generation && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect();
        ratings.sort_by(f64::total_cmp);
        ratings.dedup();
        ratings
    };
    assert_eq!(powers("Corsa", "F", Fuel::Electric, 2022), [100.0]);
    assert_eq!(powers("Corsa", "F", Fuel::Electric, 2023), [100.0, 115.0]);
    assert_eq!(
        powers("Grandland", "2. Generation", Fuel::Electric, 2024),
        [157.0]
    );
    assert_eq!(
        powers("Grandland", "2. Generation", Fuel::Electric, 2025),
        [157.0, 170.0, 239.0]
    );
    assert_eq!(powers("Vivaro", "C", Fuel::HydrogenFuelCell, 2021), [100.0]);
    assert_eq!(
        powers("Frontera", "3. Generation", Fuel::Electric, 2024),
        [83.0]
    );
    assert_eq!(powers("Vectra", "C", Fuel::Petrol, 2002), [108.0]);
    for (model, generation, year, code) in [
        ("Vivaro", "C", 2020, None),
        ("Vivaro", "C", 2021, None),
        ("Vivaro", "C", 2022, Some("ZK01")),
        ("Zafira Life", "V", 2020, None),
        ("Zafira Life", "V", 2021, Some("ZK01")),
        ("Zafira Life", "V", 2022, Some("ZK01")),
        ("Zafira Life", "V", 2023, None),
    ] {
        let codes: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.fuel == Fuel::Electric
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| {
                engine.power_kw == Some(100.0)
                    && (engine.years.start..=engine.years.end).contains(&year)
            })
            .map(|engine| engine.code.as_deref())
            .collect();
        assert_eq!(codes, [code], "{model} {year}");
    }
    assert!(catalog.entries.iter().any(|entry| {
        entry.model == "Corsa"
            && entry.generation == "D"
            && entry.fuel == Fuel::Diesel
            && entry.engines.iter().any(|engine| {
                engine.code.as_deref() == Some("Z13DTJ")
                    && engine.power_kw == Some(55.0)
                    && (engine.years.start..=engine.years.end).contains(&2010)
            })
    }));

    for (model, generation, fuel, year, code, litres, kw) in [
        ("Astra", "G", Fuel::Petrol, 2009, None, 1.4, 66.0),
        ("Astra", "H", Fuel::Petrol, 2004, Some("Z16XEP"), 1.6, 77.0),
        ("Astra", "H", Fuel::Diesel, 2004, Some("Z17DTH"), 1.7, 74.0),
        ("Astra", "K", Fuel::Cng, 2017, Some("LFE"), 1.4, 81.0),
        (
            "Insignia",
            "A",
            Fuel::FlexFuel,
            2011,
            Some("A20NHT"),
            2.0,
            162.0,
        ),
        ("Movano", "B", Fuel::Diesel, 2010, None, 2.3, 107.0),
        (
            "Grandland",
            "2. Generation",
            Fuel::PetrolPlugInHybrid,
            2025,
            Some("5G11"),
            1.6,
            143.0,
        ),
    ] {
        assert!(
            catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
                    && entry.engines.iter().any(|engine| {
                        engine.code.as_deref() == code
                            && engine.displacement_l == Some(litres)
                            && engine.power_kw == Some(kw)
                            && (engine.years.start..=engine.years.end).contains(&year)
                    })
            }),
            "{model} {generation} {fuel:?} {year} {kw} kW"
        );
    }
}
