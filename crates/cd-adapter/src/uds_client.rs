use crate::{Adapter, CanAddressing, Error, Protocol, Response, Transport};
use cd_protocol::{
    obd,
    uds::{self, Reply, Request, Session},
    ProtocolError,
};
use std::fmt;

pub mod coding;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanBus {
    HsCan,
    MsCan,
}

impl fmt::Display for CanBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::HsCan => "HS-CAN",
            Self::MsCan => "MS-CAN",
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct UdsTarget {
    pub bus: CanBus,
    pub request_id: u32,
    pub response_id: u32,
    pub addressing: CanAddressing,
}

impl<T: Transport> Adapter<T> {
    pub fn select_stn_bus(&mut self, bus: CanBus) -> Result<(), Error> {
        self.protocol = None;
        self.header_width = None;
        self.uds_bus = None;
        self.capabilities.can_flow_control = false;
        self.capabilities.can_rx_filter = false;
        let command = match bus {
            CanBus::HsCan => "STP33",
            CanBus::MsCan => "STP53",
        };
        if !self.capabilities.reports_stn || !self.probe_ok(command)? {
            return Err(Error::BusUnavailable(bus));
        }
        let confirmed = match self.command("STPR") {
            Ok(reply) => stn_preset(&reply) == Some(bus),
            Err(Error::Rejected(_) | Error::NoData | Error::Malformed(_)) => false,
            Err(err) => return Err(err),
        };
        if !confirmed {
            return Err(Error::BusUnconfirmed(bus));
        }
        Ok(())
    }

    /// Switch to a physical CAN diagnostic target. Reinitialize before
    /// returning to functional OBD diagnostics.
    pub fn uds(&mut self, target: UdsTarget) -> Result<UdsSession<'_, T>, Error> {
        let addressing = target.addressing;
        if !cd_protocol::isotp::physical_ids_valid(
            target.request_id,
            target.response_id,
            addressing.can_29bit,
        ) || (addressing.can_29bit && target.bus == CanBus::MsCan)
        {
            return Err(Error::Malformed("invalid physical UDS CAN address".into()));
        }
        if self.identity.is_none() {
            return Err(Error::Rejected(
                "initialize the adapter before selecting a UDS target".into(),
            ));
        }
        if target.bus == CanBus::MsCan && !self.capabilities.reports_stn {
            return Err(Error::BusUnavailable(CanBus::MsCan));
        }
        if self.native_can {
            if addressing == CanAddressing::default() {
                self.set_header(target.request_id)?;
                self.set_rx_filter(Some(target.response_id))?;
            }
            self.protocol = None;
            return Ok(UdsSession {
                adapter: self,
                target,
            });
        }
        if self.elm_extended {
            self.expect_ok("ATCEA")?;
            self.expect_ok("ATNL")?;
            self.elm_extended = false;
        }
        let keep_hs_250 = target.bus == CanBus::HsCan && self.hs_can_250;
        let mode = (target.bus, addressing.can_29bit, keep_hs_250);
        let width = if addressing.can_29bit { 8 } else { 3 };
        if self.uds_bus != Some(mode) {
            // A fixed bus, filter and physical header cannot be reused by the
            // functional OBD clear service.
            self.protocol = None;
            self.header_width = None;
            self.uds_bus = None;
            self.capabilities.can_flow_control = false;
            self.capabilities.can_rx_filter = false;
            if addressing.can_29bit {
                self.set_standard_protocol(if keep_hs_250 {
                    Protocol::Can29Bit250
                } else {
                    Protocol::Can29Bit500
                })?;
            } else if keep_hs_250 {
                self.set_standard_protocol(Protocol::Can11Bit250)?;
            } else if self.capabilities.reports_stn {
                self.select_stn_bus(target.bus)?;
            } else {
                match self.set_standard_protocol(Protocol::Can11Bit500) {
                    Err(Error::Rejected(_)) => return Err(Error::BusUnavailable(target.bus)),
                    result => result?,
                }
            }
            for command in ["ATCAF1", "ATH1", "ATCFC1", "ATAT0"] {
                self.expect_ok(command)?;
            }
            if self.capabilities.reports_stn {
                self.expect_ok("STPTO5000")?;
            } else {
                self.expect_ok("ATSTFF")?;
            }
            if !self.probe_ok("ATCRA")? {
                return Err(Error::Rejected("CAN receive filter unavailable".into()));
            }
            self.header_width = Some(width);
            self.capabilities.can_flow_control = true;
            self.capabilities.can_rx_filter = true;
            self.uds_bus = Some(mode);
        }
        // The adapter sends flow control to the physical request ID, even
        // when the OEM's response ID is not request ID + 8.
        self.set_rx_filter(Some(target.response_id))?;
        self.set_header(target.request_id)?;
        self.expect_ok(&format!("ATFCSH{:0width$X}", target.request_id))?;
        if let Some([tx, rx]) = addressing.extended_address {
            self.expect_ok(&format!("ATFCSD{tx:02X}300000"))?;
            self.elm_extended = true;
            self.expect_ok("ATAL")?;
            self.expect_ok(&format!("ATCEA{tx:02X}"))?;
            self.expect_ok(&format!("ATCER{rx:02X}"))?;
        } else {
            self.expect_ok("ATFCSD300000")?;
        }
        self.expect_ok("ATFCSM1")?;
        Ok(UdsSession {
            adapter: self,
            target,
        })
    }
}

fn stn_preset(reply: &str) -> Option<CanBus> {
    let normalized: String = reply
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let preset = normalized.strip_prefix("stpr").unwrap_or(&normalized);
    match preset.trim_start_matches(':') {
        "33" | "iso15765,11-bittx,500kbps,dlc=8" => Some(CanBus::HsCan),
        "53" | "iso15765,11-bittx,125kbps,dlc=8" => Some(CanBus::MsCan),
        _ => None,
    }
}

pub struct UdsSession<'a, T> {
    adapter: &'a mut Adapter<T>,
    target: UdsTarget,
}

impl<T: Transport> UdsSession<'_, T> {
    fn exchange(&mut self, request: Request) -> Result<Vec<u8>, Error> {
        let addressing = self.target.addressing;
        let responses = if addressing == CanAddressing::default() {
            self.adapter.request(&request.bytes())?
        } else {
            if !matches!(request, Request::ReadDid(_)) {
                return Err(Error::Rejected(
                    "addressed UDS supports DID reads only".into(),
                ));
            }
            let bytes = request.bytes();
            if let Some(can) = self.adapter.link.transport.can_diagnostics() {
                can.query_addressed(
                    self.target.request_id,
                    self.target.response_id,
                    addressing,
                    &bytes,
                )?
                .into_iter()
                .map(|reply| Response {
                    source: Some(reply.id),
                    data: reply.data,
                })
                .collect()
            } else {
                self.adapter
                    .elm_request(&bytes, addressing.extended_address.map(|[_, rx]| rx))?
            }
        };
        let mut pending = None;
        for response in responses {
            if response.source != Some(self.target.response_id) {
                continue;
            }
            if let Request::ReadDid(expected) = request {
                if let [0x62, high, low, ..] = response.data.as_slice() {
                    if u16::from_be_bytes([*high, *low]) != expected {
                        continue;
                    }
                }
            }
            match request.parse(&response.data) {
                Ok(_) => return Ok(response.data),
                Err(err @ ProtocolError::NegativeResponse { code: 0x78, .. }) => {
                    pending = Some(err)
                }
                Err(err) => return Err(err.into()),
            }
        }
        // The prompt ends the adapter transaction. Never resend a request
        // simply because its ECU is still processing it.
        Err(pending.map_or(Error::NoData, Error::Protocol))
    }

    pub fn read_did(&mut self, did: u16) -> Result<Vec<u8>, Error> {
        let request = Request::ReadDid(did);
        Ok(uds::data_by_identifier(did, &self.exchange(request)?)?.to_vec())
    }

    pub fn read_dtcs(&mut self, mask: u8) -> Result<(u8, Vec<[u8; 4]>), Error> {
        let request = Request::ReadDtcs(mask);
        match request.parse(&self.exchange(request)?)? {
            Reply::Dtcs { available, records } => Ok((available, records.to_vec())),
            _ => unreachable!(),
        }
    }

    /// Only select an extended session when the target's documentation confirms
    /// it is appropriate for read-only diagnostics. This client never selects
    /// a programming session.
    pub fn set_session(&mut self, session: Session) -> Result<(), Error> {
        self.exchange(Request::Session(session)).map(|_| ())
    }

    pub fn tester_present(&mut self) -> Result<(), Error> {
        self.exchange(Request::TesterPresent).map(|_| ())
    }

    pub fn read_pid(&mut self, pid: u8) -> Result<Vec<u8>, Error> {
        if self.target.addressing != CanAddressing::default() {
            return Err(Error::Rejected(
                "addressed UDS supports DID reads only".into(),
            ));
        }
        if self.target.bus != CanBus::HsCan {
            return Err(Error::Rejected("emissions PIDs require HS-CAN".into()));
        }
        let request = obd::live(pid);
        let replies = self.adapter.request(&request)?;
        let response = replies
            .iter()
            .find(|reply| reply.source == Some(self.target.response_id))
            .ok_or(Error::NoData)?;
        Ok(obd::pid_response(&request, &response.data)?.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cd_transport::MemoryTransport;
    use std::time::Duration;

    #[test]
    fn physical_hs_probe_keeps_the_detected_250_kbit_protocol() {
        for stn in [false, true] {
            let mut headers = false;
            let mut can_29bit_250 = false;
            let mut memory = true;
            let transport = MemoryTransport::new(move |command: &[u8]| {
                let reply = match command {
                    b"ATZ" | b"ATI" => "ELM327",
                    b"STI" if stn => "STN1170",
                    b"STI" => "?",
                    b"ATDPN" => "A8",
                    b"ATH1" => {
                        headers = true;
                        "OK"
                    }
                    b"0100" if headers => "7E8 06 41 00 BE 1F A8 13",
                    b"0100" => "41 00 BE 1F A8 13",
                    b"ATTP6" | b"ATTP7" | b"STP33" => {
                        panic!("switched away from the working 250 kbit/s bus")
                    }
                    [b'A', b'T', b'S', b'P', b'1'..=b'9'] => {
                        panic!("persisted protocol selection")
                    }
                    b"ATM0" => {
                        memory = false;
                        "OK"
                    }
                    b"ATTP8" => {
                        assert!(!memory);
                        "OK"
                    }
                    b"ATTP9" => {
                        assert!(!memory);
                        can_29bit_250 = true;
                        "OK"
                    }
                    b"22F1A0" if can_29bit_250 => "18DAF110 04 62 F1 A0 2A",
                    _ => "OK",
                };
                Ok(format!("{reply}\r>").into_bytes())
            });
            let mut adapter = Adapter::new(transport, Duration::from_millis(100));
            adapter.initialize().unwrap();
            assert_eq!(
                adapter.detect_protocol().unwrap().protocol,
                Protocol::Can11Bit250
            );
            let mut target = adapter
                .uds(UdsTarget {
                    bus: CanBus::HsCan,
                    request_id: 0x7e0,
                    response_id: 0x7e8,
                    addressing: Default::default(),
                })
                .unwrap();
            assert_eq!(target.read_pid(0).unwrap(), [0xbe, 0x1f, 0xa8, 0x13]);
            let mut target = adapter
                .uds(UdsTarget {
                    bus: CanBus::HsCan,
                    request_id: 0x18da_10f1,
                    response_id: 0x18da_f110,
                    addressing: CanAddressing {
                        can_29bit: true,
                        ..Default::default()
                    },
                })
                .unwrap();
            assert_eq!(target.read_did(0xf1a0).unwrap(), [42]);
        }
    }

    fn adapter(stn: bool, ms: bool) -> Adapter<impl Transport> {
        Adapter::new(
            MemoryTransport::new(move |command: &[u8]| {
                let reply = match command {
                    b"ATI" | b"ATZ" => "ELM327",
                    b"STI" if stn => "STN1170",
                    b"STI" => "?",
                    b"STP53" if ms => "OK",
                    b"STP53" => "?",
                    b"STPR" => " stpr\r ISO 15765, 11-bit Tx, 125kbps, DLC=8 ",
                    b"22F190" => "7E8 03 7F 22 78\r7E8 10 09 62 F1 90 31 32 33\r7E8 21 34 35 36",
                    b"22F191" => "7E8 03 7F 22 78",
                    b"22F192" => "7E8 03 7F 22 22",
                    b"22F193" => "7E8 03 7F 22 31",
                    b"22F194" => "7E8 04 62 F1 91 55\r7E8 04 62 F1 94 2A",
                    b"22F195" => "7E8 04 62 F1 91 55",
                    b"190208" => "7E8 07 59 02 FF 01 71 00 08",
                    b"1001" => "7E8 06 50 01 00 32 01 F4",
                    b"1003" => "7E8 06 50 03 00 32 01 F4",
                    b"3E00" => "7E8 02 7E 00",
                    _ => "OK",
                };
                Ok(format!("{reply}\r>").into_bytes())
            }),
            Duration::from_millis(100),
        )
    }

    #[test]
    fn matches_routed_multiframe_and_completes_pending_only_with_final_reply() {
        let mut adapter = adapter(true, true);
        adapter.initialize().unwrap();
        let mut session = adapter
            .uds(UdsTarget {
                bus: CanBus::MsCan,
                request_id: 0x700,
                response_id: 0x7e8,
                addressing: Default::default(),
            })
            .unwrap();
        assert_eq!(session.read_did(0xf190).unwrap(), b"123456");
        for (did, code) in [(0xf191, 0x78), (0xf192, 0x22), (0xf193, 0x31)] {
            assert!(
                matches!(session.read_did(did), Err(Error::Protocol(ProtocolError::NegativeResponse { service: 0x22, code: actual })) if actual == code)
            );
        }
        assert_eq!(session.read_did(0xf194).unwrap(), [42]);
        assert!(matches!(session.read_did(0xf195), Err(Error::NoData)));
        session.set_session(Session::Default).unwrap();
        session.set_session(Session::Extended).unwrap();
        assert_eq!(session.read_dtcs(8).unwrap(), (0xff, vec![[1, 0x71, 0, 8]]));
        session.tester_present().unwrap();
    }

    #[test]
    fn ms_requires_both_stn_identification_and_confirmed_preset() {
        for stn in [false, true] {
            let mut adapter = adapter(stn, false);
            adapter.initialize().unwrap();
            assert!(matches!(
                adapter.uds(UdsTarget {
                    bus: CanBus::MsCan,
                    request_id: 0x700,
                    response_id: 0x708,
                    addressing: Default::default(),
                }),
                Err(Error::BusUnavailable(CanBus::MsCan))
            ));
        }
    }

    #[test]
    fn stn_protocol_numbers_and_names_confirm_only_the_documented_presets() {
        for (reply, expected) in [
            (" 33 ", Some(CanBus::HsCan)),
            ("stpr\r\n53", Some(CanBus::MsCan)),
            (
                "STPR: ISO 15765, 11-bit Tx, 500kbps, DLC=8",
                Some(CanBus::HsCan),
            ),
            (
                " iso 15765, 11-bit tx, 125 kbps, dlc=8 ",
                Some(CanBus::MsCan),
            ),
            ("54", None),
            ("ISO 15765, 29-bit Tx, 125kbps, DLC=8", None),
            ("unrecognized", None),
        ] {
            assert_eq!(stn_preset(reply), expected);
        }

        let mut adapter = adapter(true, true);
        adapter.initialize().unwrap();
        let result = adapter.uds(UdsTarget {
            bus: CanBus::HsCan,
            request_id: 0x7e0,
            response_id: 0x7e8,
            addressing: Default::default(),
        });
        assert!(matches!(result, Err(Error::BusUnconfirmed(CanBus::HsCan))));
        assert_eq!(
            Error::BusUnconfirmed(CanBus::HsCan).to_string(),
            "could not confirm bus (HS-CAN); check adapter firmware"
        );
    }
}
