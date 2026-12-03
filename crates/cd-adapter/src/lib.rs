use cd_protocol::{isotp::Reassembler, obd, positive_response, uds, Mode, ProtocolError};
pub use cd_transport::CanAddressing;
use cd_transport::Transport;
use std::{
    collections::HashMap,
    fmt, io,
    time::{Duration, Instant},
};

mod uds_client;
pub use uds_client::{
    coding::{SimulatedCoding, WriteSession},
    CanBus, UdsSession, UdsTarget,
};

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Timeout,
    NoData,
    Rejected(String),
    Malformed(String),
    Protocol(ProtocolError),
    BusUnavailable(CanBus),
    BusUnconfirmed(CanBus),
    WorkerClosed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::Timeout => f.write_str("adapter did not return its prompt before the timeout"),
            Self::NoData => f.write_str("NO DATA (no reply to this request)"),
            Self::Rejected(reply) => write!(f, "adapter rejected the command: {reply}"),
            Self::Malformed(reply) => write!(f, "invalid adapter reply: {reply}"),
            Self::Protocol(err) => write!(f, "{err}"),
            Self::BusUnavailable(bus) => write!(f, "{bus} bus unavailable on this adapter"),
            Self::BusUnconfirmed(bus) => {
                write!(f, "could not confirm bus ({bus}); check adapter firmware")
            }
            Self::WorkerClosed => f.write_str("adapter worker is closed"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<ProtocolError> for Error {
    fn from(err: ProtocolError) -> Self {
        Self::Protocol(err)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    J1850Pwm,
    J1850Vpw,
    Iso9141,
    KwpSlow,
    KwpFast,
    Can11Bit500,
    Can29Bit500,
    Can11Bit250,
    Can29Bit250,
    SocketCan11Bit,
    J1939,
    UserCan(u8),
}

impl Protocol {
    fn can_250(self) -> bool {
        matches!(self, Self::Can11Bit250 | Self::Can29Bit250)
    }

    pub fn standard_can_id_width(self) -> Option<usize> {
        match self {
            Self::Can11Bit500 | Self::Can11Bit250 | Self::SocketCan11Bit => Some(3),
            Self::Can29Bit500 | Self::Can29Bit250 => Some(8),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectedProtocol {
    pub protocol: Protocol,
    pub automatic: bool,
}

fn protocol_number(value: &str) -> Result<Option<DetectedProtocol>, Error> {
    let (automatic, number) = match value.trim().as_bytes() {
        [b'A', number] => (true, *number),
        [number] => (false, *number),
        _ => return Err(Error::Malformed(value.into())),
    };
    let protocol = match number {
        b'0' => return Ok(None),
        b'1' => Protocol::J1850Pwm,
        b'2' => Protocol::J1850Vpw,
        b'3' => Protocol::Iso9141,
        b'4' => Protocol::KwpSlow,
        b'5' => Protocol::KwpFast,
        b'6' => Protocol::Can11Bit500,
        b'7' => Protocol::Can29Bit500,
        b'8' => Protocol::Can11Bit250,
        b'9' => Protocol::Can29Bit250,
        b'A' => Protocol::J1939,
        b'B' | b'C' => Protocol::UserCan(number - b'A' + 10),
        _ => return Err(Error::Malformed(value.into())),
    };
    Ok(Some(DetectedProtocol {
        protocol,
        automatic,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub ati: String,
    pub sti: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub reports_stn: bool,
    pub can_rx_filter: bool,
    pub can_flow_control: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Response {
    pub source: Option<u32>,
    pub data: Vec<u8>,
}

pub struct Adapter<T> {
    link: ElmLink<T>,
    identity: Option<Identity>,
    capabilities: Capabilities,
    protocol: Option<DetectedProtocol>,
    header_width: Option<usize>,
    uds_bus: Option<(CanBus, bool, bool)>,
    hs_can_250: bool,
    elm_extended: bool,
    native_can: bool,
    native_tx: u32,
    native_rx: Option<u32>,
}

struct ElmLink<T> {
    transport: T,
    timeout: Duration,
    awaiting_prompt: bool,
}

impl<T: Transport> Adapter<T> {
    pub fn new(mut transport: T, timeout: Duration) -> Self {
        let native_can = transport.can_diagnostics().is_some();
        Self {
            link: ElmLink {
                transport,
                timeout,
                awaiting_prompt: false,
            },
            identity: None,
            capabilities: Capabilities::default(),
            protocol: None,
            header_width: None,
            uds_bus: None,
            hs_can_250: false,
            elm_extended: false,
            native_can,
            native_tx: 0x7df,
            native_rx: None,
        }
    }

    pub fn initialize(&mut self) -> Result<Identity, Error> {
        self.header_width = None;
        self.uds_bus = None;
        self.hs_can_250 = false;
        self.protocol = None;
        self.capabilities = Capabilities::default();
        self.identity = None;
        if self.native_can {
            self.native_tx = 0x7df;
            self.native_rx = None;
            self.header_width = Some(3);
            self.capabilities.can_rx_filter = true;
            self.capabilities.can_flow_control = true;
            let identity = Identity {
                ati: "Linux SocketCAN ISO-TP".into(),
                sti: None,
            };
            self.identity = Some(identity.clone());
            return Ok(identity);
        }
        self.command("ATZ")?;
        self.elm_extended = false;
        for command in ["ATE0", "ATL0", "ATS1", "ATH0", "ATSP0"] {
            self.expect_ok(command)?;
        }
        let ati = self.command("ATI")?;
        let sti = match self.command("STI") {
            Ok(identifier)
                if identifier.starts_with("STN") || identifier.starts_with("OBDLink") =>
            {
                Some(identifier)
            }
            Ok(_) | Err(Error::Rejected(_)) | Err(Error::NoData) => None,
            Err(err) => return Err(err),
        };
        self.capabilities.reports_stn = sti.is_some();
        let identity = Identity { ati, sti };
        self.identity = Some(identity.clone());
        Ok(identity)
    }

    pub fn initialize_serial(&mut self, starting_baud: u32) -> Result<(Identity, u32), Error> {
        match self.initialize() {
            Ok(identity) => Ok((identity, starting_baud)),
            Err(mut last @ (Error::Timeout | Error::Malformed(_) | Error::Rejected(_))) => {
                for baud in [38400, 115200] {
                    if baud == starting_baud {
                        continue;
                    }
                    self.link.transport.set_baud_rate(baud)?;
                    self.link.awaiting_prompt = false;
                    match self.initialize() {
                        Ok(identity) => return Ok((identity, baud)),
                        Err(err) => last = err,
                    }
                }
                Err(last)
            }
            Err(err) => Err(err),
        }
    }

    pub fn identity(&self) -> Option<&Identity> {
        self.identity.as_ref()
    }

    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    pub fn protocol(&self) -> Option<DetectedProtocol> {
        self.protocol
    }

    pub fn voltage(&mut self) -> Result<f32, Error> {
        if self.native_can {
            return Err(Error::Rejected(
                "SocketCAN does not measure adapter supply voltage".into(),
            ));
        }
        let reply = self.command("ATRV")?;
        reply
            .strip_suffix('V')
            .and_then(|value| value.trim().parse::<f32>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
            .ok_or(Error::Malformed(reply))
    }

    pub fn detect_protocol(&mut self) -> Result<DetectedProtocol, Error> {
        let replies = self.request(&[1, 0])?;
        let protocol = if self.native_can {
            Some(DetectedProtocol {
                protocol: Protocol::SocketCan11Bit,
                automatic: false,
            })
        } else {
            protocol_number(&self.command("ATDPN")?)?
        };
        if !replies
            .iter()
            .any(|reply| matches!(reply.data.as_slice(), [0x41, 0, _, _, _, _]))
        {
            return Err(Error::Malformed("no positive Mode 01 PID 00 reply".into()));
        }
        let detected =
            protocol.ok_or_else(|| Error::Malformed("adapter reported protocol 0".into()))?;
        if let Some(width) = detected
            .protocol
            .standard_can_id_width()
            .filter(|_| !self.native_can)
        {
            self.expect_ok("ATCAF1")?;
            self.expect_ok("ATH1")?;
            self.header_width = Some(width);
            self.capabilities.can_rx_filter = self.probe_ok("ATCRA")?;
            self.capabilities.can_flow_control = self.probe_ok("ATCFC1")?;
        }
        self.protocol = Some(detected);
        self.hs_can_250 = detected.protocol.can_250();
        Ok(detected)
    }

    pub fn select_standard_protocol(&mut self, protocol: Protocol) -> Result<(), Error> {
        self.set_standard_protocol(protocol)?;
        self.hs_can_250 = protocol.can_250();
        self.uds_bus = None;
        Ok(())
    }

    fn set_standard_protocol(&mut self, protocol: Protocol) -> Result<(), Error> {
        let number = match protocol {
            Protocol::J1850Pwm => 1,
            Protocol::J1850Vpw => 2,
            Protocol::Iso9141 => 3,
            Protocol::KwpSlow => 4,
            Protocol::KwpFast => 5,
            Protocol::Can11Bit500 => 6,
            Protocol::Can29Bit500 => 7,
            Protocol::Can11Bit250 => 8,
            Protocol::Can29Bit250 => 9,
            _ => return Err(Error::Rejected("unsupported manual OBD protocol".into())),
        };
        self.expect_ok("ATM0")?;
        self.expect_ok(&format!("ATTP{number}"))
    }

    pub fn set_header(&mut self, id: u32) -> Result<(), Error> {
        let width = self.validate_can_id(id)?;
        if self.native_can {
            self.native_tx = id;
            if id == 0x7df {
                self.native_rx = None;
            }
            return Ok(());
        }
        self.expect_ok(&format!("ATSH{id:0width$X}"))
    }

    pub fn set_rx_filter(&mut self, id: Option<u32>) -> Result<(), Error> {
        if !self.capabilities.can_rx_filter {
            return Err(Error::Rejected("CAN receive filter unavailable".into()));
        }
        if self.native_can {
            if let Some(id) = id {
                self.validate_can_id(id)?;
            }
            self.native_rx = id;
            return Ok(());
        }
        match id {
            Some(id) => {
                let width = self.validate_can_id(id)?;
                self.expect_ok(&format!("ATCRA{id:0width$X}"))
            }
            None => self.expect_ok("ATCRA"),
        }
    }

    pub fn read_only(&mut self) -> ReadSession<'_, T> {
        ReadSession(self)
    }

    pub fn expect_dtc_clear(&mut self, confirmed: bool) -> Option<ConfirmedDtcClear<'_, T>> {
        (confirmed && !self.native_can).then_some(ConfirmedDtcClear(self))
    }

    fn request(&mut self, data: &[u8]) -> Result<Vec<Response>, Error> {
        if self.elm_extended || self.uds_bus.is_some_and(|(_, can_29bit, _)| can_29bit) {
            return Err(Error::Rejected(
                "reinitialize before non-overlay requests".into(),
            ));
        }
        if let Some(can) = self.link.transport.can_diagnostics() {
            let replies = can.query(self.native_tx, self.native_rx, data)?;
            if replies.is_empty() {
                return Err(Error::NoData);
            }
            return Ok(replies
                .into_iter()
                .map(|reply| Response {
                    source: Some(reply.id),
                    data: reply.data,
                })
                .collect());
        }
        self.elm_request(data, None)
    }

    fn elm_request(&mut self, data: &[u8], address: Option<u8>) -> Result<Vec<Response>, Error> {
        use std::fmt::Write;
        if !(1..=7).contains(&data.len()) {
            return Err(Error::Malformed(
                "request must contain 1–7 bytes; adapter handles CAN framing".into(),
            ));
        }
        let mut command = String::with_capacity(data.len() * 2);
        for byte in data {
            write!(command, "{byte:02X}").expect("writing to String cannot fail");
        }
        parse_addressed_response(&self.command(&command)?, self.header_width, address)
    }

    fn validate_can_id(&self, id: u32) -> Result<usize, Error> {
        match self.header_width {
            Some(3) if id <= 0x7ff => Ok(3),
            Some(8) if id <= 0x1fff_ffff => Ok(8),
            _ => Err(Error::Malformed(format!(
                "CAN ID {id:X} is not valid for the active protocol"
            ))),
        }
    }

    fn probe_ok(&mut self, command: &str) -> Result<bool, Error> {
        match self.expect_ok(command) {
            Ok(()) => Ok(true),
            Err(Error::Rejected(_)) => Ok(false),
            Err(err) => Err(err),
        }
    }

    fn expect_ok(&mut self, command: &str) -> Result<(), Error> {
        let response = self.command(command)?;
        if response == "OK" {
            Ok(())
        } else {
            Err(Error::Rejected(response))
        }
    }

    fn command(&mut self, command: &str) -> Result<String, Error> {
        self.link.command(command)
    }
}

impl<T: Transport> ElmLink<T> {
    fn command(&mut self, command: &str) -> Result<String, Error> {
        if self.awaiting_prompt {
            self.read_until_prompt(None)?;
        }
        self.awaiting_prompt = true;
        self.transport
            .write_all(format!("{command}\r").as_bytes())?;
        self.transport.flush()?;
        let mut response = Vec::new();
        self.read_until_prompt(Some(&mut response))?;
        let text = std::str::from_utf8(&response)
            .map_err(|_| Error::Malformed("non-ASCII adapter output".into()))?;
        clean_reply(text, command)
    }

    fn read_until_prompt(&mut self, mut response: Option<&mut Vec<u8>>) -> Result<(), Error> {
        let deadline = Instant::now() + self.timeout;
        let mut chunk = [0; 128];
        loop {
            if Instant::now() >= deadline {
                if response.is_some() {
                    self.transport.record_command_timeout()?;
                }
                return Err(Error::Timeout);
            }
            match self.transport.read(&mut chunk) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
                Ok(n) => {
                    let end = chunk[..n].iter().position(|&byte| byte == b'>');
                    if end.is_some() {
                        self.awaiting_prompt = false;
                    }
                    if let Some(response) = response.as_deref_mut() {
                        response.extend_from_slice(&chunk[..end.unwrap_or(n)]);
                        if response.len() > 65536 {
                            return Err(Error::Malformed("response too long".into()));
                        }
                    }
                    if end.is_some() {
                        return Ok(());
                    }
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::Interrupted
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                    ) => {}
                Err(err) => return Err(err.into()),
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ReadRequest {
    Live(u8),
    FreezeFrame { pid: u8, index: u8 },
    StoredDtcs,
    PendingDtcs,
    PermanentDtcs,
    VehicleInfo(u8),
    UdsData(u16),
    UdsDtcs(u8),
}

impl ReadRequest {
    fn bytes(self) -> Vec<u8> {
        match self {
            Self::Live(pid) => obd::live(pid).into(),
            Self::FreezeFrame { pid, index } => obd::freeze_frame(pid, index).into(),
            Self::StoredDtcs => vec![Mode::StoredDtcs as u8],
            Self::PendingDtcs => vec![Mode::PendingDtcs as u8],
            Self::PermanentDtcs => vec![Mode::PermanentDtcs as u8],
            Self::VehicleInfo(pid) => obd::vehicle_info(pid).into(),
            Self::UdsData(did) => uds::read_data_by_identifier(did).into(),
            Self::UdsDtcs(mask) => uds::read_dtcs_by_status(mask).into(),
        }
    }
}

pub struct ReadSession<'a, T>(&'a mut Adapter<T>);

impl<T: Transport> ReadSession<'_, T> {
    pub fn query(&mut self, request: ReadRequest) -> Result<Vec<Response>, Error> {
        self.0.request(&request.bytes())
    }
}

pub struct ConfirmedDtcClear<'a, T>(&'a mut Adapter<T>);

impl<T: Transport> ConfirmedDtcClear<'_, T> {
    pub fn clear(self) -> Result<Vec<Response>, Error> {
        let results = self.0.request(&[Mode::Clear as u8])?;
        for result in &results {
            if !positive_response(Mode::Clear as u8, &result.data)?.is_empty() {
                return Err(Error::Malformed("unexpected Mode 04 response data".into()));
            }
        }
        Ok(results)
    }
}

fn clean_reply(reply: &str, command: &str) -> Result<String, Error> {
    let lines = reply
        .lines()
        .flat_map(|line| line.split('\r'))
        .map(str::trim)
        .filter(|line| !line.replace(' ', "").eq_ignore_ascii_case(command))
        .map(|line| {
            line.strip_prefix("SEARCHING...")
                .or_else(|| line.strip_prefix("BUS INIT: ...OK"))
                .or_else(|| line.strip_prefix("BUS INIT: OK"))
                .unwrap_or(line)
                .trim()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    match lines.as_slice() {
        ["NO DATA"] => Err(Error::NoData),
        [] => Err(Error::Malformed("empty adapter response".into())),
        _ if lines.iter().any(|line| {
            [
                "?",
                "ERROR",
                "UNABLE TO CONNECT",
                "STOPPED",
                "BUS BUSY",
                "BUFFER FULL",
                "CAN ERROR",
                "DATA ERROR",
                "BUS ERROR",
                "FB ERROR",
                "LV RESET",
                "<RX ERROR",
            ]
            .contains(line)
                || line.starts_with("BUS INIT:")
        }) =>
        {
            Err(Error::Rejected(lines.join("\n")))
        }
        _ => Ok(lines.join("\n")),
    }
}

fn bytes(hex: &str) -> Result<Vec<u8>, Error> {
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Malformed(hex.into()));
    }
    (0..hex.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&hex[index..index + 2], 16).map_err(|_| Error::Malformed(hex.into()))
        })
        .collect()
}

pub fn parse_response(reply: &str, can_id_width: Option<usize>) -> Result<Vec<Response>, Error> {
    parse_addressed_response(reply, can_id_width, None)
}

fn parse_addressed_response(
    reply: &str,
    can_id_width: Option<usize>,
    address: Option<u8>,
) -> Result<Vec<Response>, Error> {
    let mut responses = Vec::new();
    let mut frames = HashMap::<u32, Reassembler>::new();
    let mut indexed: Option<(usize, usize, Vec<u8>)> = None;
    for line in reply.lines() {
        let compact: String = line.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        if compact.is_empty() {
            continue;
        }
        if let Some(width) = can_id_width {
            let header = compact
                .get(..width)
                .ok_or_else(|| Error::Malformed(line.into()))?;
            if !header.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(Error::Malformed(line.into()));
            }
            let id = u32::from_str_radix(header, 16).map_err(|_| Error::Malformed(line.into()))?;
            if !matches!((width, id), (3, 0..=0x7ff) | (8, 0..=0x1fff_ffff)) {
                return Err(Error::Malformed(line.into()));
            }
            let frame = bytes(&compact[width..])?;
            if address.is_some() && frame.first().copied() != address {
                continue;
            }
            if let Some(data) = frames
                .entry(id)
                .or_default()
                .push_addressed(&frame, address)?
            {
                responses.push(Response {
                    source: Some(id),
                    data,
                });
            }
        } else if let Some((index, hex)) = compact.split_once(':') {
            let (size, expected, data) = indexed
                .as_mut()
                .ok_or_else(|| Error::Malformed(line.into()))?;
            if Some(*expected & 15) != usize::from_str_radix(index, 16).ok() {
                return Err(Error::Malformed(line.into()));
            }
            *expected += 1;
            data.extend(bytes(hex)?);
            if data.len() >= *size {
                data.truncate(*size);
                responses.push(Response {
                    source: None,
                    data: std::mem::take(data),
                });
                indexed = None;
            }
        } else if compact.len() == 3 && indexed.is_none() {
            let size =
                usize::from_str_radix(&compact, 16).map_err(|_| Error::Malformed(line.into()))?;
            if size <= 7 {
                return Err(Error::Malformed(line.into()));
            }
            indexed = Some((size, 0, Vec::new()));
        } else {
            if indexed.is_some() {
                return Err(Error::Malformed(line.into()));
            }
            responses.push(Response {
                source: None,
                data: bytes(&compact)?,
            });
        }
    }
    if indexed.is_some() || frames.values().any(Reassembler::is_pending) {
        return Err(Error::Malformed(reply.into()));
    }
    if responses.is_empty() {
        return Err(if address.is_some() {
            Error::NoData
        } else {
            Error::Malformed(reply.into())
        });
    }
    Ok(responses)
}

type Job<T> = Box<dyn FnOnce(&mut Adapter<T>) + Send>;

pub struct Worker<T> {
    sender: tokio::sync::mpsc::Sender<Job<T>>,
}

impl<T> Clone for Worker<T> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
        }
    }
}

impl<T: Transport + 'static> Worker<T> {
    pub fn spawn(mut adapter: Adapter<T>) -> io::Result<Self> {
        let (sender, mut receiver) = tokio::sync::mpsc::channel::<Job<T>>(16);
        std::thread::Builder::new()
            .name("obd-adapter".into())
            .spawn(move || {
                while let Some(job) = receiver.blocking_recv() {
                    job(&mut adapter);
                }
            })?;
        Ok(Self { sender })
    }

    pub async fn call<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Adapter<T>) -> R + Send + 'static,
    ) -> Result<R, Error> {
        let (reply, response) = tokio::sync::oneshot::channel();
        self.sender
            .send(Box::new(move |adapter| {
                if !reply.is_closed() {
                    let _ = reply.send(job(adapter));
                }
            }))
            .await
            .map_err(|_| Error::WorkerClosed)?;
        response.await.map_err(|_| Error::WorkerClosed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_replies_ignore_unrelated_address_bytes_and_require_matching_continuation() {
        let first = "607 F1 10 07 62 F1 A1 01 02";
        let wrong = "607 F2 21 05 06";
        let right = "607 F1 21 03 04";
        assert!(matches!(
            parse_addressed_response(wrong, Some(3), Some(0xf1)),
            Err(Error::NoData)
        ));
        assert!(matches!(
            parse_addressed_response(&format!("{first}\n{wrong}"), Some(3), Some(0xf1)),
            Err(Error::Malformed(_))
        ));
        assert_eq!(
            parse_addressed_response(&format!("{first}\n{wrong}\n{right}"), Some(3), Some(0xf1))
                .unwrap(),
            [Response {
                source: Some(0x607),
                data: vec![0x62, 0xf1, 0xa1, 1, 2, 3, 4]
            }]
        );
    }

    #[test]
    fn native_can_routes_obd_and_physical_uds_without_elm_commands() {
        struct Native;
        impl io::Read for Native {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                panic!("ELM read")
            }
        }
        impl io::Write for Native {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                panic!("ELM write")
            }
            fn flush(&mut self) -> io::Result<()> {
                panic!("ELM flush")
            }
        }
        impl Transport for Native {
            fn can_diagnostics(&mut self) -> Option<&mut dyn cd_transport::CanDiagnostics> {
                Some(self)
            }
        }
        impl cd_transport::CanDiagnostics for Native {
            fn query_addressed(
                &mut self,
                tx: u32,
                rx: u32,
                addressing: CanAddressing,
                request: &[u8],
            ) -> io::Result<Vec<cd_transport::CanReply>> {
                assert_eq!((tx, rx), (0x18da_11f1, 0x18da_f111));
                assert_eq!(
                    addressing,
                    CanAddressing {
                        can_29bit: true,
                        extended_address: Some([0x08, 0xf2]),
                    }
                );
                assert_eq!(request, [0x22, 0xf1, 0xa2]);
                Ok(vec![cd_transport::CanReply {
                    id: rx,
                    data: vec![0x62, 0xf1, 0xa2, 42],
                }])
            }

            fn query(
                &mut self,
                tx: u32,
                rx: Option<u32>,
                request: &[u8],
            ) -> io::Result<Vec<cd_transport::CanReply>> {
                let (id, data) = match (tx, rx, request) {
                    (0x7df, None, [1, 0]) => (0x7e8, vec![0x41, 0, 0, 0, 0, 0]),
                    (0x720, Some(0x735), [0x22, 0xf1, 0x90]) => {
                        (0x735, b"\x62\xf1\x90MULTIFRAME".to_vec())
                    }
                    _ => panic!("Unexpected native CAN request {tx:X} {rx:?} {request:?}"),
                };
                Ok(vec![cd_transport::CanReply { id, data }])
            }
        }
        let mut adapter = Adapter::new(Native, Duration::ZERO);
        adapter.initialize().unwrap();
        let mut session = adapter
            .uds(UdsTarget {
                bus: CanBus::HsCan,
                request_id: 0x18da_11f1,
                response_id: 0x18da_f111,
                addressing: CanAddressing {
                    can_29bit: true,
                    extended_address: Some([0x08, 0xf2]),
                },
            })
            .unwrap();
        assert!(matches!(session.read_dtcs(8), Err(Error::Rejected(_))));
        assert!(matches!(
            session.set_session(uds::Session::Extended),
            Err(Error::Rejected(_))
        ));
        assert!(matches!(session.tester_present(), Err(Error::Rejected(_))));
        assert!(matches!(session.read_pid(0), Err(Error::Rejected(_))));
        assert_eq!(session.read_did(0xf1a2).unwrap(), [42]);
        assert_eq!(
            adapter.detect_protocol().unwrap().protocol,
            Protocol::SocketCan11Bit
        );
        assert!(adapter.expect_dtc_clear(true).is_none());
        let mut session = adapter
            .uds(UdsTarget {
                bus: CanBus::HsCan,
                request_id: 0x720,
                response_id: 0x735,
                addressing: Default::default(),
            })
            .unwrap();
        assert_eq!(session.read_did(0xf190).unwrap(), b"MULTIFRAME");
        adapter.initialize().unwrap();
        assert_eq!(
            adapter.detect_protocol().unwrap().protocol,
            Protocol::SocketCan11Bit
        );
    }

    #[test]
    fn timed_out_probe_is_not_replayed_as_a_successful_late_reply() {
        let mut trace = Vec::new();
        {
            let transport = cd_transport::MemoryTransport::new(|command: &[u8]| match command {
                b"0100" => Ok(b"41 00 11 22 33 44\r>".to_vec()),
                b"ATI" => Ok(b"ELM327\r>".to_vec()),
                _ => panic!("unexpected command: {command:?}"),
            });
            let transport = cd_transport::RecordingTransport::new(transport, &mut trace);
            let mut adapter = Adapter::new(transport, Duration::ZERO);
            assert!(matches!(adapter.command("0100"), Err(Error::Timeout)));
            adapter.link.timeout = Duration::from_millis(100);
            assert_eq!(adapter.command("ATI").unwrap(), "ELM327");
        }
        let error = cd_transport::replay(trace.as_slice()).err().unwrap();
        assert!(error.to_string().contains("command timeout"));
    }

    #[test]
    fn discards_late_clear_reply_before_writing_readback() {
        let mut commands = Vec::new();
        let transport = cd_transport::MemoryTransport::new(move |command: &[u8]| {
            commands.push(command.to_vec());
            match commands.as_slice() {
                [clear] if clear == b"04" => Ok(b"44\r>".to_vec()),
                [clear, read] if clear == b"04" && read == b"03" => Ok(b"43 00\r>".to_vec()),
                _ => panic!("unexpected commands: {commands:?}"),
            }
        });
        let mut adapter = Adapter::new(transport, Duration::ZERO);
        assert!(matches!(adapter.command("04"), Err(Error::Timeout)));
        assert!(matches!(adapter.command("03"), Err(Error::Timeout)));
        adapter.link.timeout = Duration::from_millis(100);
        assert_eq!(adapter.command("03").unwrap(), "43 00");
    }

    #[test]
    fn reply_status_and_echo() {
        assert_eq!(
            clean_reply("01 00\rSEARCHING...41 00 11 22 33 44\r\n", "0100").unwrap(),
            "41 00 11 22 33 44"
        );
        assert!(matches!(
            clean_reply("SEARCHING...\rNO DATA\r", "0100"),
            Err(Error::NoData)
        ));
        assert!(matches!(
            clean_reply("ATCRA\r?\r", "ATCRA"),
            Err(Error::Rejected(_))
        ));
        assert!(matches!(
            clean_reply("0100\rBUS INIT: ...ERROR\r", "0100"),
            Err(Error::Rejected(_))
        ));
    }

    #[test]
    fn multiline_can_and_formatted_frames() {
        let reply = "7E8 10 14 49 02 01 4A 54 4A\n7E9 06 41 00 00 00 00 00\n7E8 21 48 59 37 41 58 30 44\n7E8 22 34 31 30 30 30 30 31";
        let frames = parse_response(reply, Some(3)).unwrap();
        assert_eq!(frames[0].source, Some(0x7e9));
        assert_eq!(frames[1].source, Some(0x7e8));
        assert_eq!(
            cd_protocol::obd::can_vin(&frames[1].data),
            Ok("JTJHY7AX0D4100001")
        );
        let indexed = parse_response(
            "014\n0: 49 02 01 4A 54 4A\n1: 48 59 37 41 58 30 44\n2: 34 31 30 30 30 30 31",
            None,
        )
        .unwrap();
        assert_eq!(indexed[0].data, frames[1].data);
        assert!(parse_response("7E8 10 14 49 02 01 4A 54 4A", Some(3)).is_err());
        assert_eq!(
            parse_response("18 DA F1 01 02 41 0D", Some(8)).unwrap()[0].source,
            Some(0x18daf101)
        );
    }

    #[test]
    fn arbitrary_parser_input_does_not_panic() {
        let atoms = b"0123456789ABCDEF\n\r:? \tXZ\xEF";
        let mut state = 0x147a_0251u32;
        for len in (0..256).cycle().take(4096) {
            let input = (0..len)
                .map(|_| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    char::from(atoms[((state >> 16) as usize) % atoms.len()])
                })
                .collect::<String>();
            for header in [None, Some(3), Some(8)] {
                let _ = parse_response(&input, header);
            }
        }
    }

    #[test]
    fn clone_capabilities_are_probed_after_generic_detection() {
        let io = cd_transport::MemoryTransport::new(|command: &[u8]| {
            let reply = match command {
                b"ATZ" | b"ATI" => "ELM327 v2.1",
                b"STI" | b"ATCRA" | b"ATCFC1" => "?",
                b"0100" => "41 00 00 00 00 00",
                b"ATDPN" => "A6",
                b"ATE0" | b"ATL0" | b"ATS1" | b"ATH0" | b"ATSP0" | b"ATH1" | b"ATCAF1" => "OK",
                unexpected => panic!("unexpected command {unexpected:?}"),
            };
            Ok(format!("{reply}\r>").into_bytes())
        });
        let mut adapter = Adapter::new(io, Duration::from_millis(100));
        assert_eq!(adapter.initialize().unwrap().sti, None);
        assert_eq!(
            adapter.detect_protocol().unwrap().protocol,
            Protocol::Can11Bit500
        );
        assert_eq!(adapter.capabilities(), Capabilities::default());
        assert!(adapter.set_rx_filter(Some(0x7e8)).is_err());
    }
}
