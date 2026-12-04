use cd_db::overlay;
use cd_transport::{MemoryTransport, Transport};
use std::{collections::BTreeSet, io};

pub mod coding;
pub mod tpms;

pub const PCM: u16 = 0x7e0;
pub const TCM: u16 = 0x7e1;
pub const ABS: u16 = 0x7b0;
const TPMS: u16 = 0x750;
const MS_MODULE: u16 = 0x760;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Personality {
    #[default]
    Stn1170,
    ElmClone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    NoData,
    BufferFull,
    LowVoltageReset,
    TruncatedVin,
    ResponsePending,
    Coding(coding::Fault),
}

pub struct Vehicle {
    personality: Personality,
    fault: Option<Fault>,
    echo: bool,
    linefeeds: bool,
    spaces: bool,
    headers: bool,
    header: u32,
    preset: u8,
    filter: Option<u32>,
    can_29bit: bool,
    request_address: Option<u8>,
    response_address: Option<u8>,
    flow_header: Option<u32>,
    flow_data: String,
    flow_custom: bool,
    connected: bool,
    cleared_ecus: BTreeSet<u16>,
    stationary: bool,
    tick: u16,
    coding: coding::State,
    extended: Option<u16>,
    ignition: bool,
}

impl Default for Vehicle {
    fn default() -> Self {
        Self::new(Personality::Stn1170, None)
    }
}

impl Vehicle {
    pub fn new(personality: Personality, fault: Option<Fault>) -> Self {
        Self {
            personality,
            fault,
            echo: true,
            linefeeds: false,
            spaces: true,
            headers: false,
            header: 0x7df,
            preset: 0,
            filter: None,
            can_29bit: false,
            request_address: None,
            response_address: None,
            flow_header: None,
            flow_data: String::new(),
            flow_custom: false,
            connected: false,
            cleared_ecus: BTreeSet::new(),
            stationary: false,
            tick: 0,
            coding: coding::State::fixture(),
            extended: None,
            ignition: true,
        }
    }

    pub fn transport(self) -> impl Transport {
        let mut vehicle = self;
        MemoryTransport::new(move |command: &[u8]| vehicle.respond(command))
    }

    pub fn stationary(mut self, stationary: bool) -> Self {
        self.stationary = stationary;
        self
    }

    pub fn respond(&mut self, input: &[u8]) -> io::Result<Vec<u8>> {
        let input = std::str::from_utf8(input).map_err(|_| io::ErrorKind::InvalidData)?;
        let command = input.replace(' ', "").to_ascii_uppercase();
        let echo = self.echo;
        let mut lost = false;
        let result = match command.as_str() {
            "ATZ" => {
                self.echo = true;
                self.linefeeds = false;
                self.spaces = true;
                self.headers = false;
                self.header = 0x7df;
                self.preset = 0;
                self.filter = None;
                self.can_29bit = false;
                self.request_address = None;
                self.response_address = None;
                self.flow_header = None;
                self.flow_data.clear();
                self.flow_custom = false;
                self.connected = false;
                self.extended = None;
                self.ati().into()
            }
            "ATI" => self.ati().into(),
            "STI" if self.personality == Personality::Stn1170 => {
                "STN1170 v4.3.0 (simulated)".into()
            }
            "ATE0" => {
                self.echo = false;
                "OK".into()
            }
            "ATL0" => {
                self.linefeeds = false;
                "OK".into()
            }
            "ATS1" => {
                self.spaces = true;
                "OK".into()
            }
            "ATH0" => {
                self.headers = false;
                "OK".into()
            }
            "ATH1" => {
                self.headers = true;
                "OK".into()
            }
            "ATSP0" => {
                self.preset = 0;
                self.can_29bit = false;
                self.connected = false;
                "OK".into()
            }
            "ATM0" => "OK".into(),
            "ATTP6" | "ATTP7" | "ATTP8" | "ATTP9" => {
                self.preset = 33;
                self.can_29bit = matches!(command.as_str(), "ATTP7" | "ATTP9");
                "OK".into()
            }
            "STP33" if self.personality == Personality::Stn1170 => {
                self.preset = 33;
                self.can_29bit = false;
                "OK".into()
            }
            "STP53" if self.personality == Personality::Stn1170 => {
                self.preset = 53;
                self.can_29bit = false;
                "OK".into()
            }
            "STPR" if self.personality == Personality::Stn1170 => self.preset.to_string(),
            "ATDPN" => if self.connected { "A6" } else { "A0" }.into(),
            "ATRV" if self.fault == Some(Fault::Coding(coding::Fault::LowVoltage)) => {
                "12.1V".into()
            }
            "ATRV" => "12.6V".into(),
            "ATIGN" => if self.ignition { "ON" } else { "OFF" }.into(),
            "ATCAF1" => "OK".into(),
            "ATCEA" => {
                self.request_address = None;
                self.response_address = None;
                "OK".into()
            }
            s if s.starts_with("ATCEA") && s.len() == 7 => match u8::from_str_radix(&s[5..], 16) {
                Ok(address) => {
                    self.request_address = Some(address);
                    "OK".into()
                }
                Err(_) => "?".into(),
            },
            s if s.starts_with("ATCER") && s.len() == 7 => match u8::from_str_radix(&s[5..], 16) {
                Ok(address) => {
                    self.response_address = Some(address);
                    "OK".into()
                }
                Err(_) => "?".into(),
            },
            "ATCFC1" if self.personality == Personality::Stn1170 => "OK".into(),
            "ATAT0" | "ATSTFF" | "ATAL" | "ATNL" => "OK".into(),
            "ATFCSM1" => {
                self.flow_custom = true;
                "OK".into()
            }
            s if s.starts_with("ATFCSD") => {
                self.flow_data = s[6..].into();
                "OK".into()
            }
            "STPTO5000" if self.personality == Personality::Stn1170 => "OK".into(),
            s if s.starts_with("ATFCSH") => match self.parse_id(&s[6..]) {
                Some(id) => {
                    self.flow_header = Some(id);
                    "OK".into()
                }
                None => "?".into(),
            },
            "ATCRA" if self.personality == Personality::Stn1170 => {
                self.filter = None;
                "OK".into()
            }
            s if s.starts_with("ATCRA") && self.personality == Personality::Stn1170 => {
                if let Some(id) = self.parse_id(&s[5..]) {
                    self.filter = Some(id);
                    "OK".into()
                } else {
                    "?".into()
                }
            }
            s if s.starts_with("ATSH") => {
                if let Some(id) = self.parse_id(&s[4..]) {
                    self.header = id;
                    "OK".into()
                } else {
                    "?".into()
                }
            }
            s if s.starts_with("STPXD:2E")
                && self.personality == Personality::Stn1170
                && !self.can_29bit
                && self.request_address.is_none() =>
            {
                let (reply, interrupted) = self.coding_write(&s[6..]);
                lost = interrupted;
                reply
            }
            s if s.len() >= 2
                && s.len().is_multiple_of(2)
                && s.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                self.diagnostic(s)
            }
            _ => "?".into(),
        };
        if lost {
            return Ok(Vec::new());
        }
        let separator = if self.linefeeds { "\r\n" } else { "\r" };
        let echoed = if echo {
            format!("{input}{separator}")
        } else {
            String::new()
        };
        Ok(format!("{echoed}{}{separator}>", result.replace('\n', separator)).into_bytes())
    }

    fn ati(&self) -> &'static str {
        match self.personality {
            Personality::Stn1170 => "ELM327 v1.4b (simulated)",
            Personality::ElmClone => "ELM327 v2.1 (simulated clone)",
        }
    }

    fn diagnostic(&mut self, command: &str) -> String {
        match self.fault {
            Some(Fault::NoData) => return "NO DATA".into(),
            Some(Fault::BufferFull) => return "BUFFER FULL".into(),
            Some(Fault::LowVoltageReset) => return "LV RESET".into(),
            _ => {}
        }
        let search = !self.connected;
        self.connected = true;
        self.tick = self.tick.wrapping_add(1);
        if self.can_29bit || self.request_address.is_some() {
            return self.addressed_did(command);
        }
        let targets = if self.header == 0x7df {
            vec![PCM, TCM]
        } else {
            vec![self.header as u16]
        };
        let mut lines = Vec::new();
        if search {
            lines.push("SEARCHING...".into());
        }
        let count = lines.len();
        for id in targets {
            let source = overlay_ecus(u32::from(id), false, None)
                .next()
                .map_or(id + 8, |ecu| ecu.response_id as u16);
            if self
                .filter
                .is_some_and(|filter| filter != u32::from(source))
            {
                continue;
            }
            if let Some(data) = self.ecu(id, command) {
                lines.extend(self.frame(
                    source,
                    &data,
                    command == "0902" && self.fault == Some(Fault::TruncatedVin),
                ));
            }
        }
        if lines.len() == count {
            lines.push("NO DATA".into());
        }
        lines.join("\n")
    }

    fn addressed_did(&self, command: &str) -> String {
        let simulated = simulated_did(self.header, self.can_29bit, self.request_address, command)
            .and_then(|payload| {
                let ecu = overlay_ecus(self.header, self.can_29bit, self.request_address).next()?;
                let address = ecu.isotp_extended_address.as_ref();
                let flow = address.map_or("300000".into(), |a| format!("{:02X}300000", a.request));
                Some((ecu.response_id, address.map(|a| a.response), flow, payload))
            });
        let (source, address, flow, payload) = if let Some(simulated) = simulated {
            simulated
        } else {
            match (self.can_29bit, self.request_address, self.header, command) {
                (true, None, 0x18da_10f1, "22F1A0") => (
                    0x18da_f110,
                    None,
                    "300000".into(),
                    vec![0x62, 0xf1, 0xa0, 1, 2, 3, 4],
                ),
                (false, Some(0x07), 0x6f1, "22F1A1") => (
                    0x607,
                    Some(0xf1),
                    "07300000".into(),
                    vec![0x62, 0xf1, 0xa1, 1, 2, 3, 4],
                ),
                (true, Some(0x08), 0x18da_11f1, "22F1A2") => (
                    0x18da_f111,
                    Some(0xf2),
                    "08300000".into(),
                    vec![0x62, 0xf1, 0xa2, 1, 2, 3, 4],
                ),
                _ => return "NO DATA".into(),
            }
        };
        if !self.headers
            || self.filter != Some(source)
            || self.flow_header != Some(self.header)
            || self.flow_data != flow
            || !self.flow_custom
            || self.response_address != address
        {
            return "NO DATA".into();
        }
        let width = if self.can_29bit { 8 } else { 3 };
        let joiner = if self.spaces { " " } else { "" };
        cd_protocol::isotp::segment_addressed(&payload, address)
            .expect("simulated DID fits classic CAN")
            .into_iter()
            .map(|frame| format!("{source:0width$X}{joiner}{}", hex(&frame, joiner)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn parse_id(&self, value: &str) -> Option<u32> {
        let (width, max) = if self.can_29bit {
            (8, 0x1fff_ffff)
        } else {
            (3, 0x7ff)
        };
        (value.len() == width)
            .then(|| u32::from_str_radix(value, 16).ok())
            .flatten()
            .filter(|&id| id <= max)
    }

    fn ecu(&mut self, id: u16, command: &str) -> Option<Vec<u8>> {
        if self.preset != 53 {
            if let Some(reply) = simulated_did(u32::from(id), false, None, command) {
                return Some(reply);
            }
        }
        if (self.preset == 53 && id != MS_MODULE)
            || (self.preset != 53 && !matches!(id, PCM | TCM | ABS | TPMS))
        {
            return None;
        }
        if id == ABS
            && command != "0100"
            && !command.starts_with("19")
            && command != "3E00"
            && !command.starts_with("10")
        {
            return None;
        }
        if matches!(id, TPMS | MS_MODULE)
            && !["22", "19", "10", "3E"]
                .iter()
                .any(|prefix| command.starts_with(prefix))
        {
            return None;
        }
        if let Some(reply) = self.coding_read(id, command) {
            return Some(reply);
        }
        let t = self.tick % 32;
        let codes_cleared = self.cleared_ecus.contains(&id);
        let rpm = (if self.stationary {
            0
        } else {
            (900 + t * 75) * 4
        })
        .to_be_bytes();
        let payload = match (id, command) {
            (PCM, "0100") => {
                let mut bits = bitmap(&[1, 4, 5, 6, 7, 11, 12, 13, 15, 16, 17, 0x20], 0);
                bits.splice(0..0, [0x41, 0x00]);
                bits
            }
            (TCM | ABS, "0100") => vec![0x41, 0, 0, 8, 0, 0],
            (PCM, "0120") => [vec![0x41, 0x20], bitmap(&[0x24, 0x33, 0x40], 0x20)].concat(),
            (PCM, "0140") => [vec![0x41, 0x40], bitmap(&[0x42, 0x44, 0x5c, 0x5e], 0x40)].concat(),
            (PCM, "0101") if codes_cleared => vec![0x41, 1, 0, 0x77, 0xa1, 0xa1],
            (PCM, "0101") => vec![0x41, 1, 0x82, 7, 0xa1, 0],
            (PCM, "0104") => vec![0x41, 4, 60 + t as u8 * 2],
            (PCM, "0105") => vec![0x41, 5, 128 + (t / 8) as u8],
            (PCM, "0106") => vec![0x41, 6, 144 + (t / 8) as u8],
            (PCM, "0107") => vec![0x41, 7, 140],
            (PCM, "010B") => vec![0x41, 0x0b, 35 + t as u8],
            (PCM, "010C") => vec![0x41, 0x0c, rpm[0], rpm[1]],
            (_, "010D") => vec![0x41, 0x0d, if self.stationary { 0 } else { (t * 3) as u8 }],
            (PCM, "010F") => vec![0x41, 0x0f, 65],
            (PCM, "0110") => vec![0x41, 0x10, 1, t as u8 * 4],
            (PCM, "0111") => vec![0x41, 0x11, 40 + t as u8 * 3],
            (PCM, "0124") => vec![0x41, 0x24, 0x81, t as u8, 0x1f, 0x40],
            (PCM, "0133") => vec![0x41, 0x33, 101],
            (PCM, "0142") => vec![0x41, 0x42, 0x36, 0xb0],
            (PCM, "0144") => vec![0x41, 0x44, 0x80, 0],
            (PCM, "015C") => vec![0x41, 0x5c, 133],
            (PCM, "015E") => vec![0x41, 0x5e, 0, 50 + t as u8],
            (PCM, "020C00") if !codes_cleared => vec![0x42, 0x0c, 0, 0x22, 0x60],
            (PCM, "020200") if !codes_cleared => vec![0x42, 2, 0, 1, 0x71],
            (PCM, "03") if !codes_cleared => vec![0x43, 2, 0x01, 0x71, 0x03, 0x00],
            (TCM, "03") if !codes_cleared => vec![0x43, 1, 0x07, 0x11],
            (_, "03") => vec![0x43, 0],
            (_, "04") => {
                self.cleared_ecus.insert(id);
                vec![0x44]
            }
            (PCM, "07") if !codes_cleared => vec![0x47, 1, 0x01, 0x33],
            (_, "07") => vec![0x47, 0],
            (PCM, "0A") => vec![0x4a, 1, 0x04, 0x20],
            (_, "0A") => vec![0x4a, 0],
            (PCM, "0900") => vec![0x49, 0, 0x40, 0, 0, 0],
            (PCM, "0902") => [b"\x49\x02\x01".as_slice(), self.vin().as_bytes()].concat(),
            (PCM, "22F190") if self.fault == Some(Fault::ResponsePending) => vec![0x7f, 0x22, 0x78],
            (PCM, "22F190") => [b"\x62\xf1\x90".as_slice(), self.vin().as_bytes()].concat(),
            (PCM, "220005") => vec![0x62, 0, 5, 128 + (t / 8) as u8],
            (PCM, "220917") => vec![0x62, 0x09, 0x17, 0x02, 0x80],
            (PCM, "220918") => vec![0x62, 0x09, 0x18, 0x10, 0x40],
            (PCM, "22012B") => vec![0x62, 0x01, 0x2b, 0x01, 0xf4],
            (PCM, "2215D4") => vec![0x62, 0x15, 0xd4, 0x09, 0x60],
            (PCM, "22069E") => vec![0x62, 0x06, 0x9e, 0x70],
            (PCM, "2214B1") => vec![0x62, 0x14, 0xb1, 0x00, 0x5a],
            (PCM, "22102A") => vec![0x62, 0x10, 0x2a, 0x0e, 0xa6],
            (PCM, "22102B") => vec![0x62, 0x10, 0x2b, 0x07, 0x3a],
            (PCM, "222005") => vec![0x62, 0x20, 0x05, 0x04, 0xec],
            (PCM, "221141") => vec![0x62, 0x11, 0x41, 0x87],
            (PCM, "221154") => vec![0x62, 0x11, 0x54, 0x82],
            (PCM, "222007") => vec![0x62, 0x20, 0x07, 0x0d, 0xde],
            (PCM, "2210E7") => vec![0x62, 0x10, 0xe7, 133],
            (PCM, "22E100") => vec![0x62, 0xe1, 0x00, 128],
            (TCM, "22E110") => vec![0x62, 0xe1, 0x10, 0x04, 0xe2],
            (TCM, "22E111") => vec![0x62, 0xe1, 0x11, 0, 75],
            (TPMS, "22E120") => {
                let mut reply = vec![0x62, 0xe1, 0x20];
                for id in &tpms::OWN_IDS[..4] {
                    reply.extend_from_slice(&(*id as u32).to_be_bytes());
                }
                reply
            }
            (PCM, "22E200") => vec![0x62, 0xe2, 0x00, 0, 88],
            (PCM, "22E201") => vec![0x62, 0xe2, 0x01, 0x01, 0x18],
            (PCM, "22E202") => vec![0x62, 0xe2, 0x02, 0x04, 0x4c],
            (TCM, "22E210") => vec![0x62, 0xe2, 0x10, 0x04, 0xe2],
            (MS_MODULE, "22E300") => vec![0x62, 0xe3, 0x00, 42],
            (_, s) if s.starts_with("22") => vec![0x7f, 0x22, 0x31],
            (_, s) if s.starts_with("1902") && s.len() == 6 => {
                let mask = u8::from_str_radix(&s[4..], 16).ok()?;
                let mut result = vec![0x59, 2, 0xff];
                if id == PCM && mask & 0x08 != 0 {
                    result.extend_from_slice(&[0x01, 0x71, 0x00, 0x08]);
                }
                result
            }
            (_, "1001") => {
                self.extended = None;
                vec![0x50, 1, 0, 50, 1, 244]
            }
            (_, "1003") => {
                self.extended = Some(id);
                vec![0x50, 3, 0, 50, 1, 244]
            }
            (_, "3E00") => vec![0x7e, 0],
            _ => return None,
        };
        Some(payload)
    }

    fn frame(&self, source: u16, payload: &[u8], truncated: bool) -> Vec<String> {
        if self.headers {
            let frames =
                cd_protocol::isotp::segment(payload).expect("simulated replies fit classic CAN");
            let joiner = if self.spaces { " " } else { "" };
            let frame_count = if truncated { 1 } else { frames.len() };
            frames
                .into_iter()
                .take(frame_count)
                .map(|frame| format!("{source:03X}{joiner}{}", hex(&frame, joiner)))
                .collect()
        } else if payload.len() > 7 {
            let mut lines = vec![format!("{:03X}", payload.len())];
            let chunks = [&payload[..6]].into_iter().chain(payload[6..].chunks(7));
            for (index, frame) in chunks
                .enumerate()
                .take(if truncated { 1 } else { usize::MAX })
            {
                lines.push(format!("{index:X}: {}", hex(frame, " ")));
            }
            lines
        } else {
            vec![hex(payload, " ")]
        }
    }
}

fn bitmap(pids: &[u8], base: u8) -> Vec<u8> {
    pids.iter()
        .filter(|&&pid| pid > base && pid - base <= 32)
        .fold(0u32, |bits, &pid| bits | (1 << (32 - (pid - base))))
        .to_be_bytes()
        .to_vec()
}

fn hex(data: &[u8], joiner: &str) -> String {
    data.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(joiner)
}

fn overlay_ecus(
    request_id: u32,
    can_29bit: bool,
    extended: Option<u8>,
) -> impl Iterator<Item = &'static overlay::Ecu> {
    overlay::bundled()
        .iter()
        .filter(|overlay| overlay.simulator_only)
        .flat_map(|overlay| &overlay.ecus)
        .filter(move |ecu| {
            ecu.request_id == request_id
                && ecu.can_29bit == can_29bit
                && ecu.isotp_extended_address.as_ref().map(|a| a.request) == extended
        })
}

/// Positive `22` reply built from the `simulation` data of a bundled simulator-only overlay.
fn simulated_did(
    request_id: u32,
    can_29bit: bool,
    extended: Option<u8>,
    command: &str,
) -> Option<Vec<u8>> {
    let did = command
        .strip_prefix("22")
        .filter(|hex| hex.len() == 4)
        .and_then(|hex| u16::from_str_radix(hex, 16).ok())?;
    overlay_ecus(request_id, can_29bit, extended).find_map(|ecu| {
        let data = ecu.did(did)?.simulation.as_ref()?.data()?;
        Some([vec![0x62], did.to_be_bytes().to_vec(), data].concat())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_marks_supported_readiness_monitors_incomplete() {
        let mut vehicle = Vehicle::default().stationary(true);
        assert_eq!(
            vehicle.ecu(PCM, "0101").unwrap(),
            [0x41, 1, 0x82, 7, 0xa1, 0]
        );
        assert_eq!(vehicle.ecu(PCM, "04").unwrap(), [0x44]);
        assert_eq!(
            vehicle.ecu(PCM, "0101").unwrap(),
            [0x41, 1, 0, 0x77, 0xa1, 0xa1]
        );
    }
}

#[cfg(test)]
mod overlay_simulation {
    use std::collections::HashMap;

    #[test]
    fn overlays_sharing_an_ecu_address_simulate_the_same_did_data() {
        let mut seen = HashMap::new();
        for overlay in super::overlay::bundled() {
            for ecu in &overlay.ecus {
                let extended = ecu.isotp_extended_address.as_ref().map(|a| a.request);
                for did in &ecu.dids {
                    if let Some(simulation) = &did.simulation {
                        let key = (ecu.request_id, ecu.can_29bit, extended, did.did);
                        let response = seen.entry(key).or_insert(&simulation.response);
                        assert_eq!(
                            *response, &simulation.response,
                            "{} {:04X}",
                            overlay.id, did.did
                        );
                    }
                }
            }
        }
        assert!(seen.len() >= 40);
    }
}
