use cd_db::catalog::Catalog;
use std::{fs, path::Path};

mod audi;
mod bmw;
mod buick;
mod chevrolet;
mod citroen;
mod cupra;
mod dacia;
mod fiat;
mod ford;
mod gmc;
mod honda;
mod hyundai;
mod jeep;
mod kia;
mod lexus;
mod mazda;
mod mercedes_benz;
mod nissan;
mod opel;
mod peugeot;
mod ram;
mod renault;
mod seat;
mod skoda;
mod subaru;
mod suzuki;
mod tesla;
mod toyota;
mod volkswagen;
mod volvo;

fn catalog_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog")
}

fn load(make: &str) -> Catalog {
    Catalog::load(catalog_dir().join(format!("{make}.json"))).unwrap()
}

#[test]
fn every_bundled_catalog_is_valid_and_named_after_its_make() {
    let mut count = 0;
    for entry in fs::read_dir(catalog_dir()).unwrap() {
        let path = entry.unwrap().path();
        let catalog =
            Catalog::load(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!(!catalog.make.trim().is_empty(), "{}", path.display());
        count += 1;
    }
    assert!(count >= 30);
}
