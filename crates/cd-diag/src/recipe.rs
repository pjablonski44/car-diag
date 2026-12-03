use cd_adapter::{Adapter, CanAddressing, CanBus, Error as AdapterError, UdsTarget};
use cd_db::{
    overlay::{Did, Ecu, Overlay, Recipe, Signal, Watch},
    vehicle::Bus,
    Field, Reading,
};
use cd_transport::Transport;
use std::{fmt, time::Duration};

#[derive(Debug)]
pub enum RecipeError {
    InvalidMetadata(&'static str),
    Adapter(AdapterError),
    NoUsableSignals,
}

impl fmt::Display for RecipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMetadata(reason) => f.write_str(reason),
            Self::Adapter(error) => write!(f, "{error}"),
            Self::NoUsableSignals => f.write_str("no recipe signals returned usable data"),
        }
    }
}

impl std::error::Error for RecipeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Adapter(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum Unavailable {
    Adapter(AdapterError),
    Decode,
}

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Adapter(error) => write!(f, "{error}"),
            Self::Decode => f.write_str("reply data does not match recipe field"),
        }
    }
}

pub struct Observation<'a> {
    pub sample: u16,
    pub ecu: &'a Ecu,
    pub watch: &'a Watch,
    pub did: Option<&'a Did>,
    pub result: Result<Measurement<'a>, Unavailable>,
}

pub struct Measurement<'a> {
    pub reading: Reading<'a>,
    pub within_range: bool,
}

pub fn target(ecu: &Ecu) -> UdsTarget {
    UdsTarget {
        bus: match ecu.bus {
            Bus::HsCan => CanBus::HsCan,
            Bus::MsCan => CanBus::MsCan,
        },
        request_id: ecu.request_id,
        response_id: ecu.response_id,
        addressing: CanAddressing {
            can_29bit: ecu.can_29bit,
            extended_address: ecu
                .isotp_extended_address
                .as_ref()
                .map(|a| [a.request, a.response]),
        },
    }
}

pub fn run<T: Transport>(
    adapter: &mut Adapter<T>,
    overlay: &Overlay,
    recipe: &Recipe,
    samples: u16,
    interval: Duration,
    mut observe: impl FnMut(Observation<'_>),
) -> Result<(), RecipeError> {
    let mut any_usable = false;
    for sample in 1..=samples {
        for watch in &recipe.watches {
            let ecu = overlay
                .ecu(&watch.ecu)
                .ok_or(RecipeError::InvalidMetadata("missing ECU metadata"))?;
            let mut session = adapter.uds(target(ecu)).map_err(RecipeError::Adapter)?;
            let (data, fields, did): (_, &[Field], _) = match watch.signal {
                Signal::Did { id } => {
                    let definition = ecu
                        .did(id)
                        .ok_or(RecipeError::InvalidMetadata("missing DID metadata"))?;
                    (session.read_did(id), &definition.fields, Some(definition))
                }
                Signal::Pid { id } => {
                    let definition = cd_db::generic()
                        .pid(id)
                        .ok_or(RecipeError::InvalidMetadata("missing PID metadata"))?;
                    (session.read_pid(id), &definition.fields, None)
                }
            };
            let result = match data {
                Ok(bytes) => fields
                    .get(watch.field)
                    .and_then(|field| field.decode(&bytes))
                    .map(|reading| {
                        any_usable = true;
                        let [min, max] = watch.expected;
                        Measurement {
                            within_range: (min..=max).contains(&reading.value),
                            reading,
                        }
                    })
                    .ok_or(Unavailable::Decode),
                Err(error @ (AdapterError::NoData | AdapterError::Protocol(_))) => {
                    Err(Unavailable::Adapter(error))
                }
                Err(error) => return Err(RecipeError::Adapter(error)),
            };
            observe(Observation {
                sample,
                ecu,
                watch,
                did,
                result,
            });
        }
        if sample < samples {
            std::thread::sleep(interval);
        }
    }
    if any_usable {
        Ok(())
    } else {
        Err(RecipeError::NoUsableSignals)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cd_transport::MemoryTransport;

    #[test]
    fn emits_a_decode_error_and_keeps_subsequent_measurements() {
        let mut vehicle = cd_sim::Vehicle::default();
        let transport = MemoryTransport::new(move |command: &[u8]| {
            if command == b"22E110" {
                Ok(b"7E9 04 62 E1 10 01\r>".to_vec())
            } else {
                vehicle.respond(command)
            }
        });
        let mut adapter = Adapter::new(transport, Duration::from_millis(250));
        adapter.initialize().unwrap();
        let overlay = Overlay::load_bundled("toyota-land-cruiser-2013").unwrap();
        let recipe = overlay.recipe("transmission").unwrap();
        let mut seen = Vec::new();
        run(&mut adapter, &overlay, recipe, 1, Duration::ZERO, |entry| {
            assert_eq!(entry.sample, 1);
            seen.push(match entry.result {
                Err(Unavailable::Decode) => "short",
                Ok(measurement) if !measurement.within_range => "outside",
                Ok(_) => "inside",
                Err(error) => panic!("{error}"),
            });
        })
        .unwrap();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[..2], ["short", "outside"]);
    }
}
