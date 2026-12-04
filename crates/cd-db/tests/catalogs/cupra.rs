use cd_db::catalog::{Fuel, Market};

const MAKE: &str = "cupra";

#[test]
fn loads_cupra_catalog() {
    let catalog = super::load(MAKE);
    assert_eq!(catalog.make, "Cupra");
    assert!(catalog
        .entries
        .iter()
        .all(|entry| entry.markets == [Market::Eu]));
    for (model, fuel, year) in [
        ("Ateca", Fuel::Petrol, 2018),
        ("Leon", Fuel::PetrolPlugInHybrid, 2020),
        ("Formentor", Fuel::Diesel, 2021),
        ("Born", Fuel::Electric, 2021),
        ("Tavascan", Fuel::Electric, 2024),
        ("Terramar", Fuel::PetrolHybrid, 2025),
        ("Terramar", Fuel::PetrolPlugInHybrid, 2025),
    ] {
        assert!(catalog.entries.iter().any(|entry| {
            entry.model == model
                && entry.fuel == fuel
                && (entry.years.start..=entry.years.end).contains(&year)
        }));
    }
}

#[test]
fn cupra_powertrain_variants_cover_every_catalog_year() {
    let catalog = super::load(MAKE);

    let variants = |model: &str, fuel, year| {
        catalog
            .entries
            .iter()
            .filter(|entry| entry.model == model && entry.fuel == fuel)
            .flat_map(|entry| entry.engines.iter())
            .filter(|engine| (engine.years.start..=engine.years.end).contains(&year))
            .map(|engine| {
                (
                    engine.code.as_deref(),
                    engine.displacement_l,
                    engine.power_kw.unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    use Fuel::{Diesel, Electric, Petrol, PetrolHybrid, PetrolPlugInHybrid};
    assert_eq!(
        variants("Ateca", Petrol, 2018),
        [(Some("DNU"), Some(2.0), 221.0)]
    );
    assert!(variants("Ateca", Petrol, 2023).contains(&(Some("DXD"), Some(1.5), 110.0)));
    assert_eq!(
        variants("Born", Electric, 2021),
        [(Some("EBJ"), None, 150.0)]
    );
    assert!(variants("Born", Electric, 2024).contains(&(Some("EEW"), None, 240.0)));
    assert_eq!(
        variants("Tavascan", Electric, 2024),
        [(Some("EDF"), None, 210.0), (None, None, 250.0)]
    );
    assert_eq!(
        variants("Leon", PetrolPlugInHybrid, 2020),
        [(Some("DGEA"), Some(1.4), 180.0)]
    );
    assert!(variants("Leon", Petrol, 2021).contains(&(None, Some(2.0), 228.0)));
    assert!(variants("Leon", Petrol, 2025).contains(&(Some("DNF"), Some(2.0), 245.0)));
    assert!(variants("Leon", Petrol, 2025).contains(&(None, Some(2.0), 150.0)));
    assert!(variants("Leon", Petrol, 2025).iter().all(|v| v.2 != 239.0));
    assert!(variants("Formentor", Petrol, 2024).contains(&(Some("DNW"), Some(2.5), 287.0)));
    assert!(variants("Formentor", Petrol, 2025)
        .iter()
        .all(|v| v.2 != 287.0));
    assert_eq!(
        variants("Formentor", PetrolHybrid, 2024),
        [(Some("DXD"), Some(1.5), 110.0)]
    );
    assert!(!variants("Formentor", Diesel, 2024).is_empty());
    assert_eq!(
        variants("Formentor", PetrolPlugInHybrid, 2024),
        [
            (Some("DGE"), Some(1.4), 150.0),
            (Some("DGE"), Some(1.4), 180.0),
            (Some("DUC"), Some(1.5), 150.0),
            (Some("DUC"), Some(1.5), 200.0),
        ]
    );
    assert_eq!(
        variants("Terramar", PetrolPlugInHybrid, 2024),
        [
            (Some("DUC"), Some(1.5), 150.0),
            (Some("DUC"), Some(1.5), 200.0)
        ]
    );
}
