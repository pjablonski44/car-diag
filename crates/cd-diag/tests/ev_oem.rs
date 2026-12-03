use cd_adapter::{Adapter, CanBus};
use cd_diag::oem::{load_overlay, read_target};
use cd_transport::MemoryTransport;
use std::time::Duration;

#[test]
fn addressed_overlay_reads_simulated_dids_and_switches_back_to_standard_framing() {
    let overlay = cd_db::overlay::Overlay::parse(include_str!("addressing-overlay.json")).unwrap();
    let mut adapter = Adapter::new(
        cd_sim::Vehicle::default().transport(),
        Duration::from_millis(250),
    );
    adapter.initialize().unwrap();
    for (ecu, did) in [("can29", 0xf1a0), ("isotp", 0xf1a1), ("combined", 0xf1a2)] {
        assert!(read_target(&overlay, ecu, did, false).is_err());
        let (target, _) = read_target(&overlay, ecu, did, true).unwrap();
        assert_eq!(
            adapter.uds(target).unwrap().read_did(did).unwrap(),
            [1, 2, 3, 4]
        );
    }
    let (target, _) = read_target(&overlay, "can29", 0xf1a0, true).unwrap();
    assert_eq!(
        adapter.uds(target).unwrap().read_did(0xf1a0).unwrap(),
        [1, 2, 3, 4]
    );
    let v60 = cd_db::overlay::Overlay::load_bundled("volvo-v60-2015").unwrap();
    let (target, _) = read_target(&v60, "cem", 0x4029, true).unwrap();
    assert_eq!(
        adapter.uds(target).unwrap().read_did(0x4029).unwrap(),
        [0x3c]
    );
}
const IONIQ5: &str = "hyundai-ioniq-5-2022";
const BOLT: &str = "chevrolet-bolt-ev-2017";
const MACH_E: &str = "ford-mustang-mach-e-2021";
const EV6: &str = "kia-ev6-2022";
const EQB: &str = "mercedes-benz-eqb-2024";
const LEAF: &str = "nissan-leaf-2022";
const ZOE: &str = "renault-zoe-2017";
const CORSA: &str = "opel-corsa-e-2020";
const OUTBACK: &str = "subaru-outback-2013";
const CX5: &str = "mazda-cx5-2022";
const WRANGLER: &str = "jeep-wrangler-2020";
const SIERRA: &str = "gmc-sierra-1500-2022";
const RAM: &str = "ram-1500-2022";
const Q4: &str = "audi-q4-e-tron-2024";
const ENYAQ: &str = "skoda-enyaq-2021";
const BORN: &str = "cupra-born-2022";
const LEON: &str = "seat-leon-2018";
const DUSTER: &str = "dacia-duster-2018";
const PEUGEOT_208: &str = "peugeot-208-2021";
const ENCORE: &str = "buick-encore-2021";
const V60: &str = "volvo-v60-2015";
const CR_V_HYBRID: &str = "honda-cr-v-hybrid-2024";
const FIAT_500E: &str = "fiat-500e-2022";
const BMW_I3: &str = "bmw-i3-2021";
const COROLLA_CROSS: &str = "toyota-corolla-cross-2025-hybrid-captures";
const ID4: &str = "volkswagen-id4-2023";
const LEXUS_NX: &str = "lexus-nx-2024";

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
    for (did, response, expected) in [
        (
            0x0101,
            PACK_CAPTURE,
            &[
                ("BMS state of charge", 13.0, "%"),
                ("Battery DC voltage", 619.1, "V"),
                ("Maximum cell voltage", 3.44, "V"),
                ("Minimum cell voltage", 3.42, "V"),
            ][..],
        ),
        (
            0x0105,
            DISPLAY_CAPTURE,
            &[("Displayed state of charge", 36.5, "%")][..],
        ),
    ] {
        assert_capture(IONIQ5, "bms", (0x7e4, 0x7ec), did, response, expected);
    }
}

#[test]
fn bolt_hpcm2_decodes_pinned_2017_replies() {
    for (did, response, label, value) in [
        (
            0x43af,
            &b"7EC056243AF2510\r>"[..],
            "Raw pack state of charge",
            14.47776,
        ),
        (
            0x43af,
            &b"7EC056243AFF710\r>"[..],
            "Raw pack state of charge",
            96.51026,
        ),
        (
            0x8334,
            &b"7EC046283340C\r>"[..],
            "Displayed state of charge",
            4.70588,
        ),
        (
            0x8334,
            &b"7EC04628334FF\r>"[..],
            "Displayed state of charge",
            100.0,
        ),
    ] {
        assert_capture(
            BOLT,
            "hpcm2",
            (0x7e4, 0x7ec),
            did,
            response,
            &[(label, value, "%")],
        );
    }
}

#[test]
fn mach_e_becm_decodes_pinned_2021_replies() {
    for (did, response, label, value) in [
        (
            0x4801,
            &b"7EC056248010C7D\r>"[..],
            "Pack state of charge",
            6.394,
        ),
        (
            0x4801,
            &b"7EC05624801A22E\r>"[..],
            "Pack state of charge",
            83.036,
        ),
        (
            0x4845,
            &b"7EC0462484511\r>"[..],
            "Displayed state of charge",
            8.5,
        ),
        (
            0x4845,
            &b"7EC04624845C8\r>"[..],
            "Displayed state of charge",
            100.0,
        ),
    ] {
        assert_capture(
            MACH_E,
            "becm",
            (0x7e4, 0x7ec),
            did,
            response,
            &[(label, value, "%")],
        );
    }
}

#[test]
fn ev6_bms_decodes_pinned_2022_multiframe_replies() {
    let pack = b"7EC103E620101EFFBE7\r\
7EC21EF792040047F00\r\
7EC22FB8A1DA3131010\r\
7EC23121113110034C6\r\
7EC24AFC44200008300\r\
7EC2501F1D00001EB04\r\
7EC260001751C000167\r\
7EC27FB0161A9B90002\r\
7EC28F8000000000BB8\r>";
    let compressor = b"7EC102662010617F811\r\
7EC2100040003000000\r\
7EC2200005E7C000000\r\
7EC230000000400EA00\r\
7EC2400000000000000\r\
7EC2500000000AAAAAA\r>";
    assert_capture(
        EV6,
        "bms",
        (0x7e4, 0x7ec),
        0x0101,
        pack,
        &[("Battery DC voltage", 758.7, "V")],
    );
    assert_capture(
        EV6,
        "bms",
        (0x7e4, 0x7ec),
        0x0106,
        compressor,
        &[("A/C compressor speed", 1880.0, "rpm")],
    );
}

#[test]
fn eqb_decodes_pinned_2024_battery_replies() {
    for (did, response, label, value, unit) in [
        (
            0x6050,
            &b"7ED056260501B83\r>"[..],
            "Pack state of charge",
            70.43,
            "%",
        ),
        (
            0x6050,
            &b"7ED0562605022AC\r>"[..],
            "Pack state of charge",
            88.76,
            "%",
        ),
        (
            0x6075,
            &b"7ED056260753564\r>"[..],
            "Battery DC voltage",
            341.7,
            "V",
        ),
        (
            0x6075,
            &b"7ED056260753800\r>"[..],
            "Battery DC voltage",
            358.4,
            "V",
        ),
    ] {
        assert_capture(
            EQB,
            "hv-battery",
            (0x7e5, 0x7ed),
            did,
            response,
            &[(label, value, unit)],
        );
    }
}

#[test]
fn leaf_decodes_pinned_2022_meter_replies() {
    for (response, expected) in [
        (&b"76306620E01007FBB\r>"[..], 32699.0),
        (&b"76306620E0100A407\r>"[..], 41991.0),
    ] {
        assert_capture(
            LEAF,
            "meter",
            (0x743, 0x763),
            0x0e01,
            response,
            &[("Odometer", expected, "km")],
        );
    }
    for (response, expected) in [
        (
            &b"7631016620E2D04240B\r\
763210D643900000000\r\
76322000000004C0000\r\
763230000FFFFFFFFFF\r>"[..],
            76.0,
        ),
        (
            &b"7631016620E2D0C2412\r\
763210D64640E000000\r\
7632200000000640000\r\
763230000FFFFFFFFFF\r>"[..],
            100.0,
        ),
    ] {
        assert_capture(
            LEAF,
            "meter",
            (0x743, 0x763),
            0x0e2d,
            response,
            &[("Displayed state of charge", expected, "%")],
        );
    }
}

#[test]
fn zoe_decodes_pinned_2017_power_electronics_replies() {
    let voltage = "High-voltage battery voltage";
    let current = "High-voltage battery current";
    for (did, response, label, value, unit) in [
        (0x3203, &b"7EC0562320302A2\r>"[..], voltage, 337.0, "V"),
        (0x3203, &b"7EC056232030301\r>"[..], voltage, 384.5, "V"),
        (0x3204, &b"7EC056232047DEA\r>"[..], current, -133.5, "A"),
        (0x3204, &b"7EC056232047FFF\r>"[..], current, -0.25, "A"),
        (0x3204, &b"7EC056232048000\r>"[..], current, 0.0, "A"),
    ] {
        assert_capture(
            ZOE,
            "power-electronics",
            (0x7e4, 0x7ec),
            did,
            response,
            &[(label, value, unit)],
        );
    }
}

#[test]
fn corsa_e_decodes_pinned_2020_battery_replies() {
    let charge = "Calibrated state of charge";
    let voltage = "High-voltage battery voltage";
    for (did, response, label, value, unit) in [
        (0xd410, &b"6940562D41028D0\r>"[..], charge, 20.40625, "%"),
        (0xd410, &b"6940562D4102902\r>"[..], charge, 20.50391, "%"),
        (0xd815, &b"6940562D8151774\r>"[..], voltage, 375.25, "V"),
        (0xd815, &b"6940562D81517A1\r>"[..], voltage, 378.0625, "V"),
    ] {
        assert_capture(
            CORSA,
            "hv-battery",
            (0x6b4, 0x694),
            did,
            response,
            &[(label, value, unit)],
        );
    }
}

#[test]
fn outback_decodes_pinned_2013_engine_replies() {
    let coolant = "Coolant temperature";
    let oil = "Engine oil temperature";
    for (did, response, label, value) in [
        (0x0005, &b"7E8046200052C\r>"[..], coolant, 4.0),
        (0x0005, &b"7E80462000580\r>"[..], coolant, 88.0),
        (0x10e7, &b"7E8 04 62 10 E7 65 \r>"[..], oil, 61.0),
        (0x10e7, &b"7E8046210E78A\r>"[..], oil, 98.0),
    ] {
        assert_capture(
            OUTBACK,
            "engine",
            (0x7e0, 0x7e8),
            did,
            response,
            &[(label, value, "°C")],
        );
    }
}

#[test]
fn cx5_decodes_pinned_2022_throttle_sensor_replies() {
    let sensor1 = "Throttle position sensor 1 voltage";
    let sensor2 = "Throttle position sensor 2 voltage";
    for (did, response, label, value) in [
        (0x0917, &b"7E8056209170201\r>"[..], sensor1, 0.513),
        (0x0917, &b"7E80562091707E7\r>"[..], sensor1, 2.023),
        (0x0918, &b"7E8056209180DE3\r>"[..], sensor2, 3.555),
        (0x0918, &b"7E8056209181205\r>"[..], sensor2, 4.613),
    ] {
        assert_capture(
            CX5,
            "engine",
            (0x7e0, 0x7e8),
            did,
            response,
            &[(label, value, "V")],
        );
    }
}

#[test]
fn wrangler_decodes_pinned_2020_engine_replies() {
    let temperature = "Modeled catalyst temperature";
    let speed = "Charge-air coolant pump speed";
    for (did, response, label, value, unit) in [
        (0x012b, &b"7E80562012B01DF\r>"[..], temperature, 479.0, "°C"),
        (0x012b, &b"7E80562012B01E0\r>"[..], temperature, 480.0, "°C"),
        (0x15d4, &b"7E8056215D40510\r>"[..], speed, 1296.0, "rpm"),
        (0x15d4, &b"7E8056215D416B0\r>"[..], speed, 5808.0, "rpm"),
    ] {
        assert_capture(
            WRANGLER,
            "engine",
            (0x7e0, 0x7e8),
            did,
            response,
            &[(label, value, unit)],
        );
    }
}

#[test]
fn sierra_decodes_pinned_2022_tire_pressure_replies() {
    for (did, response, label, value) in [
        (
            0x5005,
            &b"641056250050D3C\r>"[..],
            "Front left tire pressure",
            211.75,
        ),
        (
            0x5006,
            &b"641056250060D68\r>"[..],
            "Front right tire pressure",
            214.5,
        ),
        (
            0x5007,
            &b"641056250070DC0\r>"[..],
            "Rear right tire pressure",
            220.0,
        ),
        (
            0x5008,
            &b"641056250080D94\r>"[..],
            "Rear left tire pressure",
            217.25,
        ),
    ] {
        assert_capture(
            SIERRA,
            "bcm",
            (0x241, 0x641),
            did,
            response,
            &[(label, value, "kPa")],
        );
    }
}

#[test]
fn ram_decodes_pinned_2022_engine_replies() {
    for (response, expected) in [
        (&b"7E80462069E00\r>"[..], 0.0),
        (&b"7E80462069E71\r>"[..], 452.0),
    ] {
        assert_capture(
            RAM,
            "engine",
            (0x7e0, 0x7e8),
            0x069e,
            response,
            &[("Variable valve timing oil pressure", expected, "kPa")],
        );
    }
    for (response, expected) in [
        (&b"7E8056214B1004D\r>"[..], 13.0),
        (&b"7E8056214B10060\r>"[..], 32.0),
    ] {
        assert_capture(
            RAM,
            "engine",
            (0x7e0, 0x7e8),
            0x14b1,
            response,
            &[("Filtered throttle inlet air temperature", expected, "°C")],
        );
    }
}

#[test]
fn q4_decodes_pinned_2024_climate_replies() {
    for (response, expected) in [
        (&b"7B00462260309\r>"[..], 900.0),
        (&b"7B0046226030D\r>"[..], 1300.0),
    ] {
        assert_capture(
            Q4,
            "climate",
            (0x746, 0x7b0),
            0x2603,
            response,
            &[("A/C compressor speed", expected, "rpm")],
        );
    }
    for (response, expected) in [
        (&b"7B00462260A83\r>"[..], 15.5),
        (&b"7B00462260A87\r>"[..], 17.5),
    ] {
        assert_capture(
            Q4,
            "climate",
            (0x746, 0x7b0),
            0x260a,
            response,
            &[("Outside temperature from cabin sensor", expected, "°C")],
        );
    }
}

#[test]
fn enyaq_decodes_pinned_2021_deflector_temperature_replies() {
    for (response, expected) in [
        (&b"7B00462260C86\r>"[..], 44.622),
        (&b"7B00462260C92\r>"[..], 48.618),
    ] {
        assert_capture(
            ENYAQ,
            "climate",
            (0x746, 0x7b0),
            0x260c,
            response,
            &[("Front left deflector temperature", expected, "°C")],
        );
    }
    for (response, expected) in [
        (&b"7B00462260D82\r>"[..], 43.29),
        (&b"7B00462260D84\r>"[..], 43.956),
    ] {
        assert_capture(
            ENYAQ,
            "climate",
            (0x746, 0x7b0),
            0x260d,
            response,
            &[("Front right deflector temperature", expected, "°C")],
        );
    }
}

#[test]
fn born_decodes_pinned_2022_climate_replies() {
    for (response, duty) in [
        (&b"7B00462260700\r>"[..], 0.0),
        (&b"7B004622607BC\r>"[..], 75.2),
    ] {
        assert_capture(
            BORN,
            "climate",
            (0x746, 0x7b0),
            0x2607,
            response,
            &[("Radiator fan commanded duty", duty, "%")],
        );
    }
    for (response, temperature, humidity) in [
        (
            &b"7B010086227C467DE91\r7B021887AAAAAAAAAAA\r>"[..],
            20.528,
            61.0,
        ),
        (
            &b"7B010086227C4681F01\r7B0218C74AAAAAAAAAA\r>"[..],
            21.104,
            58.0,
        ),
    ] {
        assert_capture(
            BORN,
            "climate",
            (0x746, 0x7b0),
            0x27c4,
            response,
            &[
                ("Windshield temperature", temperature, "°C"),
                ("Interior humidity", humidity, "%"),
            ],
        );
    }
}

#[test]
fn leon_decodes_pinned_2018_pedal_sensor_replies() {
    for (response, expected) in [
        (&b"7E80562102A0E98\r>"[..], 747.2),
        (&b"7E80562102A0E9E\r>"[..], 748.4),
    ] {
        assert_capture(
            LEON,
            "engine",
            (0x7e0, 0x7e8),
            0x102a,
            response,
            &[("Accelerator pedal sensor 1 voltage", expected, "mV")],
        );
    }
    for (response, expected) in [
        (&b"7E80562102B0727\r>"[..], 366.2),
        (&b"7E80562102B072D\r>"[..], 367.4),
    ] {
        assert_capture(
            LEON,
            "engine",
            (0x7e0, 0x7e8),
            0x102b,
            response,
            &[("Accelerator pedal sensor 2 voltage", expected, "mV")],
        );
    }
}

#[test]
fn duster_decodes_pinned_2018_engine_replies() {
    for (response, expected) in [
        (&b"7E80562200504CD\r>"[..], 12.29),
        (&b"7E80562200504D7\r>"[..], 12.39),
    ] {
        assert_capture(
            DUSTER,
            "engine",
            (0x7e0, 0x7e8),
            0x2005,
            response,
            &[("ECU supply voltage", expected, "V")],
        );
    }
    for (response, expected) in [
        (&b"7E8056220070E28\r>"[..], 89.4),
        (&b"7E8056220070E37\r>"[..], 90.9),
    ] {
        assert_capture(
            DUSTER,
            "engine",
            (0x7e0, 0x7e8),
            0x2007,
            response,
            &[("Estimated engine oil temperature", expected, "°C")],
        );
    }
}

#[test]
fn peugeot_208_decodes_pinned_2021_engine_replies() {
    for (response, expected) in [
        (&b"6880562D4210D42\r>"[..], 3.394),
        (&b"6880562D4212BF6\r>"[..], 11.254),
    ] {
        assert_capture(
            PEUGEOT_208,
            "engine",
            (0x6a8, 0x688),
            0xd421,
            response,
            &[("A/C pressure", expected, "bar")],
        );
    }
    for (response, expected) in [
        (&b"6880562D78A0694\r>"[..], 13.15625),
        (&b"6880562D78A06F9\r>"[..], 13.94531),
    ] {
        assert_capture(
            PEUGEOT_208,
            "engine",
            (0x6a8, 0x688),
            0xd78a,
            response,
            &[("Service battery voltage", expected, "V")],
        );
    }
}

#[test]
fn encore_decodes_pinned_2021_engine_replies() {
    for (response, expected) in [
        (&b"7E80462114100\r>"[..], 0.0),
        (&b"7E8046211418B\r>"[..], 13.9),
    ] {
        assert_capture(
            ENCORE,
            "engine",
            (0x7e0, 0x7e8),
            0x1141,
            response,
            &[("Ignition 1 voltage", expected, "V")],
        );
    }
    for (response, expected) in [
        (&b"7E8046211545C\r>"[..], 52.0),
        (&b"7E80462115492\r>"[..], 106.0),
    ] {
        assert_capture(
            ENCORE,
            "engine",
            (0x7e0, 0x7e8),
            0x1154,
            response,
            &[("Calculated engine oil temperature", expected, "°C")],
        );
    }
}

#[test]
fn v60_decodes_pinned_2015_cem_battery_replies() {
    for (response, expected) in [
        (&b"72E046240292F\r>"[..], 7.0),
        (&b"72E0462402930\r>"[..], 8.0),
    ] {
        assert_capture(
            V60,
            "cem",
            (0x726, 0x72e),
            0x4029,
            response,
            &[("Battery temperature", expected, "°C")],
        );
    }
    for (response, expected) in [
        (&b"72E0462402A80\r>"[..], 12.4),
        (&b"72E0462402AB4\r>"[..], 15.0),
    ] {
        assert_capture(
            V60,
            "cem",
            (0x726, 0x72e),
            0x402a,
            response,
            &[("Battery voltage", expected, "V")],
        );
    }
}

#[test]
fn cr_v_hybrid_decodes_pinned_2024_29_bit_engine_replies() {
    let addresses = (0x18da_10f1, 0x18da_f110);
    let overlay = load_overlay(CR_V_HYBRID, true).unwrap();
    let (target, _) = read_target(&overlay, "engine", 0x2611, true).unwrap();
    assert!(target.addressing.can_29bit);
    assert_eq!(target.addressing.extended_address, None);

    for (response, expected) in [
        (
            &b"18DAF1101039622611FFF000\r18DAF11021000C007FEF7C0A\r\
               18DAF11022807E79D5020300\r18DAF1102358000000000000\r\
               18DAF1102400000000000000\r18DAF1102500000000000000\r\
               18DAF1102600000000030300\r18DAF1102700000000000000\r18DAF1102800005555555555\r>"[..],
            14.24533,
        ),
        (
            &b"18DAF1101039622611FFF000\r18DAF11021000C007FF07C71\r\
               18DAF11022877A79CC020400\r18DAF110234E000000000000\r\
               18DAF1102400000000000000\r18DAF1102500000000000000\r\
               18DAF1102600000000030300\r18DAF1102700000000000000\r18DAF1102800005555555555\r>"[..],
            14.29154,
        ),
    ] {
        assert_capture(
            CR_V_HYBRID,
            "engine",
            addresses,
            0x2611,
            response,
            &[("Air/gas ratio", expected, "ratio")],
        );
    }
    for (response, seconds) in [
        (
            &b"18DAF1101039622660801F9F\r18DAF11021F3FFF000000000\r\
               18DAF1102200000000000000\r18DAF1102300006882390000\r\
               18DAF1102400040040408200\r18DAF1102501022D00000000\r\
               18DAF1102600000010270067\r18DAF11027E2059601C40000\r18DAF1102800005555555555\r>"[..],
            1430.0,
        ),
        (
            &b"18DAF1101039622660801F9F\r18DAF11021F3FFF000000000\r\
               18DAF1102200000000000000\r18DAF1102300006882390000\r\
               18DAF1102400040040408200\r18DAF1102501022D00000000\r\
               18DAF1102600000074280067\r18DAF11027E2051D01BF0000\r18DAF1102800005555555555\r>"[..],
            1309.0,
        ),
    ] {
        assert_capture(
            CR_V_HYBRID,
            "engine",
            addresses,
            0x2660,
            response,
            &[
                ("Odometer", 26594.0, "km"),
                ("Time since engine start", seconds, "s"),
            ],
        );
    }
}

#[test]
fn fiat_500e_decodes_pinned_2022_29_bit_bcm_replies() {
    let overlay = load_overlay(FIAT_500E, true).unwrap();
    let (target, _) = read_target(&overlay, "bcm", 0x1004, true).unwrap();
    assert!(target.addressing.can_29bit);
    assert_eq!(target.addressing.extended_address, None);

    for (response, volts) in [
        (&b"18DAF140046210047D\r>"[..], 12.5),
        (&b"18DAF1400462100489\r>"[..], 13.7),
        (&b"18DAF140046210048D\r>"[..], 14.1),
        (&b"18DAF140046210048E\r>"[..], 14.2),
        (&b"18DAF140046210048F\r>"[..], 14.3),
    ] {
        assert_capture(
            FIAT_500E,
            "bcm",
            (0x18da_40f1, 0x18da_f140),
            0x1004,
            response,
            &[("Low-voltage battery voltage", volts, "V")],
        );
    }
}

#[test]
fn i3_decodes_pinned_2021_extended_address_battery_replies() {
    let addresses = (0x6f1, 0x607);
    let overlay = load_overlay(BMW_I3, true).unwrap();
    let (target, _) = read_target(&overlay, "battery", 0xdd68, true).unwrap();
    assert!(!target.addressing.can_29bit);
    assert_eq!(target.addressing.extended_address, Some([0x07, 0xf1]));

    for (response, volts) in [
        (&b"607F10562DD6880E1\r>"[..], 329.93),
        (&b"607F10562DD689D24\r>"[..], 402.28),
    ] {
        assert_capture(
            BMW_I3,
            "battery",
            addresses,
            0xdd68,
            response,
            &[("High-voltage battery voltage", volts, "V")],
        );
    }
    for (response, soc, max, min) in [
        (
            &b"607F1100962DDBC00EE\r607F12103A20069FFFF\r>"[..],
            23.8,
            93.0,
            10.5,
        ),
        (
            &b"607F1100962DDBC011B\r607F1210385006EFFFF\r>"[..],
            28.3,
            90.1,
            11.0,
        ),
    ] {
        assert_capture(
            BMW_I3,
            "battery",
            addresses,
            0xddbc,
            response,
            &[
                ("High-voltage battery state of charge", soc, "%"),
                ("Reported maximum state of charge", max, "%"),
                ("Reported minimum state of charge", min, "%"),
            ],
        );
    }
}

#[test]
fn corolla_cross_decodes_pinned_2025_hybrid_temperature_replies() {
    let addresses = (0x7d2, 0x7da);
    for (response, temperature) in [
        (&b"7DA06621040A9F05B\r>"[..], 51.0),
        (&b"7DA06621040B40053\r>"[..], 43.0),
        (&b"7DA06621040C66042\r>"[..], 26.0),
    ] {
        assert_capture(
            COROLLA_CROSS,
            "hybrid",
            addresses,
            0x1040,
            response,
            &[("Transaxle oil temperature", temperature, "°C")],
        );
    }
    for (response, temperature) in [
        (&b"7DA046210B247\r>"[..], 31.0),
        (&b"7DA046210B257\r>"[..], 47.0),
    ] {
        assert_capture(
            COROLLA_CROSS,
            "hybrid",
            addresses,
            0x10b2,
            response,
            &[("Inverter coolant temperature", temperature, "°C")],
        );
    }
}

#[test]
fn id4_decodes_pinned_2023_climate_replies() {
    let addresses = (0x746, 0x7b0);
    for (response, speed) in [
        (&b"7B00462260300\r>"[..], 0.0),
        (&b"7B00462260360\r>"[..], 9600.0),
    ] {
        assert_capture(
            ID4,
            "climate",
            addresses,
            0x2603,
            response,
            &[("A/C compressor speed", speed, "rpm")],
        );
    }
    for (response, temperature) in [
        (&b"7B00462260A64\r>"[..], 0.0),
        (&b"7B00462260A98\r>"[..], 26.0),
    ] {
        assert_capture(
            ID4,
            "climate",
            addresses,
            0x260a,
            response,
            &[("Outside temperature from cabin sensor", temperature, "°C")],
        );
    }
}

#[test]
fn lexus_nx_decodes_pinned_2024_hybrid_temperature_replies() {
    let addresses = (0x7d2, 0x7da);
    for (response, temperature) in [
        (&b"7DA066210408E3072\r>"[..], 74.0),
        (&b"7DA066210408EF072\r>"[..], 74.0),
        (&b"7DA066210408F0071\r>"[..], 73.0),
        (&b"7DA06621040DA102E\r>"[..], 6.0),
    ] {
        assert_capture(
            LEXUS_NX,
            "hybrid",
            addresses,
            0x1040,
            response,
            &[("Transaxle oil temperature", temperature, "°C")],
        );
    }
    for (response, temperature) in [
        (&b"7DA046210B228\r>"[..], 0.0),
        (&b"7DA046210B254\r>"[..], 44.0),
    ] {
        assert_capture(
            LEXUS_NX,
            "hybrid",
            addresses,
            0x10b2,
            response,
            &[("Inverter coolant temperature", temperature, "°C")],
        );
    }
}

fn assert_capture(
    selector: &str,
    ecu: &str,
    addresses: (u32, u32),
    did: u16,
    response: &'static [u8],
    expected: &[(&str, f64, &str)],
) {
    let overlay = load_overlay(selector, true).unwrap();
    let mut vehicle = cd_sim::Vehicle::default();
    let request = format!("22{did:04X}");
    let transport = MemoryTransport::new(move |command: &[u8]| {
        if command == request.as_bytes() {
            Ok(response.to_vec())
        } else {
            vehicle.respond(command)
        }
    });
    let mut adapter = Adapter::new(transport, Duration::from_millis(250));
    adapter.initialize().unwrap();
    let (target, definition) = read_target(&overlay, ecu, did, true).unwrap();
    assert_eq!(target.bus, CanBus::HsCan);
    assert_eq!((target.request_id, target.response_id), addresses);
    let data = adapter.uds(target).unwrap().read_did(did).unwrap();
    assert_eq!(definition.fields.len(), expected.len());
    for (field, &(label, value, unit)) in definition.fields.iter().zip(expected) {
        let reading = field.decode(&data).unwrap();
        assert_eq!((reading.label, reading.unit), (label, unit));
        assert!((reading.value - value).abs() < 5e-6, "{reading:?}");
        assert!(field.decode(&[]).is_none());
    }
}

#[test]
fn capture_backed_overlays_reject_live_use_at_lookup_and_target_selection() {
    for selector in [
        IONIQ5,
        BOLT,
        MACH_E,
        EV6,
        EQB,
        LEAF,
        ZOE,
        CORSA,
        OUTBACK,
        CX5,
        WRANGLER,
        SIERRA,
        RAM,
        Q4,
        ENYAQ,
        BORN,
        LEON,
        DUSTER,
        PEUGEOT_208,
        ENCORE,
        V60,
        CR_V_HYBRID,
        FIAT_500E,
        BMW_I3,
        COROLLA_CROSS,
        ID4,
        LEXUS_NX,
    ] {
        let error = load_overlay(selector, false).unwrap_err();
        assert!(error
            .to_string()
            .contains("unverified simulator-only overlay"));
        let overlay = load_overlay(selector, true).unwrap();
        assert!(overlay.coding.is_empty());
        for ecu in &overlay.ecus {
            for did in &ecu.dids {
                assert!(read_target(&overlay, &ecu.id, did.did, false).is_err());
            }
        }
    }
}
