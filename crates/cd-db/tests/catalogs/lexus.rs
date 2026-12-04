use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "lexus";

#[test]
fn lexus_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Lexus");
    for (market, model, fuel, year) in [
        (Market::Eu, "LBX", Fuel::PetrolHybrid, 2025),
        (Market::Eu, "UX", Fuel::Electric, 2025),
        (Market::Eu, "IS", Fuel::Diesel, 2005),
        (Market::Us, "LS", Fuel::Petrol, 1996),
        (Market::Us, "IS C", Fuel::Petrol, 2010),
        (Market::Us, "RX", Fuel::PetrolPlugInHybrid, 2024),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.markets.contains(&market)
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
    assert!(!catalog
        .entries
        .iter()
        .any(|entry| { entry.model == "LBX" && entry.markets.contains(&Market::Us) }));
    let variants = |market, model, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(|entry| {
                entry.model == model && entry.markets.contains(&market) && entry.fuel == fuel
            })
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .collect::<Vec<_>>()
    };
    for year in 2024..=2025 {
        let lbx = variants(Market::Eu, "LBX", Fuel::PetrolHybrid, year);
        assert_eq!(lbx.len(), 1);
        assert_eq!(lbx[0].code.as_deref(), Some("M15A-FXE"));
        assert_eq!(lbx[0].displacement_l, Some(1.5));
        assert_eq!(lbx[0].power_kw, Some(100.0));
    }
    let powers = |market, model, fuel, year| {
        let mut powers = variants(market, model, fuel, year)
            .iter()
            .filter_map(|engine| engine.power_kw)
            .collect::<Vec<_>>();
        powers.sort_by(f64::total_cmp);
        powers
    };
    assert_eq!(powers(Market::Us, "UX", Fuel::PetrolHybrid, 2024), [135.0]);
    assert_eq!(powers(Market::Us, "UX", Fuel::PetrolHybrid, 2025), [146.0]);
    for year in 2010..=2015 {
        let expected = if year < 2012 { 205.0 } else { 201.0 };
        assert_eq!(powers(Market::Us, "RX", Fuel::Petrol, year), [expected]);
    }
    assert_eq!(
        powers(Market::Us, "TX", Fuel::PetrolPlugInHybrid, 2024),
        [301.0]
    );
    assert_eq!(
        powers(Market::Us, "RX", Fuel::PetrolPlugInHybrid, 2024),
        [227.0]
    );
    assert_eq!(powers(Market::Us, "RZ", Fuel::Electric, 2023), [230.0]);
    assert_eq!(
        powers(Market::Us, "RZ", Fuel::Electric, 2024),
        [150.0, 230.0]
    );
    assert_eq!(powers(Market::Eu, "UX", Fuel::Electric, 2025), [150.0]);
}
