use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Live = 1,
    FreezeFrame = 2,
    StoredDtcs = 3,
    Clear = 4,
    PendingDtcs = 7,
    VehicleInfo = 9,
    PermanentDtcs = 10,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    Malformed,
    UnexpectedService,
    NegativeResponse { service: u8, code: u8 },
    WrongSequence { expected: u8, got: u8 },
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed => f.write_str("malformed protocol payload"),
            Self::UnexpectedService => f.write_str("unexpected protocol service or identifier"),
            Self::NegativeResponse { service, code } => {
                write!(f, "negative response for 0x{service:02X}: NRC 0x{code:02X}")?;
                match code {
                    0x22 => f.write_str(" (conditions not correct)"),
                    0x31 => f.write_str(" (request out of range)"),
                    0x33 => f.write_str(" (security access denied; no unlock is attempted)"),
                    0x78 => f.write_str(" (response pending; no final response)"),
                    _ => Ok(()),
                }
            }
            Self::WrongSequence { expected, got } => {
                write!(f, "ISO-TP sequence {got}, expected {expected}")
            }
        }
    }
}

impl std::error::Error for ProtocolError {}

pub fn positive_response(service: u8, data: &[u8]) -> Result<&[u8], ProtocolError> {
    match data {
        [0x7f, rejected, code, ..] if *rejected == service => {
            Err(ProtocolError::NegativeResponse {
                service,
                code: *code,
            })
        }
        [positive, rest @ ..] if service.checked_add(0x40) == Some(*positive) => Ok(rest),
        [] => Err(ProtocolError::Malformed),
        _ => Err(ProtocolError::UnexpectedService),
    }
}

pub mod obd {
    use super::{positive_response, Mode, ProtocolError};

    pub fn live(pid: u8) -> [u8; 2] {
        [Mode::Live as u8, pid]
    }

    pub fn freeze_frame(pid: u8, index: u8) -> [u8; 3] {
        [Mode::FreezeFrame as u8, pid, index]
    }

    pub fn vehicle_info(pid: u8) -> [u8; 2] {
        [Mode::VehicleInfo as u8, pid]
    }

    pub fn pid_response<'a>(request: &[u8], reply: &'a [u8]) -> Result<&'a [u8], ProtocolError> {
        match request {
            [service, identifiers @ ..] if !identifiers.is_empty() => {
                positive_response(*service, reply)?
                    .strip_prefix(identifiers)
                    .ok_or(ProtocolError::UnexpectedService)
            }
            _ => Err(ProtocolError::Malformed),
        }
    }

    pub fn can_vin(reply: &[u8]) -> Result<&str, ProtocolError> {
        let vin = pid_response(&vehicle_info(2), reply)?
            .strip_prefix(&[1])
            .ok_or(ProtocolError::Malformed)?;
        if vin.len() != 17
            || !vin.iter().all(|b| {
                b.is_ascii_digit() || (b.is_ascii_uppercase() && !matches!(b, b'I' | b'O' | b'Q'))
            })
        {
            return Err(ProtocolError::Malformed);
        }
        std::str::from_utf8(vin).map_err(|_| ProtocolError::Malformed)
    }

    pub fn decode_dtc([a, b]: [u8; 2]) -> String {
        let category = b"PCBU"[(a >> 6) as usize] as char;
        format!("{category}{}{:X}{b:02X}", (a >> 4) & 3, a & 15)
    }

    pub fn dtcs(mode: Mode, reply: &[u8], can: bool) -> Result<Vec<String>, ProtocolError> {
        if !matches!(
            mode,
            Mode::StoredDtcs | Mode::PendingDtcs | Mode::PermanentDtcs
        ) {
            return Err(ProtocolError::UnexpectedService);
        }
        let data = positive_response(mode as u8, reply)?;
        let data = if can {
            let (&count, codes) = data.split_first().ok_or(ProtocolError::Malformed)?;
            let size = usize::from(count) * 2;
            let codes = codes.get(..size).ok_or(ProtocolError::Malformed)?;
            if data[1 + size..].iter().any(|&byte| byte != 0) {
                return Err(ProtocolError::Malformed);
            }
            codes
        } else {
            data
        };
        let (codes, remainder) = data.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err(ProtocolError::Malformed);
        }
        Ok(codes
            .iter()
            .copied()
            .filter(|&code| code != [0, 0])
            .map(decode_dtc)
            .collect())
    }
}

pub mod isotp {
    use super::ProtocolError;

    #[derive(Default, Debug)]
    pub struct Reassembler {
        pending: Option<(usize, u8, Vec<u8>)>,
    }

    pub fn physical_ids_valid(tx: u32, rx: u32, can_29bit: bool) -> bool {
        let max = if can_29bit { 0x1fff_ffff } else { 0x7ff };
        let functional = if can_29bit {
            tx & 0x1fff_0000 == 0x18db_0000
        } else {
            tx == 0x7df
        };
        tx <= max && rx <= max && tx != rx && !functional
    }

    impl Reassembler {
        pub fn is_pending(&self) -> bool {
            self.pending.is_some()
        }

        pub fn push(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>, ProtocolError> {
            self.push_addressed(frame, None)
        }

        pub fn push_addressed(
            &mut self,
            frame: &[u8],
            address: Option<u8>,
        ) -> Result<Option<Vec<u8>>, ProtocolError> {
            let capacity = 8 - usize::from(address.is_some());
            let frame = match address {
                Some(address) => frame
                    .strip_prefix(&[address])
                    .ok_or(ProtocolError::Malformed)?,
                None => frame,
            };
            if !(2..=capacity).contains(&frame.len()) {
                return Err(ProtocolError::Malformed);
            }
            match frame[0] >> 4 {
                0 if self.pending.is_none() => {
                    let size = usize::from(frame[0] & 15);
                    if size == 0 {
                        return Err(ProtocolError::Malformed);
                    }
                    Ok(Some(
                        frame
                            .get(1..1 + size)
                            .ok_or(ProtocolError::Malformed)?
                            .to_vec(),
                    ))
                }
                1 if self.pending.is_none() && frame.len() == capacity => {
                    let size = (usize::from(frame[0] & 15) << 8) | usize::from(frame[1]);
                    if size < capacity {
                        return Err(ProtocolError::Malformed);
                    }
                    self.pending = Some((size, 1, frame[2..].to_vec()));
                    Ok(None)
                }
                2 => {
                    let (size, seq, mut data) =
                        self.pending.take().ok_or(ProtocolError::Malformed)?;
                    let got = frame[0] & 15;
                    if got != seq {
                        return Err(ProtocolError::WrongSequence { expected: seq, got });
                    }
                    let remaining = size - data.len();
                    if remaining > frame.len() - 1 && frame.len() != capacity {
                        return Err(ProtocolError::Malformed);
                    }
                    data.extend_from_slice(&frame[1..1 + remaining.min(frame.len() - 1)]);
                    if data.len() == size {
                        Ok(Some(data))
                    } else {
                        self.pending = Some((size, (seq + 1) & 15, data));
                        Ok(None)
                    }
                }
                _ => Err(ProtocolError::Malformed),
            }
        }
    }

    pub fn segment(payload: &[u8]) -> Result<Vec<Vec<u8>>, ProtocolError> {
        segment_addressed(payload, None)
    }

    pub fn segment_addressed(
        payload: &[u8],
        address: Option<u8>,
    ) -> Result<Vec<Vec<u8>>, ProtocolError> {
        let size = payload.len();
        if !(1..=4095).contains(&size) {
            return Err(ProtocolError::Malformed);
        }
        let prefix = address.as_slice();
        let capacity = 7 - prefix.len();
        if size <= capacity {
            return Ok(vec![[prefix, &[size as u8], payload].concat()]);
        }
        let first = [(0x10 | (size >> 8)) as u8, size as u8];
        let (start, rest) = payload.split_at(capacity - 1);
        let mut frames = vec![[prefix, &first, start].concat()];
        for (index, chunk) in rest.chunks(capacity).enumerate() {
            frames.push([prefix, &[0x20 | ((index + 1) & 15) as u8], chunk].concat());
        }
        Ok(frames)
    }
}

pub mod uds {
    use super::{positive_response, ProtocolError};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Session {
        Default = 1,
        Extended = 3,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Request {
        ReadDid(u16),
        ReadDtcs(u8),
        Session(Session),
        TesterPresent,
    }

    impl Request {
        pub fn bytes(self) -> Vec<u8> {
            match self {
                Self::ReadDid(did) => read_data_by_identifier(did).into(),
                Self::ReadDtcs(mask) => read_dtcs_by_status(mask).into(),
                Self::Session(session) => vec![0x10, session as u8],
                Self::TesterPresent => tester_present().into(),
            }
        }

        pub fn parse(self, reply: &[u8]) -> Result<Reply<'_>, ProtocolError> {
            let strip = |service, sub| {
                positive_response(service, reply)?
                    .strip_prefix(&[sub][..])
                    .ok_or(ProtocolError::UnexpectedService)
            };
            Ok(match self {
                Self::ReadDid(did) => Reply::Data(data_by_identifier(did, reply)?),
                Self::ReadDtcs(_) => {
                    let (&available, records) = strip(0x19, 2)?
                        .split_first()
                        .ok_or(ProtocolError::Malformed)?;
                    let (records, tail) = records.as_chunks::<4>();
                    if !tail.is_empty() {
                        return Err(ProtocolError::Malformed);
                    }
                    Reply::Dtcs { available, records }
                }
                Self::Session(session) => {
                    let timing = strip(0x10, session as u8)?;
                    if !matches!(timing.len(), 0 | 4) {
                        return Err(ProtocolError::Malformed);
                    }
                    Reply::Session
                }
                Self::TesterPresent => {
                    if !strip(0x3e, 0)?.is_empty() {
                        return Err(ProtocolError::Malformed);
                    }
                    Reply::TesterPresent
                }
            })
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    pub enum Reply<'a> {
        Data(&'a [u8]),
        Dtcs {
            available: u8,
            records: &'a [[u8; 4]],
        },
        Session,
        TesterPresent,
    }

    pub fn read_data_by_identifier(did: u16) -> [u8; 3] {
        let [high, low] = did.to_be_bytes();
        [0x22, high, low]
    }

    pub fn data_by_identifier(did: u16, reply: &[u8]) -> Result<&[u8], ProtocolError> {
        positive_response(0x22, reply)?
            .strip_prefix(&did.to_be_bytes())
            .ok_or(ProtocolError::UnexpectedService)
    }

    pub fn write_data_by_identifier(did: u16, data: &[u8]) -> Result<Vec<u8>, ProtocolError> {
        if !(1..=64).contains(&data.len()) {
            return Err(ProtocolError::Malformed);
        }
        let [high, low] = did.to_be_bytes();
        let mut request = vec![0x2e, high, low];
        request.extend_from_slice(data);
        Ok(request)
    }

    pub fn write_data_acknowledgement(did: u16, reply: &[u8]) -> Result<(), ProtocolError> {
        if positive_response(0x2e, reply)? == did.to_be_bytes() {
            Ok(())
        } else {
            Err(ProtocolError::UnexpectedService)
        }
    }

    pub fn read_dtcs_by_status(mask: u8) -> [u8; 3] {
        [0x19, 0x02, mask]
    }

    pub fn tester_present() -> [u8; 2] {
        [0x3e, 0x00]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_did_codec_checks_payload_size_did_and_negative_reply() {
        assert_eq!(
            uds::write_data_by_identifier(0xe301, &[2]),
            Ok(vec![0x2e, 0xe3, 1, 2])
        );
        assert_eq!(
            uds::write_data_by_identifier(0xe301, &[]),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            uds::write_data_by_identifier(0xe301, &[0; 65]),
            Err(ProtocolError::Malformed)
        );
        assert_eq!(
            uds::write_data_acknowledgement(0xe301, &[0x6e, 0xe3, 1]),
            Ok(())
        );
        for reply in [&[0x6e, 0xe3, 2][..], &[0x6e, 0xe3, 1, 0][..]] {
            assert_eq!(
                uds::write_data_acknowledgement(0xe301, reply),
                Err(ProtocolError::UnexpectedService)
            );
        }
        assert_eq!(
            uds::write_data_acknowledgement(0xe301, &[0x7f, 0x2e, 0x78]),
            Err(ProtocolError::NegativeResponse {
                service: 0x2e,
                code: 0x78
            })
        );
    }

    #[test]
    fn obd_formats_and_parses_can_and_legacy() {
        assert_eq!(obd::freeze_frame(0x0c, 1), [2, 0x0c, 1]);
        assert_eq!(
            obd::pid_response(&[2, 0x0c, 1], &[0x42, 0x0c, 1, 0, 4]),
            Ok(&[0, 4][..])
        );
        assert_eq!(
            obd::dtcs(Mode::StoredDtcs, &[0x43, 2, 1, 0x71, 0xc1, 0x23], true).unwrap(),
            ["P0171", "U0123"]
        );
        assert_eq!(
            obd::dtcs(Mode::StoredDtcs, &[0x43, 0x42, 0x12, 0, 0], false).unwrap(),
            ["C0212"]
        );
        assert!(obd::dtcs(Mode::PendingDtcs, &[0x47, 2, 0, 1], true).is_err());
        assert_eq!(obd::decode_dtc([0xa2, 0]), "B2200");
        assert_eq!(
            obd::can_vin(b"\x49\x02\x01JTJHY7AX0D4100001"),
            Ok("JTJHY7AX0D4100001")
        );
    }

    #[test]
    fn extended_isotp_has_six_byte_single_frames_and_checks_every_address() {
        let request = [0x22, 0xf1, 0xa1];
        assert_eq!(
            isotp::segment_addressed(&request, Some(7)).unwrap(),
            [vec![7, 3, 0x22, 0xf1, 0xa1]]
        );
        let single = isotp::segment_addressed(&[1, 2, 3, 4, 5, 6], Some(0xf1)).unwrap();
        assert_eq!(single, [vec![0xf1, 6, 1, 2, 3, 4, 5, 6]]);
        let payload = [0x62, 0xf1, 0xa1, 1, 2, 3, 4];
        let frames = isotp::segment_addressed(&payload, Some(0xf1)).unwrap();
        assert_eq!(
            frames,
            [
                vec![0xf1, 0x10, 7, 0x62, 0xf1, 0xa1, 1, 2],
                vec![0xf1, 0x21, 3, 4]
            ]
        );
        let mut state = isotp::Reassembler::default();
        assert_eq!(
            state.push_addressed(&single[0], Some(0xf1)).unwrap(),
            Some(vec![1, 2, 3, 4, 5, 6])
        );
        assert_eq!(state.push_addressed(&frames[0], Some(0xf1)).unwrap(), None);
        assert!(state
            .push_addressed(&[0xf2, 0x21, 3, 4], Some(0xf1))
            .is_err());
        assert_eq!(
            state.push_addressed(&frames[1], Some(0xf1)).unwrap(),
            Some(payload.to_vec())
        );
    }

    #[test]
    fn golden_isotp_and_sequence_wrap() {
        let mut rx = isotp::Reassembler::default();
        assert_eq!(
            rx.push(&[0x10, 0x14, 0x49, 2, 1, b'J', b'T', b'J']),
            Ok(None)
        );
        assert_eq!(rx.push(b"\x21HY7AX0D"), Ok(None));
        assert_eq!(
            rx.push(b"\x224100001").unwrap().unwrap(),
            b"\x49\x02\x01JTJHY7AX0D4100001"
        );
        let payload: Vec<_> = (0..200).collect();
        let rebuilt: Vec<_> = isotp::segment(&payload)
            .unwrap()
            .iter()
            .filter_map(|frame| rx.push(frame).unwrap())
            .flatten()
            .collect();
        assert_eq!(rebuilt, payload);
        rx.push(&[0x10, 0x14, 0x49, 2, 1, 1, 2, 3]).unwrap();
        assert_eq!(
            rx.push(&[0x22, 0]),
            Err(ProtocolError::WrongSequence {
                expected: 1,
                got: 2
            })
        );
    }

    #[test]
    fn uds_checks_did_and_negative_replies() {
        assert_eq!(uds::read_data_by_identifier(0xf190), [0x22, 0xf1, 0x90]);
        assert_eq!(
            uds::data_by_identifier(0xf190, &[0x62, 0xf1, 0x90, 1]),
            Ok(&[1][..])
        );
        assert!(uds::data_by_identifier(0xf190, &[0x62, 0xf1, 0x91, 1]).is_err());
        assert_eq!(
            uds::data_by_identifier(0xf190, &[0x7f, 0x22, 0x78]),
            Err(ProtocolError::NegativeResponse {
                service: 0x22,
                code: 0x78
            })
        );
    }

    #[test]
    fn uds_session_and_dtc_replies_are_typed() {
        use uds::{Reply, Request, Session};
        assert_eq!(Request::Session(Session::Extended).bytes(), [0x10, 3]);
        assert_eq!(
            Request::Session(Session::Default).parse(&[0x50, 1, 0, 50, 1, 244]),
            Ok(Reply::Session)
        );
        assert!(Request::Session(Session::Default)
            .parse(&[0x50, 2])
            .is_err());
        assert_eq!(
            Request::TesterPresent.parse(&[0x7e, 0]),
            Ok(Reply::TesterPresent)
        );
        assert_eq!(
            Request::ReadDtcs(0xff).parse(&[0x59, 2, 0x8f, 1, 2, 3, 4]),
            Ok(Reply::Dtcs {
                available: 0x8f,
                records: &[[1, 2, 3, 4]]
            })
        );
        assert!(Request::ReadDtcs(0xff).parse(&[0x59, 2, 0xff, 1]).is_err());
    }
}
