use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "chevrolet";

#[test]
fn chevrolet_catalog_covers_early_eu_sedans_and_nubira_wagons() {
    let catalog = super::load(MAKE);
    for (model, generation, fuel, first, last) in [
        ("Aveo", "T200/T250", Fuel::Petrol, 2006, 2007),
        ("Cruze", "1. Generation", Fuel::Petrol, 2009, 2010),
        ("Cruze", "1. Generation", Fuel::Diesel, 2009, 2010),
        ("Nubira", "1. Generation", Fuel::Petrol, 2007, 2010),
        ("Nubira", "1. Generation", Fuel::Diesel, 2007, 2010),
    ] {
        assert!(
            catalog.entries.iter().any(|entry| {
                entry.model == model
                    && entry.generation == generation
                    && entry.markets.contains(&Market::Eu)
                    && entry.fuel == fuel
                    && entry.years.start <= first
                    && entry.years.end >= last
            }),
            "{model} {fuel:?}: missing EU coverage for {first}–{last}"
        );
    }
}

#[test]
fn chevrolet_eu_cruze_combines_dated_evidence_for_each_variant() {
    let catalog = super::load(MAKE);
    for (fuel, displacement, power, code, first, last) in [
        (Fuel::Diesel, 1.7, 96.0, Some("A17DTS"), 2012, 2014),
        (Fuel::Diesel, 2.0, 120.0, Some("Z20D1"), 2011, 2014),
        (Fuel::Petrol, 1.8, 104.0, None, 2009, 2012),
    ] {
        let variants: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == "Cruze"
                    && entry.generation == "1. Generation"
                    && entry.markets == [Market::Eu]
                    && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| {
                engine.displacement_l == Some(displacement)
                    && (engine.power_kw.is_none() || engine.power_kw == Some(power))
            })
            .map(|engine| {
                (
                    engine.code.as_deref(),
                    engine.power_kw,
                    engine.years.start,
                    engine.years.end,
                )
            })
            .collect();
        assert_eq!(variants, [(code, Some(power), first, last)]);
    }
}

#[test]
fn chevrolet_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    for (model, market, fuel, year, expected) in [
        (
            "Corvette",
            Market::Eu,
            Fuel::PetrolHybrid,
            2025,
            &[473.0][..],
        ),
        (
            "Volt",
            Market::Eu,
            Fuel::PetrolPlugInHybrid,
            2011,
            &[111.0][..],
        ),
        (
            "Monte Carlo",
            Market::Us,
            Fuel::Petrol,
            1997,
            &[119.0, 160.0][..],
        ),
        (
            "Monte Carlo",
            Market::Us,
            Fuel::Petrol,
            1998,
            &[119.0, 149.0][..],
        ),
        (
            "Silverado EV",
            Market::Us,
            Fuel::Electric,
            2024,
            &[380.0, 562.0][..],
        ),
    ] {
        let mut power: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| entry.model == model && entry.markets == [market] && entry.fuel == fuel)
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect();
        power.sort_by(f64::total_cmp);
        assert_eq!(power, expected, "{model} {year}");
    }
}

#[test]
fn loads_chevrolet_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Chevrolet");
    for (model, expected) in [("Lumina", &[3.1][..]), ("Monte Carlo", &[3.4, 3.8][..])] {
        let mut displacements: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.markets == [Market::Us] && entry.fuel == Fuel::Petrol
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2000))
            .filter_map(|engine| engine.displacement_l)
            .collect();
        displacements.sort_by(f64::total_cmp);
        assert_eq!(displacements, expected, "{model} 2000");
    }
    for model in ["Avalanche", "Suburban"] {
        let engines: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model
                    && entry.markets == [Market::Us]
                    && entry.fuel == Fuel::FlexFuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&2010))
            .filter_map(|engine| engine.displacement_l)
            .collect();
        assert_eq!(engines, [5.3], "{model} 2010");
    }
    for (model, year, ratings) in [
        ("Bolt EV", 2023, &[150.0][..]),
        ("Bolt EUV", 2023, &[150.0][..]),
        ("Silverado EV", 2025, &[380.0, 481.0, 567.0][..]),
    ] {
        let mut power: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model
                    && entry.markets == [Market::Us]
                    && entry.fuel == Fuel::Electric
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect();
        power.sort_by(f64::total_cmp);
        assert_eq!(power, ratings, "{model} {year}");
    }
    for (fuel, displacement) in [
        (Fuel::Petrol, 2.7),
        (Fuel::Petrol, 6.2),
        (Fuel::Diesel, 3.0),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == "Silverado 1500"
                && entry.markets.contains(&Market::Us)
                && entry.fuel == fuel
                && entry.engines.iter().any(|engine| {
                    engine.displacement_l == Some(displacement) && engine.years.end == 2025
                })
        }));
    }
    for (market, model, fuel) in [
        (Market::Eu, "Corvette", Fuel::PetrolHybrid),
        (Market::Us, "Equinox EV", Fuel::Electric),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && entry.years.end == 2025
        }));
    }
}
