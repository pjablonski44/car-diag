use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::Path,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
pub mod can;
#[cfg(target_os = "linux")]
pub mod isotp;
#[cfg(target_os = "linux")]
pub mod rfcomm;

pub trait Transport: Read + Write + Send {
    fn can_diagnostics(&mut self) -> Option<&mut dyn CanDiagnostics> {
        None
    }

    fn record_command_timeout(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn set_baud_rate(&mut self, _baud: u32) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub struct CanReply {
    pub id: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CanAddressing {
    pub can_29bit: bool,
    pub extended_address: Option<[u8; 2]>,
}

pub trait CanDiagnostics: Send {
    fn query(&mut self, tx: u32, rx: Option<u32>, payload: &[u8]) -> io::Result<Vec<CanReply>>;

    fn query_addressed(
        &mut self,
        tx: u32,
        rx: u32,
        addressing: CanAddressing,
        payload: &[u8],
    ) -> io::Result<Vec<CanReply>> {
        if addressing != CanAddressing::default() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.query(tx, Some(rx), payload)
    }
}

impl Transport for Box<dyn Transport> {
    fn can_diagnostics(&mut self) -> Option<&mut dyn CanDiagnostics> {
        (**self).can_diagnostics()
    }

    fn record_command_timeout(&mut self) -> io::Result<()> {
        (**self).record_command_timeout()
    }

    fn set_baud_rate(&mut self, baud: u32) -> io::Result<()> {
        (**self).set_baud_rate(baud)
    }
}

pub struct SerialTransport(Box<dyn serialport::SerialPort>);

impl SerialTransport {
    pub fn open(path: &Path, baud: u32, timeout: Duration) -> io::Result<Self> {
        let path = path.to_str().ok_or(io::ErrorKind::InvalidInput)?;
        Ok(Self(serialport::new(path, baud).timeout(timeout).open()?))
    }
}

impl Read for SerialTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for SerialTransport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Transport for SerialTransport {
    fn set_baud_rate(&mut self, baud: u32) -> io::Result<()> {
        self.0.set_baud_rate(baud)?;
        Ok(self.0.clear(serialport::ClearBuffer::All)?)
    }
}

pub fn scan_ports() -> io::Result<Vec<String>> {
    let mut ports: Vec<_> = serialport::available_ports()?
        .into_iter()
        .map(|port| port.port_name)
        .collect();
    #[cfg(target_os = "linux")]
    if let Ok(entries) = std::fs::read_dir("/dev/serial/by-id") {
        ports.extend(
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path().display().to_string()),
        );
    }
    #[cfg(target_os = "linux")]
    for entry in std::fs::read_dir("/dev")? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with("rfcomm") {
            ports.push(entry.path().display().to_string());
        }
    }
    ports.sort();
    ports.dedup();
    Ok(ports)
}

pub fn connect_tcp(address: impl ToSocketAddrs, timeout: Duration) -> io::Result<TcpStream> {
    let mut last = io::ErrorKind::AddrNotAvailable.into();
    for addr in address.to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => {
                stream.set_read_timeout(Some(timeout))?;
                stream.set_write_timeout(Some(timeout))?;
                return Ok(stream);
            }
            Err(err) => last = err,
        }
    }
    Err(last)
}

impl Transport for TcpStream {}

pub struct MemoryTransport<F> {
    respond: F,
    command: Vec<u8>,
    reply: VecDeque<u8>,
}

impl<F> MemoryTransport<F> {
    pub fn new(respond: F) -> Self {
        Self {
            respond,
            command: Vec::new(),
            reply: VecDeque::new(),
        }
    }
}

impl<F> Read for MemoryTransport<F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.reply.is_empty() && !buf.is_empty() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let n = self.reply.len().min(buf.len());
        for (dst, src) in buf[..n].iter_mut().zip(self.reply.drain(..n)) {
            *dst = src;
        }
        Ok(n)
    }
}

impl<F: FnMut(&[u8]) -> io::Result<Vec<u8>>> Write for MemoryTransport<F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &byte in buf {
            if byte == b'\r' {
                let command = std::mem::take(&mut self.command);
                self.reply.extend((self.respond)(&command)?);
            } else {
                self.command.push(byte);
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<F: FnMut(&[u8]) -> io::Result<Vec<u8>> + Send> Transport for MemoryTransport<F> {}

#[derive(Debug, Serialize, Deserialize)]
pub struct TraceExchange {
    #[serde(default)]
    pub elapsed_ms: u64,
    pub command: Vec<u8>,
    pub reply: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baud_change: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timed_out: bool,
}

pub struct RecordingTransport<T, W> {
    inner: T,
    output: W,
    started: Instant,
    pending: Option<TraceExchange>,
}

impl<T, W> RecordingTransport<T, W> {
    pub fn new(inner: T, output: W) -> Self {
        Self {
            inner,
            output,
            started: Instant::now(),
            pending: None,
        }
    }
}

impl<T: Transport, W: Write> Read for RecordingTransport<T, W> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if let Some(exchange) = &mut self.pending {
            exchange.reply.extend_from_slice(&buf[..n]);
            if exchange.reply.contains(&b'>') {
                serde_json::to_writer(&mut self.output, exchange)?;
                self.output.write_all(b"\n")?;
                self.output.flush()?;
                self.pending = None;
            }
        }
        Ok(n)
    }
}

impl<T: Transport, W: Write> Write for RecordingTransport<T, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        if self
            .pending
            .as_ref()
            .is_some_and(|exchange| exchange.command.ends_with(b"\r"))
        {
            self.pending = None;
        }
        self.pending
            .get_or_insert_with(|| TraceExchange {
                elapsed_ms: self
                    .started
                    .elapsed()
                    .as_millis()
                    .try_into()
                    .unwrap_or(u64::MAX),
                command: Vec::new(),
                reply: Vec::new(),
                baud_change: None,
                timed_out: false,
            })
            .command
            .extend_from_slice(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<T: Transport, W: Write + Send> Transport for RecordingTransport<T, W> {
    fn record_command_timeout(&mut self) -> io::Result<()> {
        if let Some(mut exchange) = self.pending.take() {
            exchange.timed_out = true;
            serde_json::to_writer(&mut self.output, &exchange)?;
            self.output.write_all(b"\n")?;
            self.output.flush()?;
        }
        self.inner.record_command_timeout()
    }

    fn set_baud_rate(&mut self, baud: u32) -> io::Result<()> {
        let mut exchange = self.pending.take().unwrap_or(TraceExchange {
            elapsed_ms: self
                .started
                .elapsed()
                .as_millis()
                .try_into()
                .unwrap_or(u64::MAX),
            command: Vec::new(),
            reply: Vec::new(),
            baud_change: None,
            timed_out: false,
        });
        exchange.baud_change = Some(baud);
        serde_json::to_writer(&mut self.output, &exchange)?;
        self.output.write_all(b"\n")?;
        self.output.flush()?;
        self.inner.set_baud_rate(baud)
    }
}

pub fn replay(reader: impl io::BufRead) -> io::Result<impl Transport> {
    replay_with_commands(reader).map(|(transport, _)| transport)
}

pub fn replay_with_commands(
    reader: impl io::BufRead,
) -> io::Result<(impl Transport + 'static, Vec<Vec<u8>>)> {
    let exchanges = reader
        .lines()
        .map(|line| Ok(serde_json::from_str::<TraceExchange>(&line?)?))
        .collect::<io::Result<VecDeque<_>>>()?;
    if exchanges
        .iter()
        .any(|exchange| exchange.baud_change.is_some())
    {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "trace contains a serial baud-rate retry; capture again at the working baud rate to replay",
        ));
    }
    if exchanges.iter().any(|exchange| exchange.timed_out) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "trace contains an adapter command timeout and cannot be replayed",
        ));
    }
    let mut exchanges: VecDeque<_> = exchanges
        .into_iter()
        .flat_map(|mut exchange| {
            let memory_off = if matches!(
                exchange.command.as_slice(),
                [b'A', b'T', b'S', b'P', b'1'..=b'9', b'\r']
            ) {
                exchange.command[2] = b'T';
                Some(TraceExchange {
                    elapsed_ms: exchange.elapsed_ms,
                    command: b"ATM0\r".to_vec(),
                    reply: b"OK\r>".to_vec(),
                    baud_change: None,
                    timed_out: false,
                })
            } else {
                None
            };
            memory_off.into_iter().chain(std::iter::once(exchange))
        })
        .collect();
    let commands = exchanges
        .iter()
        .map(|exchange| {
            exchange
                .command
                .strip_suffix(b"\r")
                .unwrap_or(&exchange.command)
                .to_vec()
        })
        .collect();
    Ok((
        MemoryTransport::new(move |command: &[u8]| {
            let expected = exchanges.front().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "trace has no further commands",
                )
            })?;
            if expected.command.strip_suffix(b"\r") != Some(command) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "command does not match trace",
                ));
            }
            Ok(exchanges.pop_front().unwrap().reply)
        }),
        commands,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_legacy_fixed_protocol_selection_without_changing_wire_reads() {
        let mut trace = Vec::new();
        for (command, reply) in [
            (&b"ATSP9\r"[..], &b"OK\r>"[..]),
            (&b"22F1A0\r"[..], &b"18DAF1100462F1A02A\r>"[..]),
        ] {
            serde_json::to_writer(
                &mut trace,
                &TraceExchange {
                    elapsed_ms: 0,
                    command: command.to_vec(),
                    reply: reply.to_vec(),
                    baud_change: None,
                    timed_out: false,
                },
            )
            .unwrap();
            trace.push(b'\n');
        }
        let (mut transport, commands) = replay_with_commands(trace.as_slice()).unwrap();
        assert_eq!(commands, [&b"ATM0"[..], &b"ATTP9"[..], &b"22F1A0"[..]]);
        assert!(transport.write_all(b"ATSP9\r").is_err());
        for (command, reply) in [
            (&b"ATM0\r"[..], &b"OK\r>"[..]),
            (&b"ATTP9\r"[..], &b"OK\r>"[..]),
            (&b"22F1A0\r"[..], &b"18DAF1100462F1A02A\r>"[..]),
        ] {
            transport.write_all(command).unwrap();
            let mut received = vec![0; reply.len()];
            transport.read_exact(&mut received).unwrap();
            assert_eq!(received, reply);
        }
    }

    #[test]
    fn split_command_and_trace_round_trip() {
        let mut trace = Vec::new();
        let inner = MemoryTransport::new(|cmd: &[u8]| {
            assert_eq!(cmd, b"ATI");
            Ok(b"ELM327\r>".to_vec())
        });
        let mut recorder = RecordingTransport::new(inner, &mut trace);
        recorder.write_all(b"AT").unwrap();
        recorder.write_all(b"I\r").unwrap();
        let mut reply = [0; 8];
        recorder.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"ELM327\r>");
        let mut transport = replay(trace.as_slice()).unwrap();
        assert!(transport.write_all(b"ATZ\r").is_err());
        transport.write_all(b"ATI\r").unwrap();
        transport.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"ELM327\r>");
    }

    #[test]
    fn trace_marks_serial_retry_and_replay_explains_the_limitation() {
        let mut trace = Vec::new();
        let inner = MemoryTransport::new(|_: &[u8]| Ok(b"partial".to_vec()));
        let mut recorder = RecordingTransport::new(inner, &mut trace);
        recorder.write_all(b"ATE0\r").unwrap();
        recorder.read_exact(&mut [0; 7]).unwrap();
        assert_eq!(
            recorder.set_baud_rate(115200).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        let record: TraceExchange = serde_json::from_slice(&trace).unwrap();
        assert_eq!(record.command, b"ATE0\r");
        assert_eq!(record.reply, b"partial");
        assert_eq!(record.baud_change, Some(115200));
        let error = replay(trace.as_slice()).err().unwrap();
        assert!(error
            .to_string()
            .contains("capture again at the working baud rate"));
    }
}
