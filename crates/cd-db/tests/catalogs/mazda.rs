use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "mazda";

#[test]
fn loads_mazda_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Mazda");
    for (market, model, fuel, year) in [
        (Market::Eu, "Mazda6e", Fuel::Electric, 2025),
        (Market::Eu, "CX-60", Fuel::DieselHybrid, 2023),
        (Market::Eu, "MX-30", Fuel::PetrolPlugInHybrid, 2025),
        (Market::Us, "CX-5", Fuel::Diesel, 2019),
        (Market::Us, "CX-50", Fuel::PetrolHybrid, 2025),
        (Market::Us, "CX-90", Fuel::PetrolPlugInHybrid, 2024),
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
fn mazda_engine_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    let engines = |market, model, generation, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.markets.contains(&market)
                    && entry.model == model
                    && entry.generation == generation
                    && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .collect::<Vec<_>>()
    };
    let powers = |market, model, generation, fuel, year| {
        let mut powers: Vec<_> = engines(market, model, generation, fuel, year)
            .iter()
            .map(|engine| engine.power_kw.unwrap())
            .collect();
        powers.sort_by(f64::total_cmp);
        powers
    };

    let diesel = |year| engines(Market::Us, "CX-5", "KF", Fuel::Diesel, year);
    assert!(diesel(2018).is_empty());
    assert!(diesel(2020).is_empty());
    assert_eq!(diesel(2019).len(), 1);
    assert_eq!(diesel(2019)[0].displacement_l, Some(2.2));
    assert_eq!(diesel(2019)[0].power_kw, Some(125.0));
    let cx5 = |generation, year| powers(Market::Us, "CX-5", generation, Fuel::Petrol, year);
    assert_eq!(cx5("KE", 2016), [116.0, 137.0]);
    assert!(cx5("KE", 2017).is_empty());
    assert_eq!(cx5("KF", 2017), [139.0]);
    assert_eq!(cx5("KF", 2019), [139.0, 169.0, 186.0]);
    assert_eq!(cx5("KF", 2022), [139.0, 169.0, 191.0]);

    let mazdaspeed6 = |year| powers(Market::Us, "Mazdaspeed6", "GG", Fuel::Petrol, year);
    assert_eq!(mazdaspeed6(2006), [204.0]);
    assert_eq!(mazdaspeed6(2007), [201.0]);

    let mazda3 = |generation, year| engines(Market::Us, "Mazda3", generation, Fuel::Petrol, year);
    for (year, expected) in [(2005, 110.0), (2006, 112.0), (2007, 110.0)] {
        let federal = mazda3("BK", year)
            .into_iter()
            .filter(|engine| {
                engine.code.is_none()
                    && engine.source.iter().any(|s| s.note.starts_with("MZR 2.0:"))
            })
            .map(|engine| engine.power_kw.unwrap())
            .collect::<Vec<_>>();
        assert_eq!(federal, [expected]);
    }
    assert!(mazda3("BK", 2006).iter().any(|engine| {
        engine.code.is_none()
            && engine.power_kw == Some(108.0)
            && engine
                .source
                .iter()
                .any(|s| s.note.starts_with("MZR 2.0 PZEV:"))
    }));
    let two_litre_names = |generation, year| {
        mazda3(generation, year)
            .into_iter()
            .filter(|engine| engine.displacement_l == Some(2.0))
            .map(|engine| {
                assert!(engine.code.is_none());
                engine.source[0].note.split_once(": ").unwrap().0
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(two_litre_names("BL", 2011), ["MZR 2.0"]);
    assert_eq!(two_litre_names("BL", 2012), ["MZR 2.0", "Skyactiv-G 2.0"]);
    assert_eq!(two_litre_names("BP", 2022), ["Skyactiv-G 2.0"]);
    assert!(two_litre_names("BP", 2023).is_empty());

    use Fuel::{Electric, PetrolHybrid, PetrolPlugInHybrid};
    use Market::{Eu, Us};
    for (market, model, generation, fuel, year, expected) in [
        (Eu, "Mazda6e", "GN", Electric, 2025, &[180.0, 190.0][..]),
        (Eu, "MX-30", "DR", Electric, 2020, &[107.0]),
        (Us, "MX-30", "DR", Electric, 2023, &[107.0]),
        (Us, "MX-30", "DR", Electric, 2024, &[]),
        (Eu, "MX-30", "DR", PetrolPlugInHybrid, 2023, &[125.0]),
        (Eu, "CX-60", "KH", PetrolPlugInHybrid, 2022, &[241.0]),
        (
            Us,
            "CX-50",
            "First generation",
            PetrolHybrid,
            2025,
            &[163.0],
        ),
        (
            Us,
            "CX-70",
            "First generation",
            PetrolPlugInHybrid,
            2025,
            &[241.0],
        ),
        (
            Us,
            "CX-90",
            "First generation",
            PetrolPlugInHybrid,
            2024,
            &[241.0],
        ),
        (
            Us,
            "Tribute",
            "Second generation",
            PetrolHybrid,
            2008,
            &[116.0],
        ),
        (
            Us,
            "Tribute",
            "Second generation",
            PetrolHybrid,
            2011,
            &[132.0],
        ),
    ] {
        assert_eq!(powers(market, model, generation, fuel, year), expected);
    }
    for model in ["CX-70", "CX-90"] {
        let turbo = engines(Us, model, "First generation", PetrolHybrid, 2025);
        assert_eq!(
            powers(Us, model, "First generation", PetrolHybrid, 2025),
            [209.0, 254.0]
        );
        let high_output = turbo
            .iter()
            .find(|engine| engine.power_kw == Some(254.0))
            .unwrap();
        assert!(high_output.code.is_none());
        assert!(high_output
            .source
            .iter()
            .any(|s| s.note.starts_with("e-Skyactiv G 3.3 Turbo S:")));
        assert!(high_output
            .source
            .iter()
            .any(|source| source.note.contains("91 AKI")));
    }
    assert!(catalog
        .entries
        .iter()
        .flat_map(|entry| entry.engines.iter())
        .all(|engine| engine
            .code
            .as_deref()
            .is_none_or(|code| !code.contains("AKI"))));
}
