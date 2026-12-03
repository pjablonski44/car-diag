use crate::{Fault as VehicleFault, Vehicle, MS_MODULE, TPMS};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
};

const MAIN: u16 = 0xe121;
const ALTERNATE: u16 = 0xe122;
const AUTO_LOCK: u16 = 0xe301;
const FIXTURE_VIN: &str = "JTJHY7AX0D4100001";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    PowerLossBeforeWrite,
    PowerLossAfterWrite,
    PendingThenAcknowledged,
    PendingWithoutFinalReply,
    ConditionsNotCorrect,
    SecurityDenied,
    OutOfRange,
    IncorrectReadback,
    LowVoltage,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    vin: String,
    main: [u8; 20],
    alternate: [u8; 20],
    auto_lock: [u8; 2],
}

impl State {
    pub fn new() -> io::Result<Self> {
        let mut random = [0u8; 8];
        File::open("/dev/urandom")?.read_exact(&mut random)?;
        let mut value = u64::from_be_bytes(random);
        let alphabet = b"0123456789ABCDEFGHJKLMNPRSTUVWXYZ";
        let mut vin = String::from("ZZZZ");
        for _ in 0..13 {
            vin.push(char::from(alphabet[(value & 31) as usize]));
            value >>= 5;
        }
        Ok(Self {
            vin,
            ..Self::fixture()
        })
    }

    pub(crate) fn fixture() -> Self {
        let bank = |start: u32| {
            let mut bytes = [0; 20];
            for (index, slot) in bytes.as_chunks_mut::<4>().0.iter_mut().take(4).enumerate() {
                slot.copy_from_slice(&(start + index as u32).to_be_bytes());
            }
            bytes
        };
        Self {
            vin: FIXTURE_VIN.into(),
            main: bank(0xa1000001),
            alternate: bank(0xb1000001),
            auto_lock: [0xa5, 0x81],
        }
    }
    fn register(&mut self, preset: u8, ecu: u16, did: u16) -> Option<&mut [u8]> {
        match (preset, ecu, did) {
            (33, TPMS, MAIN) => Some(&mut self.main),
            (33, TPMS, ALTERNATE) => Some(&mut self.alternate),
            (53, MS_MODULE, AUTO_LOCK) => Some(&mut self.auto_lock),
            _ => None,
        }
    }
}

impl Vehicle {
    pub fn with_coding_state(mut self, state: State) -> Self {
        self.coding = state;
        self
    }

    pub fn coding_state(&self) -> &State {
        &self.coding
    }

    pub fn prepare_coding(&mut self) -> io::Result<()> {
        if self.coding.vin == FIXTURE_VIN {
            self.coding.vin = State::new()?.vin;
        }
        Ok(())
    }

    pub(crate) fn vin(&self) -> &str {
        &self.coding.vin
    }

    pub fn ignition(mut self, on: bool) -> Self {
        self.ignition = on;
        self
    }

    pub(crate) fn coding_read(&mut self, ecu: u16, command: &str) -> Option<Vec<u8>> {
        let did = u16::from_str_radix(command.strip_prefix("22")?, 16).ok()?;
        if command.len() != 6 {
            return None;
        }
        let data = self.coding.register(self.preset, ecu, did)?;
        let [high, low] = did.to_be_bytes();
        let mut reply = vec![0x62, high, low];
        reply.extend_from_slice(data);
        Some(reply)
    }

    pub(crate) fn coding_write(&mut self, command: &str) -> (String, bool) {
        let header = self.header as u16;
        let reply = |data: &[u8]| self.frame(header + 8, data, false).join("\n");
        let Some(hex) = command.get(2..6) else {
            return (reply(&[0x7f, 0x2e, 0x31]), false);
        };
        let Ok(did) = u16::from_str_radix(hex, 16) else {
            return (reply(&[0x7f, 0x2e, 0x31]), false);
        };
        let bytes = command.as_bytes()[6..]
            .chunks(2)
            .map(|chunk| u8::from_str_radix(std::str::from_utf8(chunk).unwrap_or(""), 16))
            .collect::<Result<Vec<_>, _>>();
        let fault = match self.fault {
            Some(VehicleFault::Coding(fault)) => Some(fault),
            _ => None,
        };
        let rejection = match fault {
            Some(Fault::ConditionsNotCorrect) => Some(0x22),
            Some(Fault::SecurityDenied) => Some(0x33),
            Some(Fault::OutOfRange) => Some(0x31),
            Some(Fault::PendingWithoutFinalReply) => Some(0x78),
            _ if self.extended != Some(header) || !self.ignition || !self.stationary => Some(0x22),
            _ => None,
        };
        if let Some(code) = rejection {
            return (reply(&[0x7f, 0x2e, code]), false);
        }
        if fault == Some(Fault::PowerLossBeforeWrite) {
            self.extended = None;
            return (String::new(), true);
        }
        let Some(data) = self.coding.register(self.preset, header, did) else {
            return (
                self.frame(header + 8, &[0x7f, 0x2e, 0x31], false)
                    .join("\n"),
                false,
            );
        };
        let Ok(bytes) = bytes else {
            return (
                self.frame(header + 8, &[0x7f, 0x2e, 0x31], false)
                    .join("\n"),
                false,
            );
        };
        if data.len() != bytes.len() || !command.len().is_multiple_of(2) {
            return (
                self.frame(header + 8, &[0x7f, 0x2e, 0x31], false)
                    .join("\n"),
                false,
            );
        }
        data.copy_from_slice(&bytes);
        if fault == Some(Fault::IncorrectReadback) {
            if matches!(did, MAIN | ALTERNATE) {
                data.copy_within(4..8, 0);
            } else {
                data[0] ^= 0x80;
            }
        }
        if fault == Some(Fault::PowerLossAfterWrite) {
            self.extended = None;
            return (String::new(), true);
        }
        let reply = |data: &[u8]| self.frame(header + 8, data, false).join("\n");
        let [high, low] = did.to_be_bytes();
        let ack = reply(&[0x6e, high, low]);
        if fault == Some(Fault::PendingThenAcknowledged) {
            return (format!("{}\n{ack}", reply(&[0x7f, 0x2e, 0x78])), false);
        }
        (ack, false)
    }
}
