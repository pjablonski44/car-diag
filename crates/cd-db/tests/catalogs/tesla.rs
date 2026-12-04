use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "tesla";

#[test]
fn loads_tesla_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Tesla");
    assert!(catalog
        .entries
        .iter()
        .all(|entry| entry.fuel == Fuel::Electric));
    for (market, model, year) in [
        (Market::Eu, "Model Y", 2025),
        (Market::Us, "Cybertruck", 2024),
        (Market::Us, "Roadster", 2008),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
}

#[test]
fn tesla_motor_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);
    for (market, model, year, expected) in [
        (Market::Us, "Roadster", 2008, &[185.0][..]),
        (Market::Us, "Roadster", 2012, &[215.0][..]),
        (Market::Us, "Cybertruck", 2024, &[447.0, 630.0][..]),
        (Market::Us, "Cybertruck", 2025, &[235.0, 447.0, 630.0][..]),
        (Market::Us, "Model S", 2022, &[500.0, 761.0][..]),
        (Market::Us, "Model X", 2021, &[386.0][..]),
        (Market::Us, "Model X", 2022, &[500.0, 761.0][..]),
        (Market::Us, "Model 3", 2020, &[147.0, 188.0, 211.0][..]),
        (Market::Us, "Model 3", 2021, &[211.0, 258.0, 336.0][..]),
        (Market::Us, "Model 3", 2024, &[192.0, 225.0, 380.0][..]),
        (Market::Us, "Model Y", 2020, &[286.0, 318.0][..]),
        (Market::Us, "Model Y", 2025, &[220.0, 286.0, 340.0][..]),
    ] {
        let mut outputs: Vec<_> = catalog
            .entries
            .iter()
            .filter(|entry| entry.markets == [market] && entry.model == model)
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .filter_map(|engine| engine.power_kw)
            .collect();
        outputs.sort_by(f64::total_cmp);
        outputs.dedup();
        assert_eq!(outputs, expected, "{model} {year}");
    }
}
