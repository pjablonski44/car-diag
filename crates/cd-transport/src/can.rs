pub use socketcan::{CanFrame, CanId, EmbeddedFrame};
use socketcan::{CanSocket, Socket};
use std::{io, time::Duration};

pub struct SocketCan(CanSocket);

impl SocketCan {
    pub fn open(interface: &str, timeout: Duration) -> io::Result<Self> {
        let socket = CanSocket::open(interface)?;
        socket.set_read_timeout(timeout)?;
        socket.set_write_timeout(timeout)?;
        Ok(Self(socket))
    }

    pub fn send(&self, frame: &CanFrame) -> io::Result<()> {
        self.0.write_frame(frame)
    }

    pub fn receive(&self) -> io::Result<CanFrame> {
        self.0.read_frame()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use socketcan::StandardId;

    #[test]
    #[ignore = "requires an existing, isolated vcan interface"]
    fn vcan_roundtrip() {
        let interface = std::env::var("CARDIAG_VCAN").unwrap_or_else(|_| "vcan0".into());
        assert!(
            interface.starts_with("vcan"),
            "do not transmit this test frame onto a vehicle bus"
        );
        let receiver = SocketCan::open(&interface, Duration::from_secs(1)).unwrap();
        let sender = SocketCan::open(&interface, Duration::from_secs(1)).unwrap();
        let frame = CanFrame::new(StandardId::new(0x123).unwrap(), &[0x5a]).unwrap();
        sender.send(&frame).unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!((received.id(), received.data()), (frame.id(), frame.data()));
    }
}
