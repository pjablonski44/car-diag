use crate::Result;
use cd_adapter::{Adapter, CanBus, Protocol, UdsTarget};
use cd_db::overlay::{self, Did, Overlay, Signal};
use cd_diag::{oem, recipe};
use cd_transport::Transport;
use clap::{Args, Subcommand, ValueEnum};
use std::time::Duration;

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
    /// HS-CAN bus bitrate in bit/s (default: 500000 for OEM reads).
    #[arg(long, value_enum)]
    can_bitrate: Option<CanBitrate>,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum CanBitrate {
    #[value(name = "250000")]
    K250,
    #[value(name = "500000")]
    K500,
}

impl CanBitrate {
    fn protocol(self) -> Protocol {
        match self {
            Self::K250 => Protocol::Can11Bit250,
            Self::K500 => Protocol::Can11Bit500,
        }
    }
}

pub enum Run {
    Read {
        can_bitrate: Option<CanBitrate>,
        did: u16,
        target: UdsTarget,
        overlay: Option<(Overlay, String)>,
    },
    Recipe {
        can_bitrate: Option<CanBitrate>,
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
        let can_bitrate = overlay.can_bitrate;
        let (target, overlay) = if let Some(selector) = &overlay.overlay {
            let overlay = oem::load_overlay(selector, sim)
                .map_err(|err| -> Box<dyn std::error::Error> { err })?;
            let ecu_id = ecu
                .as_ref()
                .ok_or("--overlay requires --ecu for a DID read")?;
            let (target, _) = oem::read_target(&overlay, ecu_id, *did, sim)
                .map_err(|err| -> Box<dyn std::error::Error> { err })?;
            (target, Some((overlay, ecu_id.clone())))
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
                    addressing: Default::default(),
                },
                None,
            )
        };
        Ok(Self::Read {
            can_bitrate,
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
        let can_bitrate = overlay.can_bitrate;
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
        let overlay = oem::load_overlay(selector, sim)
            .map_err(|err| -> Box<dyn std::error::Error> { err })?;
        oem::select_recipe(&overlay, name, sim)
            .map_err(|err| -> Box<dyn std::error::Error> { err })?;
        Ok(Self::Recipe {
            can_bitrate,
            overlay,
            name: name.clone(),
            samples: *samples,
            interval_ms: *interval_ms,
        })
    }

    pub fn execute<T: Transport>(self, adapter: &mut Adapter<T>) -> Result<()> {
        let can_bitrate = match &self {
            Self::Read { can_bitrate, .. } | Self::Recipe { can_bitrate, .. } => *can_bitrate,
        };
        if let Some(bitrate) = can_bitrate {
            adapter.select_standard_protocol(bitrate.protocol())?;
        }
        match self {
            Self::Read {
                can_bitrate: _,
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
                can_bitrate: _,
                overlay,
                name,
                samples,
                interval_ms,
            } => {
                print_overlay(&overlay);
                let recipe = overlay.recipe(&name).ok_or("missing recipe metadata")?;
                println!("Recipe {}: {}", recipe.id, recipe.description);
                let mut last_sample = 0;
                recipe::run(
                    adapter,
                    &overlay,
                    recipe,
                    samples,
                    Duration::from_millis(interval_ms),
                    |observation| {
                        if observation.sample != last_sample {
                            last_sample = observation.sample;
                            println!("Sample {last_sample}");
                        }
                        print_observation(observation);
                    },
                )?;
                Ok(())
            }
        }
    }
}

fn print_observation(observation: recipe::Observation<'_>) {
    let recipe::Observation {
        ecu,
        watch,
        did,
        result,
        ..
    } = observation;
    if let Some(did) = did {
        print_did(did);
    }
    let name = match watch.signal {
        Signal::Did { id } => format!("DID {id:04X}"),
        Signal::Pid { id } => format!("PID {id:02X}"),
    };
    match result {
        Ok(recipe::Measurement {
            reading,
            within_range,
        }) => {
            let [min, max] = watch.expected;
            let status = if within_range {
                "within range"
            } else {
                "outside range"
            };
            println!(
                "{} {name}: {} = {:.3} {} ({status}; expected {min}–{max})",
                ecu.name, reading.label, reading.value, reading.unit,
            );
        }
        Err(error) => println!("{} {name}: unavailable ({error})", ecu.name),
    }
    println!("  {}", watch.interpretation);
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
            can_bitrate: None,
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
