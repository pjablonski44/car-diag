use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "subaru";

#[test]
fn loads_subaru_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Subaru");
    for (market, model, fuel, year) in [
        (Market::Eu, "Crosstrek", Fuel::PetrolHybrid, 2025),
        (Market::Us, "Crosstrek", Fuel::PetrolPlugInHybrid, 2022),
        (Market::Us, "Outback", Fuel::Petrol, 2004),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
}

#[test]
fn subaru_engine_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    let engines = |market, model: &str, generation: &str, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.markets == [market]
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|e| (e.years.start..=e.years.end).contains(&year))
            .collect::<Vec<_>>()
    };

    for (model, generation, year, expected) in [
        (
            "Forester",
            "First generation",
            1998,
            &[(2.5, "EJ25 DOHC", 123.0)][..],
        ),
        (
            "Forester",
            "First generation",
            1999,
            &[(2.5, "EJ25 SOHC", 123.0)][..],
        ),
        (
            "Forester",
            "Third generation",
            2010,
            &[(2.5, "EJ25 SOHC", 127.0), (2.5, "EJ255", 167.0)][..],
        ),
        (
            "Forester",
            "Third generation",
            2011,
            &[(2.5, "FB25", 127.0), (2.5, "EJ255", 167.0)][..],
        ),
        (
            "Forester",
            "Fifth generation",
            2025,
            &[(2.5, "FB25", 136.0)][..],
        ),
        (
            "Forester",
            "Sixth generation",
            2025,
            &[(2.5, "FB25", 134.0)][..],
        ),
        (
            "Legacy",
            "Third generation",
            2003,
            &[(2.5, "EJ25 SOHC", 123.0)][..],
        ),
        (
            "Outback",
            "First generation",
            1996,
            &[(2.2, "EJ22", 101.0), (2.5, "EJ25 DOHC", 116.0)][..],
        ),
        (
            "Outback",
            "Second generation",
            2003,
            &[(2.5, "EJ25 SOHC", 123.0), (3.0, "EZ30", 158.0)][..],
        ),
        (
            "BRZ",
            "First generation",
            2017,
            &[(2.0, "FA20", 149.0), (2.0, "FA20", 153.0)][..],
        ),
    ] {
        let actual = engines(Market::Us, model, generation, Fuel::Petrol, year);
        assert_eq!(actual.len(), expected.len(), "{model} {generation} {year}");
        for (litres, code, kw) in expected {
            let family = code.split_once(' ').map_or(*code, |(family, _)| family);
            assert!(
                actual.iter().any(|e| e.displacement_l == Some(*litres)
                    && e.code.as_deref() == Some(family)
                    && (family == *code || e.source.iter().any(|s| s.note.starts_with(code)))
                    && e.power_kw == Some(*kw)),
                "{model} {generation} {year} {code} {kw}"
            );
        }
    }

    for (model, generation, fuel, year, displacement, output) in [
        (
            "Crosstrek",
            "First generation",
            Fuel::PetrolHybrid,
            2015,
            Some(2.0),
            119.0,
        ),
        (
            "Crosstrek",
            "Second generation",
            Fuel::PetrolPlugInHybrid,
            2022,
            Some(2.0),
            110.0,
        ),
        (
            "Forester",
            "Sixth generation",
            Fuel::PetrolHybrid,
            2025,
            Some(2.5),
            145.0,
        ),
        (
            "Solterra",
            "First generation",
            Fuel::Electric,
            2025,
            None,
            160.0,
        ),
    ] {
        let actual = engines(Market::Us, model, generation, fuel, year);
        assert_eq!(actual.len(), 1, "{model} {year}");
        assert_eq!(actual[0].displacement_l, displacement, "{model} {year}");
        assert_eq!(actual[0].power_kw, Some(output), "{model} {year}");
    }

    for (year, litres, code) in [(2018, 1.6, "FB16"), (2020, 2.0, "FB20")] {
        assert!(
            engines(Market::Eu, "Levorg", "1. Generation", Fuel::Petrol, year)
                .iter()
                .any(|e| e.displacement_l == Some(litres) && e.code.as_deref() == Some(code)),
            "EU Levorg {year}"
        );
    }
    for year in 2012..=2014 {
        let carryovers = engines(
            Market::Us,
            "Impreza",
            "Third generation",
            Fuel::Petrol,
            year,
        );
        assert_eq!(carryovers.len(), 2, "third-generation Impreza {year}");
        for (code, power) in [("EJ255", 198.0), ("EJ257", 227.0)] {
            assert!(
                carryovers
                    .iter()
                    .any(|engine| engine.code.as_deref() == Some(code)
                        && engine.displacement_l == Some(2.5)
                        && engine.power_kw == Some(power)),
                "third-generation Impreza {year} {code}"
            );
        }
        let redesigned = engines(
            Market::Us,
            "Impreza",
            "Fourth generation",
            Fuel::Petrol,
            year,
        );
        assert_eq!(redesigned.len(), 1, "fourth-generation Impreza {year}");
        assert_eq!(redesigned[0].code.as_deref(), Some("FB20"));
    }
    assert!(engines(
        Market::Us,
        "Impreza",
        "Third generation",
        Fuel::Petrol,
        2015
    )
    .is_empty());
    for (year, expected) in [
        (2008, &["EJ20"][..]),
        (2009, &["EJ20"][..]),
        (2010, &["EJ20"][..]),
        (2011, &["EJ20", "FB20"][..]),
        (2012, &["FB20"][..]),
        (2013, &["FB20"][..]),
    ] {
        let mut codes: Vec<_> = engines(Market::Eu, "Forester", "III", Fuel::Petrol, year)
            .iter()
            .filter(|engine| engine.displacement_l == Some(2.0) && engine.power_kw == Some(110.0))
            .filter_map(|engine| engine.code.as_deref())
            .collect();
        codes.sort_unstable();
        assert_eq!(codes, expected, "EU Forester 2.0X {year}");
    }
    assert!(catalog
        .entries
        .iter()
        .all(|entry| { entry.markets != [Market::Us] || entry.fuel != Fuel::Diesel }));
}
