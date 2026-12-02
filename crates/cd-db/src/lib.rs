use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

pub mod catalog;
pub mod coding;
pub mod overlay;
pub mod vehicle;

#[derive(Debug, Deserialize)]
pub struct Pid {
    pub id: u8,
    pub name: String,
    pub description: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Deserialize)]
pub struct Field {
    pub label: String,
    pub unit: String,
    offset: usize,
    width: usize,
    scale: f64,
    bias: f64,
}

#[derive(Debug, PartialEq)]
pub struct Reading<'a> {
    pub label: &'a str,
    pub value: f64,
    pub unit: &'a str,
}

impl Pid {
    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty()
            && !self.description.trim().is_empty()
            && !self.fields.is_empty()
            && self.fields.iter().all(Field::is_valid)
    }

    pub fn decode(&self, data: &[u8]) -> Option<Vec<Reading<'_>>> {
        self.fields.iter().map(|field| field.decode(data)).collect()
    }
}

impl Field {
    pub fn is_valid(&self) -> bool {
        (1..=4).contains(&self.width)
            && self
                .offset
                .checked_add(self.width)
                .is_some_and(|end| end <= 4095)
            && self.scale.is_finite()
            && self.bias.is_finite()
    }

    pub fn decode(&self, data: &[u8]) -> Option<Reading<'_>> {
        let end = self.offset.checked_add(self.width)?;
        let bytes = data.get(self.offset..end)?;
        let raw = bytes
            .iter()
            .fold(0u32, |raw, &byte| (raw << 8) | u32::from(byte));
        let value = f64::from(raw) * self.scale + self.bias;
        value.is_finite().then_some(Reading {
            label: &self.label,
            value,
            unit: &self.unit,
        })
    }
}

#[derive(Deserialize)]
pub struct Database {
    pub version: u32,
    pub source: String,
    pub verified: bool,
    pub pids: Vec<Pid>,
    dtcs: BTreeMap<String, String>,
}

impl Database {
    pub fn pid(&self, id: u8) -> Option<&Pid> {
        self.pids.iter().find(|pid| pid.id == id)
    }

    pub fn dtc_description(&self, dtc: &str) -> Option<&str> {
        self.dtcs.get(dtc).map(String::as_str)
    }
}

pub fn generic() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        serde_json::from_str(include_str!("generic.json"))
            .expect("embedded generic database schema")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_database_schema_and_unique_pids() {
        let db = generic();
        let mut ids = std::collections::HashSet::new();
        assert_eq!(db.version, 1);
        assert!(!db.source.is_empty());
        for pid in &db.pids {
            assert!(ids.insert(pid.id));
            assert!(!pid.description.is_empty());
            assert!(!pid.fields.is_empty());
            assert!(pid.fields.iter().all(|field| (1..=4).contains(&field.width)
                && field.offset + field.width <= 4
                && field.scale.is_finite()
                && field.bias.is_finite()));
        }
        for (key, description) in &db.dtcs {
            assert_eq!(key.len(), 5);
            assert!(!description.is_empty());
            let system = ["P", "C", "B", "U"]
                .iter()
                .position(|prefix| key.starts_with(prefix))
                .unwrap();
            let raw = u16::from_str_radix(&key[1..], 16).unwrap();
            assert!(raw <= 0x3fff);
            let raw = raw | ((system as u16) << 14);
            assert_eq!(&cd_protocol::obd::decode_dtc(raw.to_be_bytes()), key);
        }
    }

    #[test]
    fn formulas_and_unknown_codes() {
        let db = generic();
        assert_eq!(
            db.pid(0x0c).unwrap().decode(&[0x1f, 0x40]).unwrap()[0].value,
            2000.0
        );
        assert_eq!(
            db.pid(0x05).unwrap().decode(&[0x50]).unwrap()[0].value,
            40.0
        );
        assert_eq!(db.pid(0x06).unwrap().decode(&[0x80]).unwrap()[0].value, 0.0);
        let lambda = db.pid(0x24).unwrap().decode(&[0x80, 0, 0x20, 0]).unwrap();
        assert_eq!((lambda[0].value, lambda[1].value), (1.0, 1.0));
        assert!(db.pid(0x24).unwrap().decode(&[0x80, 0, 0x20]).is_none());
        assert_eq!(
            db.dtc_description("P0171"),
            Some("System too lean (bank 1)")
        );
        assert_eq!(db.dtc_description("P1ABC"), None);
    }
}
