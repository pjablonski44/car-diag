use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "mercedes-benz";

#[test]
fn loads_mercedes_benz_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Mercedes-Benz");
    for (generation, year) in [("906", 2014), ("906", 2015), ("907/910", 2018)] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Sprinter"
                && entry.generation == generation
                && entry.markets.contains(&Market::Eu)
                && entry.fuel == Fuel::Diesel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
    for (market, model, fuel) in [
        (Market::Eu, "GLC", Fuel::DieselPlugInHybrid),
        (Market::Us, "G 580 with EQ Technology", Fuel::Electric),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && entry.years.end == 2025
        }));
    }
}

#[test]
fn mercedes_benz_us_diesel_ranges_follow_brochures_and_settlement() {
    let catalog = super::load(MAKE);
    for (model, generation, first, last, litres) in [
        ("GL-Class", "X164", 2007, 2012, 3.0),
        ("GL-Class", "X166", 2013, 2016, 3.0),
        ("M-Class", "W164", 2007, 2011, 3.0),
        ("M-Class", "W166", 2012, 2014, 3.0),
        ("M-Class", "W166", 2015, 2015, 2.1),
        ("R-Class", "251 series", 2007, 2012, 3.0),
        ("E-Class", "212/207 series", 2011, 2013, 3.0),
        ("E-Class", "212/207 series", 2014, 2016, 2.1),
        ("S-Class", "W221", 2012, 2013, 3.0),
    ] {
        let entry = catalog
            .entries
            .iter()
            .find(|entry| {
                entry.markets == [Market::Us]
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == Fuel::Diesel
            })
            .unwrap();
        for year in first..=last {
            assert!(
                entry.engines.iter().any(|engine| {
                    engine.displacement_l == Some(litres)
                        && (engine.years.start..=engine.years.end).contains(&year)
                }),
                "{model} {generation} {year}"
            );
        }
    }
}

#[test]
fn mercedes_benz_us_v8_and_v12_families_are_not_merged_by_badge() {
    let catalog = super::load(MAKE);
    for (model, generation, year, expected) in [
        ("G-Class", "W463", 2015, &[("M157", 5.5), ("M273", 5.5)][..]),
        ("G-Class", "W463", 2016, &[("M157", 5.5), ("M279", 6.0)][..]),
        (
            "SL",
            "R230",
            2009,
            &[("M273", 5.5), ("M275", 5.5), ("M275", 6.0), ("M275", 6.0)][..],
        ),
        ("SLK", "R171", 2010, &[("M113", 5.4)][..]),
        ("SLK", "R172", 2012, &[("M152", 5.5)][..]),
        (
            "CL-Class",
            "C216",
            2009,
            &[("M273", 5.5), ("M275", 5.5), ("M275", 6.0)][..],
        ),
        (
            "S-Class",
            "222 series",
            2015,
            &[("M157", 5.5), ("M277", 6.0), ("M279", 6.0)][..],
        ),
    ] {
        let mut variants = Vec::new();
        for engine in catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.markets == [Market::Us]
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == Fuel::Petrol
            })
            .flat_map(|entry| entry.engines.iter())
        {
            if let Some(displacement @ (5.4 | 5.5 | 6.0)) = engine
                .displacement_l
                .filter(|_| (engine.years.start..=engine.years.end).contains(&year))
            {
                variants.push((engine.code.as_deref().unwrap_or_default(), displacement));
            }
        }
        variants.sort_by(|a, b| a.0.cmp(b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(variants, expected, "{model} {generation} {year}");
    }
}

#[test]
fn mercedes_benz_rounds_1950_cc_diesels_up_to_two_litres() {
    let catalog = super::load(MAKE);
    let engines: Vec<_> = catalog
        .entries
        .iter()
        .flat_map(|entry| entry.engines.iter())
        .filter(|engine| engine.source.iter().any(|s| s.note.contains("1950 cc")))
        .collect();
    assert!(!engines.is_empty());
    assert!(engines
        .iter()
        .all(|engine| engine.displacement_l == Some(2.0)));
}

#[test]
fn mercedes_benz_engine_variants_preserve_sourced_years_and_outputs() {
    let catalog = super::load(MAKE);
    for (market, model, generation, fuel, year, expected) in [
        (
            Market::Us,
            "EQB",
            "X243",
            Fuel::Electric,
            2022,
            &[168.0, 215.0][..],
        ),
        (
            Market::Us,
            "EQB",
            "X243",
            Fuel::Electric,
            2023,
            &[140.0, 168.0, 215.0][..],
        ),
        (
            Market::Us,
            "EQS SUV",
            "X296",
            Fuel::Electric,
            2023,
            &[265.0, 400.0][..],
        ),
        (
            Market::Eu,
            "eSprinter",
            "907/910",
            Fuel::Electric,
            2023,
            &[85.0][..],
        ),
        (
            Market::Eu,
            "eSprinter",
            "907/910",
            Fuel::Electric,
            2024,
            &[100.0, 150.0][..],
        ),
        (
            Market::Us,
            "GLC",
            "254 series",
            Fuel::PetrolPlugInHybrid,
            2025,
            &[233.0, 500.0][..],
        ),
    ] {
        let mut powers: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.markets == [market]
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        powers.sort_by(f64::total_cmp);
        assert_eq!(powers, expected, "{market:?} {model} {year}");
    }
    for (model, generation, year, displacement) in [
        ("GL-Class", "X164", 2008, 4.7),
        ("C-Class", "204 series", 2010, 6.2),
    ] {
        let engines: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.markets == [Market::Us]
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == Fuel::Petrol
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.displacement_l)
            .collect();
        assert!(engines.contains(&displacement), "{model} {year}");
        assert!(
            !engines.contains(&4.6) && !engines.contains(&6.3),
            "{model} {year}"
        );
    }
    let clk430_generations: Vec<_> = catalog
        .entries
        .iter()
        .filter(|entry| entry.markets == [Market::Us] && entry.model == "CLK-Class")
        .filter(|entry| {
            entry.engines.iter().any(|engine| {
                engine.displacement_l == Some(4.3)
                    && (engine.years.start..=engine.years.end).contains(&2003)
            })
        })
        .map(|entry| entry.generation.as_str())
        .collect();
    assert_eq!(clk430_generations, ["208 series"]);
}
