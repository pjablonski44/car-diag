use crate::Result;
use cd_db::coding::{Layout, Procedure};
use std::{collections::HashSet, io::Read};

#[derive(Clone, Copy)]
pub enum Change<'a> {
    Choice(&'a str),
    TpmsIds(&'a [u32]),
}

#[derive(Debug, Eq, PartialEq)]
pub enum Value {
    Choice(String),
    TpmsIds(Vec<u32>),
}

fn valid_ids(ids: &[u32], min: usize, max: usize) -> bool {
    (min..=max).contains(&ids.len())
        && !ids.contains(&0)
        && ids.iter().collect::<HashSet<_>>().len() == ids.len()
}

pub(super) fn validate(procedure: &Procedure, change: Change<'_>) -> Result<()> {
    match (&procedure.layout, change) {
        (Layout::Choice { values, .. }, Change::Choice(label))
            if values.iter().any(|entry| entry.label == label) =>
        {
            Ok(())
        }
        (Layout::TpmsIds { min_ids, slots, .. }, Change::TpmsIds(ids))
            if valid_ids(ids, *min_ids, *slots) =>
        {
            Ok(())
        }
        _ => Err("value not allowed by the coding procedure".into()),
    }
}

pub(super) fn decode(procedure: &Procedure, raw: &[u8]) -> Result<Value> {
    if raw.len() != procedure.length {
        return Err("coding read returned an unexpected payload length".into());
    }
    match &procedure.layout {
        Layout::Choice {
            offset,
            mask,
            values,
        } => {
            let value = raw[*offset] & mask;
            values
                .iter()
                .find(|choice| choice.value == value)
                .map(|choice| Value::Choice(choice.label.clone()))
                .ok_or_else(|| "coding read returned an unknown value".into())
        }
        Layout::TpmsIds {
            offset,
            min_ids,
            slots,
        } => {
            let mut ids = raw[*offset..offset + slots * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_be_bytes)
                .collect::<Vec<_>>();
            while ids.last() == Some(&0) {
                ids.pop();
            }
            if !valid_ids(&ids, *min_ids, *slots) {
                return Err("coding read returned invalid TPMS IDs".into());
            }
            Ok(Value::TpmsIds(ids))
        }
    }
}

pub(super) fn apply(procedure: &Procedure, raw: &[u8], change: Change<'_>) -> Result<Vec<u8>> {
    let mut desired = raw.to_vec();
    match (&procedure.layout, change) {
        (
            Layout::Choice {
                offset,
                mask,
                values,
            },
            Change::Choice(label),
        ) => {
            let value = values
                .iter()
                .find(|choice| choice.label == label)
                .ok_or("invalid choice")?
                .value;
            desired[*offset] = (desired[*offset] & !mask) | value;
        }
        (Layout::TpmsIds { offset, slots, .. }, Change::TpmsIds(ids)) => {
            for (index, slot) in desired[*offset..offset + slots * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                slot.copy_from_slice(&ids.get(index).copied().unwrap_or(0).to_be_bytes());
            }
        }
        _ => return Err("value type does not match the coding procedure".into()),
    }
    Ok(desired)
}

pub fn ids_from_export(reader: impl Read) -> Result<Vec<u32>> {
    let mut csv = String::new();
    reader.take(4097).read_to_string(&mut csv)?;
    if csv.len() > 4096 {
        return Err("TPMS export is too large".into());
    }
    let mut lines = csv.lines();
    if lines.next() != Some("id_hex,id_decimal,confidence") {
        return Err("expected the TPMS ranking CSV header".into());
    }
    let mut ids = Vec::new();
    for line in lines {
        let columns: Vec<_> = line.split(',').collect();
        let [hex, decimal, confidence] = columns.as_slice() else {
            return Err("expected three fields per TPMS export row".into());
        };
        let id = u32::from_str_radix(hex, 16)?;
        if hex.len() != 8
            || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            || id != decimal.parse::<u32>()?
            || !(0.0..=1.0).contains(&confidence.parse::<f64>()?)
        {
            return Err("invalid TPMS export row".into());
        }
        ids.push(id);
    }
    if !valid_ids(&ids, 4, 5) {
        return Err("TPMS export must contain four or five distinct nonzero IDs".into());
    }
    Ok(ids)
}
