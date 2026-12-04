use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "honda";

#[test]
fn honda_catalog_covers_1997_us_prelude() {
    let catalog = super::load(MAKE);
    assert!(catalog.entries.iter().any(|entry| {
        entry.model == "Prelude"
            && entry.generation == "Fifth generation"
            && entry.markets.contains(&Market::Us)
            && entry.fuel == Fuel::Petrol
            && entry.years.start == 1997
    }));
}

#[test]
fn honda_us_prelude_sportshift_output_increases_in_1999() {
    let catalog = super::load(MAKE);
    let prelude = catalog
        .entries
        .iter()
        .find(|entry| {
            entry.model == "Prelude"
                && entry.generation == "Fifth generation"
                && entry.markets == [Market::Us]
                && entry.fuel == Fuel::Petrol
        })
        .unwrap();
    for year in 1997..=2001 {
        let mut outputs: Vec<_> = prelude
            .engines
            .iter()
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        outputs.sort_by(f64::total_cmp);
        let expected = if year < 1999 {
            [142.0, 145.0]
        } else {
            [145.0, 149.0]
        };
        assert_eq!(outputs, expected, "MY{year}");
    }
}

#[test]
fn honda_catalog_covers_eu_civic_hybrid_and_type_r() {
    let catalog = super::load(MAKE);
    for (generation, fuel, first, last) in [
        ("8. Generation", Fuel::PetrolHybrid, 2006, 2011),
        ("11. Generation", Fuel::Petrol, 2023, 2025),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Civic"
                && entry.generation == generation
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == fuel
                && entry.years.start == first
                && entry.years.end == last
        }));
    }
}

#[test]
fn honda_eu_engine_variants_use_adac_displacement_and_output() {
    let catalog = super::load(MAKE);
    for (model, generation, fuel, displacement, expected) in [
        (
            "Civic",
            "8. Generation",
            Fuel::Petrol,
            1.3,
            &[("L13A7", 61.0, 2005, 2008), ("L13Z1", 73.0, 2009, 2011)][..],
        ),
        (
            "Civic",
            "9. Generation",
            Fuel::Petrol,
            1.3,
            &[("L13Z4", 73.0, 2012, 2017)][..],
        ),
        (
            "Civic",
            "10. Generation",
            Fuel::Petrol,
            1.0,
            &[("P10A2", 95.0, 2017, 2018), ("P10A2", 93.0, 2018, 2022)][..],
        ),
        (
            "CR-V",
            "3. Generation",
            Fuel::Diesel,
            2.2,
            &[("N22A2", 103.0, 2007, 2010), ("N22B4", 110.0, 2010, 2012)][..],
        ),
        (
            "CR-Z",
            "1. Generation",
            Fuel::PetrolHybrid,
            1.5,
            &[("LEA1", 91.0, 2010, 2012), ("LEA3", 101.0, 2013, 2013)][..],
        ),
        (
            "Jazz",
            "2. Generation",
            Fuel::Petrol,
            1.3,
            &[("L13A1", 61.0, 2002, 2004), ("L13A6", 61.0, 2004, 2008)][..],
        ),
        (
            "Jazz",
            "3. Generation",
            Fuel::Petrol,
            1.3,
            &[("L13Z2", 73.0, 2008, 2015)][..],
        ),
        (
            "Jazz",
            "5. Generation",
            Fuel::PetrolHybrid,
            1.5,
            &[("LEB8", 80.0, 2020, 2023), ("LEB8", 90.0, 2023, 2025)][..],
        ),
    ] {
        let engines = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets == [Market::Eu]
                    && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .collect::<Vec<_>>();
        assert!(
            displacement != 1.3
                || engines
                    .iter()
                    .all(|engine| engine.displacement_l != Some(1.4))
        );
        let mut variants = engines
            .into_iter()
            .filter(|engine| engine.displacement_l == Some(displacement))
            .map(|engine| {
                (
                    engine.code.as_deref().unwrap(),
                    engine.power_kw.unwrap(),
                    engine.years.start,
                    engine.years.end,
                )
            })
            .collect::<Vec<_>>();
        variants.sort_by_key(|variant| variant.2);
        assert_eq!(variants, expected, "{model} {generation}");
    }
}

#[test]
fn honda_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);
    for (model, fuel, year, power) in [
        ("Civic", Fuel::PetrolHybrid, 2003, 69.0),
        ("Civic", Fuel::PetrolHybrid, 2006, 85.0),
        ("NSX", Fuel::PetrolHybrid, 2022, 427.0),
        ("e", Fuel::Electric, 2020, 100.0),
        ("e", Fuel::Electric, 2020, 113.0),
    ] {
        assert!(
            catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.markets == [Market::Eu]
                    && entry.fuel == fuel
                    && entry.engines.iter().any(|engine| {
                        engine.power_kw == Some(power)
                            && (engine.years.start..=engine.years.end).contains(&year)
                    })
            }),
            "{model} {year} {power} kW"
        );
    }
}

#[test]
fn loads_honda_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Honda");
    for (model, fuel, year, ratings) in [
        ("EV Plus", Fuel::Electric, 1997, &[49.0][..]),
        ("FCX", Fuel::HydrogenFuelCell, 2002, &[60.0][..]),
        ("FCX Clarity", Fuel::HydrogenFuelCell, 2014, &[100.0][..]),
        ("Fit EV", Fuel::Electric, 2014, &[92.0][..]),
        ("Clarity", Fuel::Electric, 2019, &[120.0][..]),
        ("Clarity", Fuel::HydrogenFuelCell, 2021, &[130.0][..]),
        ("CR-V e:FCEV", Fuel::HydrogenFuelCell, 2025, &[130.0][..]),
        ("Prologue", Fuel::Electric, 2024, &[158.0, 215.0][..]),
        ("Prologue", Fuel::Electric, 2025, &[164.0, 224.0][..]),
    ] {
        let mut power: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.markets == [Market::Us] && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect();
        power.sort_by(f64::total_cmp);
        assert_eq!(power, ratings, "{model} {year}");
    }
    assert!(catalog.entries.iter().any(|entry| {
        entry.model == "Civic"
            && entry.generation == "11. Generation"
            && entry.markets.contains(&Market::Eu)
            && entry.fuel == Fuel::Petrol
            && entry
                .engines
                .iter()
                .any(|engine| engine.displacement_l == Some(2.0) && engine.years.start == 2023)
    }));
    for (market, model, fuel) in [
        (Market::Eu, "CR-V", Fuel::PetrolPlugInHybrid),
        (Market::Us, "CR-V e:FCEV", Fuel::HydrogenFuelCell),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && entry.years.end == 2025
        }));
    }
}
