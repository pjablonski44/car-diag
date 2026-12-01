use super::{UdsSession, UdsTarget};
use crate::{Adapter, Capabilities, Error, Protocol, ReadRequest, Response};
use cd_protocol::{uds::Session, ProtocolError};
use cd_sim::Vehicle;
use cd_transport::{MemoryTransport, RecordingTransport};
use std::{fmt::Write as _, fs::File, io, io::Write, time::Duration};

type Responder<'a> = Box<dyn FnMut(&[u8]) -> io::Result<Vec<u8>> + Send + 'a>;
type Link<'a> = RecordingTransport<MemoryTransport<Responder<'a>>, Box<dyn Write + Send>>;

struct DurableTrace(File);

impl Write for DurableTrace {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.sync_all()
    }
}

pub struct SimulatedCoding<'a>(Adapter<Link<'a>>);

impl<'a> SimulatedCoding<'a> {
    pub fn open(vehicle: &'a mut Vehicle, trace: Option<File>) -> Result<Self, Error> {
        vehicle.prepare_coding()?;
        let responder: Responder<'a> = Box::new(move |command| vehicle.respond(command));
        let output: Box<dyn Write + Send> = match trace {
            Some(file) => Box::new(DurableTrace(file)),
            None => Box::new(io::sink()),
        };
        let transport = RecordingTransport::new(MemoryTransport::new(responder), output);
        let mut adapter = Adapter::new(transport, Duration::from_millis(200));
        adapter.initialize()?;
        Ok(Self(adapter))
    }

    pub fn reset_obd(&mut self) -> Result<Capabilities, Error> {
        self.0.initialize()?;
        Ok(self.0.capabilities())
    }

    pub fn ignition_on(&mut self) -> Result<Option<bool>, Error> {
        Ok(match self.0.command("ATIGN")?.as_str() {
            "ON" => Some(true),
            "OFF" => Some(false),
            _ => None,
        })
    }

    pub fn voltage(&mut self) -> Result<f32, Error> {
        self.0.voltage()
    }

    pub fn detect_protocol(&mut self) -> Result<Protocol, Error> {
        Ok(self.0.detect_protocol()?.protocol)
    }

    pub fn read_obd(&mut self, request: ReadRequest) -> Result<Vec<Response>, Error> {
        self.0.read_only().query(request)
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
