use cd_adapter::{Adapter, CanBus, Error, Protocol, ReadRequest, UdsTarget};
use cd_db::vehicle::{Bus, EcuProfile};
use cd_protocol::{obd, Mode, ProtocolError};
use cd_transport::Transport;

pub struct EcuTarget<'a> {
    pub name: &'a str,
    pub bus: Bus,
    pub request_id: u32,
    pub response_id: u32,
}

pub enum ProbeResult<'a> {
    Functional(Option<u32>),
    PhysicalUnsupported,
    MsCanSkipped(&'a EcuTarget<'a>),
    Physical {
        target: &'a EcuTarget<'a>,
        result: Result<bool, Error>,
    },
}

pub fn probe_named(
    adapter: &mut Adapter<impl Transport>,
    target: UdsTarget,
) -> Result<bool, Error> {
    let mut session = adapter.uds(target)?;
    let response = match target.bus {
        CanBus::HsCan => session.read_pid(0).map(|bytes| bytes.len() == 4),
        CanBus::MsCan => session.read_dtcs(0xff).map(|_| true),
    };
    match response {
        Ok(confirmed) => Ok(confirmed),
        Err(Error::NoData) => Ok(false),
        Err(error) => Err(error),
    }
}

impl<'a> EcuTarget<'a> {
    pub fn from_profile(ecu: &'a EcuProfile, default_bus: CanBus) -> Self {
        let bus = ecu.bus.unwrap_or(match default_bus {
            CanBus::HsCan => Bus::HsCan,
            CanBus::MsCan => Bus::MsCan,
        });
        Self {
            name: &ecu.name,
            bus,
            request_id: ecu.request_id,
            response_id: ecu.response_id,
        }
    }

    pub fn address(&self) -> UdsTarget {
        UdsTarget {
            bus: match self.bus {
                Bus::HsCan => CanBus::HsCan,
                Bus::MsCan => CanBus::MsCan,
            },
            request_id: self.request_id,
            response_id: self.response_id,
            addressing: Default::default(),
        }
    }
}

pub fn probe(
    adapter: &mut Adapter<impl Transport>,
    protocol: Protocol,
    targets: &[EcuTarget<'_>],
    mut report: impl FnMut(ProbeResult<'_>),
) -> super::Result<()> {
    let supported = |data: &[u8]| matches!(data, [0x41, 0, _, _, _, _]);
    let replies = adapter.read_only().query(ReadRequest::Live(0))?;
    if !replies.iter().any(|r| supported(&r.data)) {
        return Err("no ECU confirmed a functional Mode 01 PID 00 request".into());
    }
    for reply in replies.into_iter().filter(|r| supported(&r.data)) {
        report(ProbeResult::Functional(reply.source));
    }
    if protocol.standard_can_id_width() != Some(3) {
        report(ProbeResult::PhysicalUnsupported);
        return Ok(());
    }
    let result = (|| {
        for target in targets {
            if target.bus == Bus::MsCan {
                report(ProbeResult::MsCanSkipped(target));
                continue;
            }
            if target.request_id == 0x7df {
                report(ProbeResult::Physical {
                    target,
                    result: Ok(false),
                });
                continue;
            }
            adapter.set_header(target.request_id)?;
            if protocol == Protocol::SocketCan11Bit {
                adapter.set_rx_filter(Some(target.response_id))?;
            }
            let result = match adapter.read_only().query(ReadRequest::Live(0)) {
                Ok(replies) => Ok(replies
                    .iter()
                    .any(|r| r.source == Some(target.response_id) && supported(&r.data))),
                Err(Error::NoData) => Ok(false),
                Err(err) => Err(err),
            };
            report(ProbeResult::Physical { target, result });
        }
        Ok::<_, Error>(())
    })();
    let restore = adapter.set_header(0x7df);
    result?;
    restore?;
    Ok(())
}

pub struct Reply<T> {
    pub source: Option<u32>,
    pub value: Result<T, ProtocolError>,
}

fn read<T>(
    adapter: &mut Adapter<impl Transport>,
    request: ReadRequest,
    decode: impl Fn(&[u8]) -> Result<T, ProtocolError>,
) -> Result<Vec<Reply<T>>, Error> {
    match adapter.read_only().query(request) {
        Ok(replies) => Ok(replies
            .into_iter()
            .map(|reply| Reply {
                source: reply.source,
                value: decode(&reply.data),
            })
            .collect()),
        Err(Error::NoData) => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}

pub fn dtcs(
    adapter: &mut Adapter<impl Transport>,
    mode: Mode,
    request: ReadRequest,
    protocol: Protocol,
) -> Result<Vec<Reply<Vec<String>>>, Error> {
    read(adapter, request, |data| {
        obd::dtcs(mode, data, protocol.standard_can_id_width().is_some())
    })
}

pub fn pid(adapter: &mut Adapter<impl Transport>, pid: u8) -> Result<Vec<Reply<Vec<u8>>>, Error> {
    read(adapter, ReadRequest::Live(pid), |data| {
        obd::pid_response(&obd::live(pid), data).map(<[u8]>::to_vec)
    })
}

pub fn vin(adapter: &mut Adapter<impl Transport>) -> Result<Vec<Reply<String>>, Error> {
    read(adapter, ReadRequest::VehicleInfo(2), |data| {
        obd::can_vin(data).map(str::to_owned)
    })
}

#[derive(Clone, Debug)]
pub struct Fault {
    pub category: &'static str,
    pub source: Option<u32>,
    pub code: Option<String>,
    pub description: String,
    pub permanent: bool,
}

pub fn faults(
    adapter: &mut Adapter<impl Transport>,
    protocol: Protocol,
    categories: &[(Mode, ReadRequest, &'static str)],
) -> Result<Vec<Fault>, Error> {
    let mut rows = Vec::new();
    for &(mode, request, category) in categories {
        let row = |source, code, description| Fault {
            category,
            source,
            code,
            description,
            permanent: mode == Mode::PermanentDtcs,
        };
        let replies = dtcs(adapter, mode, request, protocol)?;
        if replies.is_empty() {
            rows.push(row(
                None,
                None,
                "No reply (not equivalent to zero codes)".into(),
            ));
        }
        for reply in replies {
            match reply.value {
                Ok(codes) if codes.is_empty() => {
                    rows.push(row(reply.source, None, "No codes reported".into()));
                }
                Ok(codes) => rows.extend(codes.into_iter().map(|code| {
                    let description = cd_db::generic()
                        .dtc_description(&code)
                        .unwrap_or("No generic description; consult vehicle documentation.");
                    row(reply.source, Some(code), description.into())
                })),
                Err(err) => rows.push(row(
                    reply.source,
                    None,
                    format!("Could not decode reply: {err}"),
                )),
            }
        }
    }
    Ok(rows)
}

pub fn export_faults(path: &std::path::Path, faults: &[Fault]) -> super::Result<()> {
    use std::io::Write;
    if faults.is_empty() {
        return Err("read faults before exporting a report".into());
    }
    let mut file = super::new_private_file(path)?;
    writeln!(file, "Car Diag read-only emissions DTC report")?;
    for fault in faults {
        let ecu = fault
            .source
            .map_or_else(|| "—".into(), |id| super::source(Some(id)));
        let code = fault.code.as_deref().unwrap_or("—");
        writeln!(
            file,
            "{} | {ecu} | {code} | {}",
            fault.category, fault.description
        )?;
    }
    file.sync_all()?;
    Ok(())
}

#[derive(Debug)]
pub struct FreezeFrame {
    pub source: u32,
    pub code: String,
    pub values: Vec<String>,
}

pub fn freeze_frames(
    adapter: &mut Adapter<impl Transport>,
    index: u8,
    pid: u8,
) -> Result<Vec<FreezeFrame>, Error> {
    let read_snapshot = |adapter: &mut Adapter<_>, pid| {
        read(adapter, ReadRequest::FreezeFrame { pid, index }, |data| {
            obd::pid_response(&obd::freeze_frame(pid, index), data).map(<[u8]>::to_vec)
        })
    };
    let mut frames = Vec::new();
    let triggers = read_snapshot(adapter, 2)?;
    for reply in &triggers {
        let Some(source) = reply.source else { continue };
        let Ok(bytes) = &reply.value else { continue };
        let Ok(code_bytes) = <[u8; 2]>::try_from(bytes.as_slice()) else {
            continue;
        };
        if code_bytes == [0, 0] || triggers.iter().filter(|r| r.source == Some(source)).count() != 1
        {
            continue;
        }
        frames.push(FreezeFrame {
            source,
            code: obd::decode_dtc(code_bytes),
            values: Vec::new(),
        });
    }
    if frames.is_empty() || pid == 2 {
        return Ok(frames);
    }
    let readings = read_snapshot(adapter, pid)?;
    for frame in &mut frames {
        let mut matching = readings
            .iter()
            .filter(|reply| reply.source == Some(frame.source));
        if let Some(reply) = matching.next().filter(|_| matching.next().is_none()) {
            if let Ok(data) = &reply.value {
                if let Some(values) = cd_db::generic()
                    .pid(pid)
                    .and_then(|definition| definition.decode(data))
                {
                    frame.values.extend(values.iter().map(|reading| {
                        format!("{}: {:.2} {}", reading.label, reading.value, reading.unit)
                    }));
                } else {
                    frame.values.push(format!(
                        "Raw PID {pid:02X}: {data:02X?} (no usable unit decoder)"
                    ));
                }
            }
        }
    }
    Ok(frames)
}

pub fn freeze_frame_lines(frames: &[FreezeFrame], index: u8, pid: u8) -> Vec<String> {
    if frames.is_empty() {
        return vec![format!(
            "Frame {index}: no attributable freeze frame reported."
        )];
    }
    frames
        .iter()
        .map(|frame| {
            let detail = if pid == 2 {
                "trigger code only".into()
            } else if frame.values.is_empty() {
                format!("PID {pid:02X} unavailable")
            } else {
                frame.values.join("; ")
            };
            format!(
                "{} · frame {index} · {} · {detail}",
                super::source(Some(frame.source)),
                frame.code
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declared_bus_overrides_the_connection_default() {
        let mut ecu: EcuProfile =
            serde_json::from_str(r#"{"name":"test","request_id":2016,"response_id":2024}"#)
                .unwrap();
        assert_eq!(
            EcuTarget::from_profile(&ecu, CanBus::MsCan).address().bus,
            CanBus::MsCan
        );
        ecu.bus = Some(Bus::HsCan);
        assert_eq!(
            EcuTarget::from_profile(&ecu, CanBus::MsCan).address().bus,
            CanBus::HsCan
        );
        ecu.bus = Some(Bus::MsCan);
        assert_eq!(
            EcuTarget::from_profile(&ecu, CanBus::HsCan).address().bus,
            CanBus::MsCan
        );
    }
}
