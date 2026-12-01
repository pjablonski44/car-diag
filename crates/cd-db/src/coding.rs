use serde::Deserialize;
use std::collections::HashSet;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Procedure {
    pub id: String,
    pub ecu: String,
    pub did: u16,
    pub source: String,
    pub verified: bool,
    pub length: usize,
    pub layout: Layout,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Layout {
    Choice {
        offset: usize,
        mask: u8,
        values: Vec<Choice>,
    },
    TpmsIds {
        offset: usize,
        min_ids: usize,
        slots: usize,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub label: String,
    pub value: u8,
}

impl Procedure {
    pub(crate) fn is_valid(&self) -> bool {
        !self.source.trim().is_empty()
            && (1..=64).contains(&self.length)
            && match &self.layout {
                Layout::Choice {
                    offset,
                    mask,
                    values,
                } => {
                    let (mut labels, mut encodings) = (HashSet::new(), HashSet::new());
                    *offset < self.length
                        && *mask != 0
                        && !values.is_empty()
                        && values.iter().all(|entry| {
                            !entry.label.trim().is_empty()
                                && entry.value & !mask == 0
                                && labels.insert(&entry.label)
                                && encodings.insert(entry.value)
                        })
                }
                Layout::TpmsIds {
                    offset,
                    min_ids,
                    slots,
                } => {
                    (4..=5).contains(min_ids)
                        && (*min_ids..=5).contains(slots)
                        && offset
                            .checked_add(slots * 4)
                            .is_some_and(|end| end <= self.length)
                }
            }
    }
}

#[cfg(test)]
mod tests {
    use crate::overlay::Overlay;

    #[test]
    fn rejects_invalid_coding_layouts_and_security_fields() {
        let seeded = include_str!("../overlays/lexus-lx570-2013.json");
        let mut base: serde_json::Value = serde_json::from_str(seeded).unwrap();
        let index = base["coding"]
            .as_array()
            .unwrap()
            .iter()
            .position(|item| item["id"] == "auto-lock")
            .unwrap();
        for (field, value) in [("offset", 64), ("mask", 0)] {
            let mut overlay = base.clone();
            overlay["coding"][index]["layout"][field] = value.into();
            assert!(Overlay::parse(&overlay.to_string()).is_err());
        }
        base["coding"][index]["security_access"] = 1.into();
        assert!(Overlay::parse(&base.to_string()).is_err());
    }
}
