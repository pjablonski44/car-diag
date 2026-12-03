use cd_adapter::{Adapter, CanBus};
use cd_diag::oem::{load_overlay, read_target};
use cd_transport::MemoryTransport;
use std::time::Duration;

const OVERLAY: &str = "hyundai-ioniq-5-2022";
const ECU: &str = "bms";

const PACK_CAPTURE: &[u8] = b"7EC103E620101EFFBE7\r\
7EC21EF1A0000000000\r\
7EC220028182F222021\r\
7EC23212121200047AC\r\
7EC24ADAB0800008D00\r\
7EC2505C8D20005A2A8\r\
7EC26000409370003C6\r\
7EC27E80247423D0002\r\
7EC286BFF4DFF4D05F0\r>";

const DISPLAY_CAPTURE: &[u8] = b"7EC102E620105FFFB74\r\
7EC210C012C01012C14\r\
7EC221414141414154C\r\
7EC232C4A3100005000\r\
7EC240003E84823D600\r\
7EC2549000000000000\r\
7EC260014140000AAAA\r>";

#[test]
fn ioniq5_bms_decodes_pinned_2022_multiframe_replies() {
    let overlay = load_overlay(OVERLAY, true).unwrap();
    let mut vehicle = cd_sim::Vehicle::default();
    let transport = MemoryTransport::new(move |command: &[u8]| match command {
        b"220101" => Ok(PACK_CAPTURE.to_vec()),
        b"220105" => Ok(DISPLAY_CAPTURE.to_vec()),
        _ => vehicle.respond(command),
    });
    let mut adapter = Adapter::new(transport, Duration::from_millis(250));
    adapter.initialize().unwrap();

    for (did, expected) in [
        (
            0x0101,
            &[
                ("BMS state of charge", 13.0, "%"),
                ("Battery DC voltage", 619.1, "V"),
                ("Maximum cell voltage", 3.44, "V"),
                ("Minimum cell voltage", 3.42, "V"),
            ][..],
        ),
        (0x0105, &[("Displayed state of charge", 36.5, "%")][..]),
    ] {
        let (target, definition) = read_target(&overlay, ECU, did, true).unwrap();
        assert_eq!(target.bus, CanBus::HsCan);
        assert_eq!((target.request_id, target.response_id), (0x7e4, 0x7ec));
        let data = adapter.uds(target).unwrap().read_did(did).unwrap();
        assert_eq!(definition.fields.len(), expected.len());
        for (field, &(label, value, unit)) in definition.fields.iter().zip(expected) {
            let reading = field.decode(&data).unwrap();
            assert_eq!((reading.label, reading.unit), (label, unit));
            assert!((reading.value - value).abs() < 1e-9, "{reading:?}");
            assert!(field.decode(&[]).is_none());
        }
    }
}

#[test]
fn ioniq5_overlay_rejects_live_use_at_lookup_and_target_selection() {
    let error = load_overlay(OVERLAY, false).unwrap_err();
    assert!(error
        .to_string()
        .contains("unverified simulator-only overlay"));
    let overlay = load_overlay(OVERLAY, true).unwrap();
    assert!(overlay.coding.is_empty());
    for did in [0x0101, 0x0105] {
        assert!(read_target(&overlay, ECU, did, false).is_err());
    }
}
