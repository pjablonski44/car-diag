use crate::Result;
use cd_adapter::{Adapter, CanBus, UdsTarget};
use cd_db::{
    overlay::{self, Did, Ecu, Overlay, Signal},
    vehicle::Bus,
    Field,
};
use cd_transport::Transport;
use clap::{Args, Subcommand, ValueEnum};
use std::{path::PathBuf, time::Duration};

#[derive(Subcommand)]
pub enum UdsAction {
    /// Read one hexadecimal DID, e.g. F190.
    Read {
        #[arg(value_parser = hex)]
        did: u16,
        #[command(flatten)]
        overlay: OverlayArgs,
        #[arg(long, requires = "overlay")]
        ecu: Option<String>,
        #[arg(long, value_parser = hex, conflicts_with = "overlay")]
        request_id: Option<u16>,
        #[arg(long, value_parser = hex, conflicts_with = "overlay")]
        response_id: Option<u16>,
        #[arg(long, value_enum, conflicts_with = "overlay")]
        bus: Option<BusArg>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum BusArg {
    HsCan,
    MsCan,
}

#[derive(Subcommand)]
pub enum RecipeAction {
    /// Sample the named recipe and print each observation.
    Run {
        name: String,
        #[command(flatten)]
        overlay: OverlayArgs,
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u16).range(1..))]
        samples: u16,
        #[arg(long, default_value_t = 500)]
        interval_ms: u64,
    },
}

#[derive(Args)]
pub struct OverlayArgs {
    /// Bundled overlay ID or path to an overlay JSON file.
    #[arg(long)]
    overlay: Option<String>,
}

pub enum Run {
    Read {
        did: u16,
        target: UdsTarget,
        overlay: Option<(Overlay, String)>,
    },
    Recipe {
        overlay: Overlay,
        name: String,
        samples: u16,
        interval_ms: u64,
    },
}

impl Run {
    pub fn read(action: &UdsAction, sim: bool) -> Result<Self> {
        let UdsAction::Read {
            did,
            overlay,
            ecu,
            request_id,
            response_id,
            bus,
        } = action;
        let (target, overlay) = if let Some(selector) = &overlay.overlay {
            let overlay = load(selector, sim)?;
            let ecu_id = ecu
                .as_ref()
                .ok_or("--overlay requires --ecu for a DID read")?;
            let ecu = overlay.ecu(ecu_id).ok_or("ECU not found in overlay")?;
            let definition = ecu.did(*did).ok_or("DID not found for this overlay ECU")?;
            if !sim && (!overlay.verified || !definition.verified) {
                return Err("unverified overlay/DID: use --sim or a verified definition".into());
            }
            (target(ecu), Some((overlay, ecu_id.clone())))
        } else {
            (
                UdsTarget {
                    bus: match bus {
                        Some(BusArg::MsCan) => CanBus::MsCan,
                        Some(BusArg::HsCan) | None => CanBus::HsCan,
                    },
                    request_id: u32::from(
                        request_id.ok_or("provide --request-id or select --overlay and --ecu")?,
                    ),
                    response_id: u32::from(
                        response_id.ok_or("provide --response-id or select --overlay and --ecu")?,
                    ),
                },
                None,
            )
        };
        Ok(Self::Read {
            did: *did,
            target,
            overlay,
        })
    }

    pub fn recipe(action: &RecipeAction, sim: bool) -> Result<Self> {
        let RecipeAction::Run {
            name,
            overlay,
            samples,
            interval_ms,
        } = action;
        let selector = overlay
            .overlay
            .as_deref()
            .or_else(|| {
                sim.then(|| {
                    overlay::bundled()
                        .iter()
                        .find(|overlay| overlay.recipe(name).is_some())
                })
                .flatten()
                .map(|overlay| overlay.id.as_str())
            })
            .ok_or("select a recipe overlay with --overlay")?;
        let overlay = load(selector, sim)?;
        let recipe = overlay.recipe(name).ok_or("recipe not found in overlay")?;
        if !sim && (!overlay.verified || recipe.watches.iter().any(|watch| {
            matches!(watch.signal, Signal::Did { id } if
                !overlay.ecu(&watch.ecu).and_then(|ecu| ecu.did(id)).is_some_and(|did| did.verified))
        })) {
            return Err("unverified overlay/DID: use --sim or verified definitions".into());
        }
        Ok(Self::Recipe {
            overlay,
            name: name.clone(),
            samples: *samples,
            interval_ms: *interval_ms,
        })
    }

    pub fn execute<T: Transport>(self, adapter: &mut Adapter<T>) -> Result<()> {
        match self {
            Self::Read {
                did,
                target,
                overlay,
            } => {
                let data = adapter.uds(target)?.read_did(did)?;
                println!(
                    "{} {:03X} DID {did:04X}: {data:02X?}",
                    target.bus, target.response_id
                );
                if let Some((overlay, ecu)) = overlay {
                    print_overlay(&overlay);
                    let definition = overlay
                        .ecu(&ecu)
                        .and_then(|ecu| ecu.did(did))
                        .ok_or("missing DID metadata")?;
                    print_did(definition);
                    for field in &definition.fields {
                        let reading = field
                            .decode(&data)
                            .ok_or("DID data does not match overlay field")?;
                        println!("{}: {} {}", reading.label, reading.value, reading.unit);
                    }
                }
                Ok(())
            }
            Self::Recipe {
                overlay,
                name,
                samples,
                interval_ms,
            } => {
                print_overlay(&overlay);
                let recipe = overlay.recipe(&name).ok_or("missing recipe metadata")?;
                println!("Recipe {}: {}", recipe.id, recipe.description);
                let mut successes = 0;
                for index in 0..samples {
                    println!("Sample {}", index + 1);
                    for watch in &recipe.watches {
                        let ecu = overlay.ecu(&watch.ecu).ok_or("missing ECU metadata")?;
                        let mut session = adapter.uds(target(ecu))?;
                        let (name, data, fields): (String, _, &[Field]) = match watch.signal {
                            Signal::Did { id } => {
                                let definition = ecu.did(id).ok_or("missing DID metadata")?;
                                print_did(definition);
                                (
                                    format!("DID {id:04X}"),
                                    session.read_did(id),
                                    &definition.fields,
                                )
                            }
                            Signal::Pid { id } => {
                                let definition =
                                    cd_db::generic().pid(id).ok_or("missing PID metadata")?;
                                (
                                    format!("PID {id:02X}"),
                                    session.read_pid(id),
                                    &definition.fields,
                                )
                            }
                        };
                        let [min, max] = watch.expected;
                        match data {
                            Ok(bytes) => {
                                if let Some(reading) = fields
                                    .get(watch.field)
                                    .and_then(|field| field.decode(&bytes))
                                {
                                    let status = if (min..=max).contains(&reading.value) {
                                        "within range"
                                    } else {
                                        "outside range"
                                    };
                                    println!(
                                        "{} {name}: {} = {:.3} {} ({status}; expected {min}–{max})",
                                        ecu.name, reading.label, reading.value, reading.unit
                                    );
                                    successes += 1;
                                } else {
                                    println!("{} {name}: unavailable (reply data does not match recipe field)", ecu.name);
                                }
                            }
                            Err(
                                err @ (cd_adapter::Error::NoData | cd_adapter::Error::Protocol(_)),
                            ) => println!("{} {name}: unavailable ({err})", ecu.name),
                            Err(err) => return Err(err.into()),
                        }
                        println!("  {}", watch.interpretation);
                    }
                    if index + 1 < samples {
                        std::thread::sleep(Duration::from_millis(interval_ms));
                    }
                }
                if successes == 0 {
                    return Err("no recipe signals returned usable data".into());
                }
                Ok(())
            }
        }
    }
}

fn load(selector: &str, sim: bool) -> Result<Overlay> {
    let path = PathBuf::from(selector);
    let overlay = if let Some(overlay) = overlay::bundled().iter().find(|item| item.id == selector)
    {
        Overlay::load_bundled(&overlay.id)?
    } else {
        Overlay::load(&path)?
    };
    if overlay.simulator_only && !sim {
        return Err("unverified simulator-only overlay: use --sim; it does not contain real OEM addresses or DIDs".into());
    }
    Ok(overlay)
}

fn target(ecu: &Ecu) -> UdsTarget {
    UdsTarget {
        bus: match ecu.bus {
            Bus::HsCan => CanBus::HsCan,
            Bus::MsCan => CanBus::MsCan,
        },
        request_id: ecu.request_id,
        response_id: ecu.response_id,
    }
}

fn print_overlay(overlay: &Overlay) {
    let vehicle = &overlay.vehicle;
    println!(
        "Overlay {}: {} {} {} {} ({})",
        overlay.id,
        vehicle.make,
        vehicle.model,
        vehicle.year,
        vehicle.engine,
        status(overlay.verified)
    );
    println!("Source: {}", overlay.source);
}

fn print_did(did: &Did) {
    println!("{} ({})", did.description, status(did.verified));
    println!("  Source: {}", did.source);
    for hint in &did.hints {
        println!("  {hint}");
    }
}

fn status(verified: bool) -> &'static str {
    if verified {
        "verified"
    } else {
        "unverified"
    }
}

fn hex(value: &str) -> std::result::Result<u16, String> {
    let digits = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if digits.is_empty() || digits.len() > 4 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("invalid hexadecimal identifier {value:?}"));
    }
    u16::from_str_radix(digits, 16).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cd_transport::MemoryTransport;

    #[test]
    fn short_positive_did_does_not_abort_the_recipe() {
        let mut vehicle = cd_sim::Vehicle::default();
        let mut later_read = false;
        let transport = MemoryTransport::new(|command: &[u8]| {
            if command == b"22E110" {
                return Ok(b"7E9 04 62 E1 10 01\r>".to_vec());
            }
            if command == b"22E111" {
                later_read = true;
            }
            vehicle.respond(command)
        });
        let mut adapter = Adapter::new(transport, Duration::from_millis(250));
        adapter.initialize().unwrap();
        Run::Recipe {
            overlay: Overlay::load_bundled("toyota-land-cruiser-2013").unwrap(),
            name: "transmission".into(),
            samples: 1,
            interval_ms: 0,
        }
        .execute(&mut adapter)
        .unwrap();
        assert!(later_read);
    }
}
