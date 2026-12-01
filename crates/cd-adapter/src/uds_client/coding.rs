use super::{UdsSession, UdsTarget};
use crate::{Adapter, Error, ReadRequest};
use cd_protocol::{obd, uds::Session, ProtocolError};
use cd_sim::Vehicle;
use cd_transport::MemoryTransport;
use std::{
    fmt::Write as _,
    fs::File,
    io,
    io::Write as _,
    time::{Duration, Instant},
};

type Responder<'a> = Box<dyn FnMut(&[u8]) -> io::Result<Vec<u8>> + Send + 'a>;
type Link<'a> = MemoryTransport<Responder<'a>>;

pub struct SimulatedCoding<'a>(Adapter<Link<'a>>);

impl<'a> SimulatedCoding<'a> {
    pub fn open(vehicle: &'a mut Vehicle, trace: Option<File>) -> Result<Self, Error> {
        vehicle.prepare_coding()?;
        let mut trace = trace;
        let started = Instant::now();
        let responder: Responder<'a> = Box::new(move |command| {
            if let Some(file) = &mut trace {
                writeln!(
                    file,
                    "{}ms TX {}",
                    started.elapsed().as_millis(),
                    String::from_utf8_lossy(command)
                )?;
                file.sync_all()?;
            }
            let result = vehicle.respond(command);
            if let Some(file) = &mut trace {
                match &result {
                    Ok(reply) => writeln!(
                        file,
                        "{}ms RX {:?}",
                        started.elapsed().as_millis(),
                        String::from_utf8_lossy(reply)
                    )?,
                    Err(err) => {
                        writeln!(file, "{}ms RX error: {err}", started.elapsed().as_millis())?
                    }
                }
                file.sync_all()?;
            }
            result
        });
        let mut adapter = Adapter::new(MemoryTransport::new(responder), Duration::from_millis(200));
        adapter.initialize()?;
        Ok(Self(adapter))
    }

    pub fn check_preconditions(&mut self) -> Result<String, Error> {
        self.0.initialize()?;
        if !self.0.capabilities().reports_stn {
            return Err(Error::Rejected(
                "coding requires simulated STN segmentation support".into(),
            ));
        }
        if self.0.command("ATIGN")? != "ON" {
            return Err(Error::Rejected(
                "ignition is not on or cannot be verified".into(),
            ));
        }
        let voltage = self.0.voltage()?;
        if !voltage.is_finite() || voltage < 12.2 {
            return Err(Error::Rejected(format!(
                "adapter voltage is {voltage:.1} V; minimum is 12.2 V"
            )));
        }
        if self.0.detect_protocol()?.protocol.standard_can_id_width() != Some(3) {
            return Err(Error::Rejected("coding requires 11-bit CAN".into()));
        }
        for (pid, zero, label) in [
            (0x0c, &[0, 0][..], "engine speed"),
            (0x0d, &[0][..], "vehicle speed"),
        ] {
            let replies = self.0.read_only().query(ReadRequest::Live(pid))?;
            if replies.is_empty()
                || replies
                    .iter()
                    .any(|r| obd::pid_response(&obd::live(pid), &r.data) != Ok(zero))
            {
                return Err(Error::Rejected(format!("{label} must be confirmed zero")));
            }
        }
        let reply = self.0.read_only().query(ReadRequest::VehicleInfo(2))?;
        let mut vin = None;
        for response in &reply {
            let current = obd::can_vin(&response.data)?;
            if vin.is_some_and(|previous| previous != current) {
                return Err(Error::Rejected("conflicting VIN replies".into()));
            }
            vin = Some(current);
        }
        vin.map(str::to_owned).ok_or(Error::NoData)
    }

    pub fn read(&mut self, target: UdsTarget, did: u16) -> Result<Vec<u8>, Error> {
        self.0.uds(target)?.read_did(did)
    }

    pub fn write_session(
        &mut self,
        target: UdsTarget,
        confirmed: bool,
    ) -> Result<WriteSession<'_, 'a>, Error> {
        if !confirmed {
            return Err(Error::Rejected(
                "an explicit coding confirmation is required".into(),
            ));
        }
        let mut session = self.0.uds(target)?;
        session.set_session(Session::Extended)?;
        Ok(WriteSession(session))
    }
}

/// A coding session can only be opened on the simulated link.
///
/// ```compile_fail
/// use cd_adapter::{Adapter, UdsTarget};
/// use cd_transport::Transport;
///
/// fn read_only<T: Transport>(adapter: &mut Adapter<T>, target: UdsTarget) {
///     adapter.uds(target).unwrap().write_did(0xe301, &[0, 2]).unwrap();
/// }
/// ```
pub struct WriteSession<'s, 'a>(UdsSession<'s, Link<'a>>);

impl WriteSession<'_, '_> {
    pub fn write_did(&mut self, did: u16, bytes: &[u8]) -> Result<(), Error> {
        if !(1..=64).contains(&bytes.len()) {
            return Err(Error::Rejected("invalid coding payload size".into()));
        }
        let mut command = format!("STPX d:2E{did:04X}");
        for byte in bytes {
            write!(&mut command, "{byte:02X}").expect("writing to a String");
        }
        let mut pending = false;
        let [high, low] = did.to_be_bytes();
        let responses = super::super::parse_response(
            &self.0.adapter.command(&command)?,
            self.0.adapter.header_width,
        )?;
        for reply in responses
            .into_iter()
            .filter(|reply| reply.source == Some(self.0.target.response_id))
        {
            match reply.data.as_slice() {
                [0x6e, h, l] if (*h, *l) == (high, low) => return Ok(()),
                [0x7f, 0x2e, 0x78] => pending = true,
                [0x7f, 0x2e, code] => return Err(negative(*code)),
                _ => {}
            }
        }
        Err(if pending {
            negative(0x78)
        } else {
            Error::NoData
        })
    }

    pub fn read_did(&mut self, did: u16) -> Result<Vec<u8>, Error> {
        self.0.read_did(did)
    }
}

fn negative(code: u8) -> Error {
    Error::Protocol(ProtocolError::NegativeResponse {
        service: 0x2e,
        code,
    })
}
