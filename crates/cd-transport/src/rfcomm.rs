use crate::Transport;
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::{
    io::{self, Read, Write},
    mem::size_of,
    time::Duration,
};

#[repr(C)]
struct Address {
    family: libc::sa_family_t,
    address: [u8; 6],
    channel: u8,
}

pub struct Rfcomm(Socket);

impl Rfcomm {
    pub fn connect(
        mut mac: [u8; 6],
        channel: u8,
        connect_timeout: Duration,
        io_timeout: Duration,
    ) -> io::Result<Self> {
        if !(1..=30).contains(&channel) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        mac.reverse();
        let family = libc::AF_BLUETOOTH;
        // SAFETY: Address matches Linux sockaddr_rc and fits in sockaddr_storage.
        let (_, address) = unsafe {
            SockAddr::try_init(|storage, length| {
                storage.cast::<Address>().write(Address {
                    family: family as libc::sa_family_t,
                    address: mac,
                    channel,
                });
                *length = size_of::<Address>() as libc::socklen_t;
                Ok(())
            })
        }?;
        let socket = Socket::new(Domain::from(family), Type::STREAM, Some(Protocol::from(3)))?;
        socket.connect_timeout(&address, connect_timeout)?;
        socket.set_read_timeout(Some(io_timeout))?;
        socket.set_write_timeout(Some(io_timeout))?;
        Ok(Self(socket))
    }
}

impl Read for Rfcomm {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Rfcomm {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Transport for Rfcomm {}
