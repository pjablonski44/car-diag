use crate::{CanAddressing, CanDiagnostics, CanReply, Transport};
use socket2::{Domain, Protocol, Socket, Type};
use socketcan::{
    CanAddr, CanFrame, CanSocket, EmbeddedFrame, ExtendedId, Id, Socket as _, StandardId,
};
use std::{
    io::{self, Read, Write},
    os::fd::AsRawFd,
    time::{Duration, Instant},
};

const FUNCTIONAL_ID: u32 = 0x7df;
const FIRST_REPLY_ID: u32 = 0x7e8;
const LAST_REPLY_ID: u32 = 0x7ef;
const SOL_CAN_ISOTP: libc::c_int = libc::SOL_CAN_BASE + libc::CAN_ISOTP;
const CAN_ISOTP_OPTS: libc::c_int = 1;
const CAN_ISOTP_TX_PADDING: u32 = 0x0004;
const CAN_ISOTP_EXTEND_ADDR: u32 = 0x0002;
const CAN_ISOTP_RX_EXT_ADDR: u32 = 0x0200;

#[repr(C)]
struct IsoTpOptions {
    flags: u32,
    frame_txtime: u32,
    ext_address: u8,
    tx_padding: u8,
    rx_padding: u8,
    rx_ext_address: u8,
}

fn options(addressing: CanAddressing) -> IsoTpOptions {
    let mut options = IsoTpOptions {
        flags: CAN_ISOTP_TX_PADDING,
        frame_txtime: 50_000,
        ext_address: 0,
        tx_padding: 0,
        rx_padding: 0,
        rx_ext_address: 0,
    };
    if let Some([tx, rx]) = addressing.extended_address {
        options.flags |= CAN_ISOTP_EXTEND_ADDR | CAN_ISOTP_RX_EXT_ADDR;
        options.ext_address = tx;
        options.rx_ext_address = rx;
    }
    options
}

pub struct IsoTp {
    interface: String,
    raw: CanSocket,
    timeout: Duration,
}

impl IsoTp {
    pub fn open(interface: &str, timeout: Duration) -> io::Result<Self> {
        let raw = CanSocket::open(interface)?;
        raw.set_write_timeout(timeout)?;
        Ok(Self {
            interface: interface.into(),
            raw,
            timeout,
        })
    }

    fn socket(&self, tx: u32, rx: u32, addressing: CanAddressing) -> io::Result<Socket> {
        let address = CanAddr::from_iface_isotp(
            &self.interface,
            can_id(rx, addressing.can_29bit)?,
            can_id(tx, addressing.can_29bit)?,
        )?;
        let socket = Socket::new(
            Domain::from(libc::AF_CAN),
            Type::DGRAM,
            Some(Protocol::from(libc::CAN_ISOTP)),
        )?;
        let options = options(addressing);
        // SAFETY: options matches the Linux can_isotp_options ABI and remains live until setsockopt returns.
        if unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                SOL_CAN_ISOTP,
                CAN_ISOTP_OPTS,
                (&raw const options).cast(),
                std::mem::size_of_val(&options) as libc::socklen_t,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        socket.bind(&address.into_sock_addr())?;
        socket.set_write_timeout(Some(self.timeout))?;
        socket.set_nonblocking(true)?;
        Ok(socket)
    }
}

fn can_id(id: u32, can_29bit: bool) -> io::Result<Id> {
    if can_29bit {
        ExtendedId::new(id)
            .map(Id::Extended)
            .ok_or_else(|| io::ErrorKind::InvalidInput.into())
    } else {
        standard_id(id).map(Id::Standard)
    }
}

fn standard_id(id: u32) -> io::Result<StandardId> {
    u16::try_from(id)
        .ok()
        .and_then(StandardId::new)
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

fn functional_frame(payload: &[u8]) -> io::Result<CanFrame> {
    if !(1..=7).contains(&payload.len()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = [0; 8];
    bytes[0] = payload.len() as u8;
    bytes[1..=payload.len()].copy_from_slice(payload);
    CanFrame::new(standard_id(FUNCTIONAL_ID)?, &bytes)
        .ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

fn routes(tx: u32, rx: Option<u32>) -> io::Result<Vec<(u32, u32)>> {
    match (tx, rx) {
        (FUNCTIONAL_ID, None) => Ok((FIRST_REPLY_ID..=LAST_REPLY_ID)
            .map(|rx| (rx - 8, rx))
            .collect()),
        (_, Some(rx)) if tx != FUNCTIONAL_ID && tx != rx => Ok(vec![(tx, rx)]),
        (0x7e0..=0x7e7, None) => Ok(vec![(tx, tx + 8)]),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Specify the physical CAN response ID",
        )),
    }
}

impl CanDiagnostics for IsoTp {
    fn query(&mut self, tx: u32, rx: Option<u32>, payload: &[u8]) -> io::Result<Vec<CanReply>> {
        self.exchange(
            routes(tx, rx)?,
            tx == FUNCTIONAL_ID,
            CanAddressing::default(),
            payload,
        )
    }

    fn query_addressed(
        &mut self,
        tx: u32,
        rx: u32,
        addressing: CanAddressing,
        payload: &[u8],
    ) -> io::Result<Vec<CanReply>> {
        self.exchange(vec![(tx, rx)], false, addressing, payload)
    }
}

impl IsoTp {
    fn exchange(
        &mut self,
        routes: Vec<(u32, u32)>,
        functional: bool,
        addressing: CanAddressing,
        payload: &[u8],
    ) -> io::Result<Vec<CanReply>> {
        let sockets = routes
            .iter()
            .map(|&(tx, rx)| self.socket(tx, rx, addressing))
            .collect::<io::Result<Vec<_>>>()?;
        if functional {
            self.raw.write_frame(&functional_frame(payload)?)?;
        } else {
            sockets[0].set_nonblocking(false)?;
            let written = (&sockets[0]).write(payload)?;
            if written != payload.len() {
                return Err(io::ErrorKind::WriteZero.into());
            }
            sockets[0].set_nonblocking(true)?;
        }
        let deadline = Instant::now() + self.timeout;
        let mut polls: Vec<_> = sockets
            .iter()
            .map(|socket| libc::pollfd {
                fd: socket.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        let mut replies = Vec::new();
        let mut buffer = vec![0; 65536];
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            let millis = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
            // SAFETY: polls points to a live array of pollfd for the duration of the call.
            let ready =
                unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as libc::nfds_t, millis) };
            if ready == 0 {
                break;
            }
            if ready < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            for (index, event) in polls
                .iter()
                .enumerate()
                .filter(|(_, event)| event.revents != 0)
            {
                if event.revents & (libc::POLLIN | libc::POLLERR) == 0 {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                match (&sockets[index]).read(&mut buffer) {
                    Ok(0) => continue,
                    Ok(n) => {
                        let data = &buffer[..n];
                        if matches!((payload, data), ([0x22, a, b], [0x62, x, y, ..]) if (a, b) != (x, y))
                        {
                            continue;
                        }
                        replies.push(CanReply {
                            id: routes[index].1,
                            data: data.to_vec(),
                        });
                        if !functional
                            && !matches!((payload.first(), data), (Some(service), [0x7f, sid, 0x78]) if service == sid)
                        {
                            return Ok(replies);
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                    Err(err) => return Err(err),
                }
            }
        }
        Ok(replies)
    }
}

impl Read for IsoTp {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl Write for IsoTp {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Transport for IsoTp {
    fn can_diagnostics(&mut self) -> Option<&mut dyn CanDiagnostics> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functional_frame_and_flow_control_routes_use_standard_obd_ids() {
        let frame = functional_frame(&[1, 0]).unwrap();
        assert_eq!(frame.id(), standard_id(0x7df).unwrap().into());
        assert_eq!(frame.data(), [2, 1, 0, 0, 0, 0, 0, 0]);
        let routes = routes(0x7df, None).unwrap();
        assert_eq!(routes.len(), 8);
        assert_eq!(routes[0], (0x7e0, 0x7e8));
        assert_eq!(routes[7], (0x7e7, 0x7ef));
        assert!(functional_frame(&[0; 8]).is_err());
    }

    #[test]
    fn physical_routes_preserve_custom_ids_and_never_guess_oem_reply_ids() {
        assert_eq!(routes(0x720, Some(0x735)).unwrap(), [(0x720, 0x735)]);
        assert_eq!(routes(0x7e2, None).unwrap(), [(0x7e2, 0x7ea)]);
        assert!(routes(0x720, None).is_err());
        assert!(routes(0x720, Some(0x720)).is_err());
    }

    #[test]
    fn native_iso_tp_selects_extended_ids_and_separate_address_bytes() {
        assert!(matches!(can_id(0x607, false), Ok(Id::Standard(_))));
        assert!(matches!(can_id(0x607, true), Ok(Id::Extended(_))));
        assert!(can_id(0x18da_f111, false).is_err());
        assert!(can_id(0x2000_0000, true).is_err());
        let normal = options(CanAddressing::default());
        let extended = options(CanAddressing {
            can_29bit: true,
            extended_address: Some([0x08, 0xf2]),
        });
        assert_eq!(normal.flags, CAN_ISOTP_TX_PADDING);
        assert_eq!(
            extended.flags,
            CAN_ISOTP_TX_PADDING | CAN_ISOTP_EXTEND_ADDR | CAN_ISOTP_RX_EXT_ADDR
        );
        assert_eq!(
            (extended.ext_address, extended.rx_ext_address),
            (0x08, 0xf2)
        );
    }

    #[test]
    #[ignore = "requires an existing isolated vcan interface with CAN_ISOTP"]
    fn vcan_reassembles_multiframe_uds() {
        let interface = std::env::var("CARDIAG_VCAN").unwrap_or_else(|_| "vcan0".into());
        assert!(interface.starts_with("vcan"));
        let mut client = IsoTp::open(&interface, Duration::from_secs(2)).unwrap();
        let mut server = client
            .socket(0x735, 0x720, CanAddressing::default())
            .unwrap();
        server.set_nonblocking(false).unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let responder = std::thread::spawn(move || {
            let mut request = [0; 32];
            let len = server.read(&mut request).unwrap();
            assert_eq!(&request[..len], &[0x22, 0xf1, 0x90]);
            server.write_all(b"\x62\xf1\x90SIMULATED-VEHICLE").unwrap();
        });
        let replies = client
            .query(0x720, Some(0x735), &[0x22, 0xf1, 0x90])
            .unwrap();
        responder.join().unwrap();
        assert_eq!(replies[0].id, 0x735);
        assert_eq!(replies[0].data, b"\x62\xf1\x90SIMULATED-VEHICLE");
    }
}
