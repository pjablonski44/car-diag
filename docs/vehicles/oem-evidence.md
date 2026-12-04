# OEM read-only diagnostic evidence

Research only. No vehicle was queried, no overlays were promoted, and catalog inclusion is not diagnostic support. Addresses below are hexadecimal request → response CAN identifiers, not passive broadcast IDs. Decoder offsets are zero-based bytes in the reconstructed application payload **after** the positive service and echoed identifier have been stripped.

Overlay ECU entries default to 11-bit CAN IDs and normal ISO-TP addressing. Set `"can_29bit": true` for a 29-bit HS-CAN physical pair; the IDs are still numeric JSON fields. For ISO-TP extended addressing, add `"isotp_extended_address": {"request": 7, "response": 241}` (decimal bytes, shown here as an example). These bytes precede the ISO-TP frame header, not the UDS payload. The two options are independent and only enable physical UDS `0x22` reads. Serial/TCP adapters must accept the relevant ELM protocol and addressing commands; adapters without that support reject the read. Linux SocketCAN uses the kernel ISO-TP options. Neither option changes overlay verification or permits live use of a simulator-only definition.

A DID in a simulator-only overlay may add `"simulation": {"response": "00005a", "values": [50.0]}`: hex data after the `62 <DID>` echo and the value each field must decode to. `cd-db` rejects data that does not decode to those values or appears in a live-capable overlay. `cd-sim` answers the read from it, and the GUI simulation test checks every such DID, so adding a simulated overlay needs no Rust change.

For a 250 kbit/s HS-CAN bus, pass `--can-bitrate 250000` to CLI `uds read` or `recipe run`. These commands do not probe functional OBD to choose a bitrate; the default is 500 kbit/s. In the GUI, select the 250 kbit/s CAN protocol in connection settings; that selection still applies to OEM reads if functional OBD detection fails. For SocketCAN, configure the bitrate in Linux.

## Evidence ranking

1. **OEM service information and standards.** Prefer VIN/build-specific wiring, bus checks and GTS+ Data Lists from [Toyota TechDoc][toyota-tech] or [Lexus TechDoc][lexus-tech]. The [OEM GTS+ independent-user guide][gts] documents licensed access and a supported VIM at DLC3; the portal landing pages are not ECU address or DID maps. [ISO 14229-1][uds] defines UDS services (including `0x22` ReadDataByIdentifier, positive `0x62`); [ISO 15765-2][isotp] defines CAN diagnostic transport; [ISO 14230-3][kwp] is the KWP2000 application standard. None assigns the proprietary decoders below.
2. **Public definitions with real-vehicle replies.** A matching request, response, payload and decoder are useful when their year, market, powertrain and gateway path are known. An OEM manual can establish a feature without establishing its wire format; a capture can establish the format without identifying the market. OBDb and its Pelican presentation are one evidence chain, not independent corroboration. A checked-in decoder with no reply is only a lead.
3. **Commercial coverage, equipment lists and platform analogies.** These can establish that a tool or feature is offered, not the request bytes or security requirements. Passive DBCs do not establish diagnostic endpoints. Unattributed forum guesses are not used.

## 2025 Toyota Corolla Cross hybrid — EU

Toyota's [GA-C launch][cross-launch] and [European 2025 update][cross-2025] identify the fifth-generation hybrid and 1.8/2.0 L variants. Production date matters: 2025 straddles a refresh. Do not assume the user's car is the 2.0, AWD-i, or facelift. Match the VIN/build date, engine, drivetrain and ECU software/part numbers before using a definition.

**Bus and tool evidence.** A [2025 US Hybrid S service-manual mirror][cross-us] describes a GTS DLC3 CAN bus check. A [Corolla Cross HEV wiring mirror][cross-wiring] shows a central gateway at the diagnostic side, internal numbered CAN branches (battery ECU on Bus 2 and TPMS receiver on Bus 6 in that diagram), and a separate battery local bus. It also identifies the hybrid vehicle control and main body ECUs. This is a topology lead, not an exact EU wiring confirmation: a branch number does not imply a separate DLC pin pair, or the repo's Ford-style MS-CAN. [Ruptela's European XG10 facelift listing][cross-ruptela] independently lists OBD/CAN support for 2025+, but publishes neither ECU addressing nor decoders. The 11-bit pairs below are diagnostic targets in the community data, not an authoritative bus assignment or proof of access on the user's DLC.

**Candidate wire evidence.** In the pinned [OBDb signal set][cross-signals] and [2025 command fixtures][cross-fixtures], replies and decoded examples are labelled by model/year. The inspected fixtures do not establish EU market, engine/pack, build date, adapter wiring or ECU revision. Values below describe those fixtures only.

| Read | Wire evidence and decoder | What remains unverified |
| --- | --- | --- |
| Traction battery SOC | Hybrid control `0x7D2 → 0x7DA`, UDS `22 1F 5B`: byte 0 × 100/255 percent; fixture byte `44` gives 26.67%. Same pair, `22 10 6C`: bytes 1 and 2 ÷ 2 percent give the separately labelled maximum/minimum (50.5% / 26.5% in one response). | Do not substitute the min/max for pack SOC. The SOC fixture has a positive reply, but the 2025 support summary does not list that qualified route as supported; it lists the unqualified request. Reconcile per-variant support before release. |
| HV battery cell voltage | Battery ECU `0x747 → 0x74F`, UDS `22 18 2E`: consecutive unsigned big-endian 16-bit values × 5/65535 V; first fixture field `B4FA` is 3.53475 V. Positive reply spans multiple ISO-TP frames. | The first captured `0x073`-byte application reply (including service/DID) carries 56 values, whereas the source schema defines up to 96. Do not assume count or map a short reply to missing/zero cells. The 2025 support summary lists an unqualified request, not confirmation of the qualified cell-voltage route. |
| TPMS pressures | `0x750 → 0x758`, UDS `22 10 05`, with an extra ISO-TP address byte in the fixtures (not CAN ID extension). Unsigned bytes at offsets 1/3/5/7/9 yield slot pressures as raw ÷ 4.125 − 5.6969697 psi; example slot 4 raw `AB` gives 35.76 psi. All-zero replies are marked unavailable in the fixtures. | Do not infer corner assignment from slot order. OBDb also lists legacy `0x21` local ID `0x30` at that pair, with raw ÷ 58 − 0.5 bar, but its qualified route is **unsupported** in the 2025 summary. This is a KWP-style service, not UDS DID `0x0030`. |
| Door-lock settings | A [service-manual mirror][cross-locks] documents GTS automatic lock/unlock and unlock behavior; its wiring companion identifies Main Body. | No credible exact-build physical pair, read service/identifier, or payload mapping found for these settings. Status, customization readback and actuator commands are different operations. |

The [Corolla Hybrid signal set][corolla-hybrid] provides nearby TNGA-C comparisons, not Cross evidence. [comma.ai's vehicle notes][openpilot] explicitly scope published Corolla Cross entries by market/year; ADAS support or fingerprinting does not validate diagnostics. For the EU Cross, start with **SOC only** after checking an authorized, sanitized DLC3 capture against a same-vehicle GTS+ Data List value. Validate cell count/length next. Defer TPMS until address format and valid slot mapping are verified; defer door settings until a readback definition exists.

## 2025 Lexus LBX — Europe

[Lexus Spain's 2025 release][lbx-2025] identifies GA-B. The [Lexus UK press pack][lbx-pack] documents the LBX's hybrid/bipolar NiMH battery; the [April 2025 UK equipment list][lbx-equipment] confirms speed-sensitive auto-locking and tyre-pressure warning equipment for that market. Neither establishes a diagnostic bus or wire map. Match market, FWD/AWD and build before generalizing.

| Read | Best evidence found | Missing wire evidence |
| --- | --- | --- |
| Bus / physical ECU addresses | [Lexus TechDoc][lexus-tech] lists repair manuals, wiring diagrams and diagnostic tools; no exact-build wiring or authorized diagnostic capture was inspected. | No credible LBX-specific DLC-side bus/rate/addressing, gateway route or ECU request/response pair found. |
| HV SOC / cell voltages | The OEM pack confirms the hardware. [Carista's first-generation LBX page][lbx-carista] lists hybrid-battery health under service, not a published live SOC/cell decoder. | No LBX-specific UDS or KWP identifier, reply or decoder found. |
| TPMS pressures | OEM equipment confirms warning hardware; Carista lists TPMS diagnostics and makes live pressure display conditional. | No LBX TPMS CAN pair, service, pressure offsets, scaling or sensor-slot mapping found. |
| Door-lock settings | OEM confirms speed-sensitive locking, and Carista lists automatic-lock customization. | No public LBX readback pair, DID/local ID or bit/value mapping found; customization support is not permission to write. |

[Pelican's LBX page][lbx-pelican] has no enhanced parameters. The [GA-B Yaris Cross][yaris-platform] has a [public OBDb signal set][yaris-obdb] with separate SOC definitions at the hybrid-control and battery targets. Even on the related Toyota model there is more than one candidate route; its variants, battery and ECU revisions need not match the LBX. Do not borrow either Yaris Cross or GA-C Corolla Cross addresses. First obtain the exact-build Lexus wiring and GTS+ read-only Data Lists; then seek a consented diagnostic request/reply capture. The LBX is not ready for a real overlay.

## Fit with the existing repo

- [`cd-db` overlays][overlay] store a vehicle key, bus, physical TX/RX pair, DID evidence, decoder fields and verification flags. The bundled [Cross 2.0][sim-cross20], [Cross 1.8][sim-cross18] and [LBX][sim-lbx] definitions are **explicitly synthetic, unverified and simulator-only**, not evidence. The vehicle key has no dedicated market/build/ECU-variant fields; any future real definition must constrain applicability rather than silently match both engines or markets.
- [`cd-diag::oem`][oem] checks verification before live DID/recipe use; [`cd-diag::recipe`][recipe] maps the ECU to an addressed UDS target, reads the DID and decodes fields. Both CLI and GUI call this layer. [`Field::decode`][field] already supports unsigned, byte-aligned big-endian integers with scale/bias, enough for the candidate SOC and individual voltage fields; it does not implement bitfield/enumeration, variable pack length validation or invalid-pressure sentinel handling on its own.
- [`cd-adapter` UDS][adapter] supports physical 11-bit CAN, filters by response ID, validates the echoed DID, and strips `0x62`/DID before decoding. The ELM/STN path needs header/filter and flow-control support (STN HS/MS presets are not arbitrary OEM bus selection). [Linux SocketCAN ISO-TP][socketcan] uses the selected interface and normal-addressed classical CAN. Serial, TCP and Linux RFCOMM are links to compatible adapters, not DoIP. Neither path currently models TPMS-style extra addressing in the overlay/UDS target; generic KWP initialization is not a KWP `0x21` OEM read path. DoIP, CAN FD, 29-bit UDS and OEM VIM/J2534 routing would require separate evidence and support if a verified vehicle needs them.
- The first implementation candidate is default-session **UDS `0x22` SOC**, conditional on same-vehicle validation and a clean replay fixture. No scanning unknown addresses or switching sessions merely to try a request. Stop at gateway denial or unsupported service; do not bypass authorization. Settings readback only: no writes, actuator tests, resets, DTC clearing, sensor registration or coding. Redact VIN/sensor identifiers from any capture intended for publication. OBDb's repository declares CC BY-SA 4.0 and asks users building with its data to contact the maintainers before shipping; review attribution and redistribution before importing anything.

## Top-30 make triage

Same order as the [catalog ranking](brands.md). **Definitions** means a public model-specific address/service/decoder lead exists, not that its replies, variant, transport or gateway have been audited. **Limited** means the cited public material gives a narrower lead. [ACEA's EU RMI index][acea] and [NASTF's North American OEM directory][nastf] are starting points for official procedures; portal access is not a public decoder.

| Rank | Make | Best public lead and limitation |
| ---: | --- | --- |
| 1 | Toyota | Model-year captures: [2025 Corolla Cross hybrid temperatures](#2025-toyota-corolla-cross-hybrid--capture-backed-reads); simulator-only, with market and powertrain variant unverified. |
| 2 | Ford | Definitions: [Mustang Mach-E](https://github.com/OBDb/Ford-Mustang-Mach-E); [FORScan](https://forscan.org/home.html) adds adapter/model context, not validation of every database entry. |
| 3 | Chevrolet | Definitions: [Bolt EV](https://github.com/OBDb/Chevrolet-Bolt-EV); [GM service portal][gm] for exact build; no automatic carryover to Ultium vehicles. |
| 4 | Volkswagen | Model-year captures: [2023 ID.4](#2023-volkswagen-id4); simulator-only. [Ross-Tech measurements][ross] provide tool context, not proof of cross-model MEB access. |
| 5 | Honda | Model-year captures: [2024 CR-V Hybrid](#2024-honda-cr-v-hybrid); simulator-only, with market and exact powertrain variant unverified. |
| 6 | Hyundai | Definitions: [IONIQ 5](https://github.com/OBDb/Hyundai-IONIQ-5); E-GMP battery telemetry is a follow-up candidate, not proof for facelift/CAN FD variants. |
| 7 | Kia | Definitions: [EV6](https://github.com/OBDb/Kia-EV6); check build, battery revision and gateway independently of IONIQ 5. |
| 8 | Nissan | Definitions: [LEAF](https://github.com/OBDb/nissan-LEAF), with both `0x21` and `0x22` entries; identify service and pack generation before choosing a read. |
| 9 | BMW | Model-year captures: [2021 i3](#2021-bmw-i3); simulator-only. Use [BMW AOS](https://aos.bmwgroup.com/) for exact-build service information; do not infer routing for other models. |
| 10 | Mercedes-Benz | Definitions: [EQB](https://github.com/OBDb/Mercedes-Benz-EQB); use exact-build XENTRY information to check transport and access. |
| 11 | Tesla | Blocked: the [Model 3/Y CAN definitions](https://github.com/joshwardell/model3dbc) describe passive telemetry, and [diagnostic tooling](https://github.com/outlandnish/tm3diag) does not supply a model-year-attributed UDS `0x22` request/reply and matching decoder. |
| 12 | Audi | Definitions: [Q4 e-tron](https://github.com/OBDb/audi-Q4-e-tron); validate Audi ECU/revision even where signals match VW MEB. |
| 13 | Jeep | Definitions: [Wrangler](https://github.com/OBDb/jeep-Wrangler); confirm model year and allowed read access through its gateway. |
| 14 | Subaru | Definitions: [Outback](https://github.com/OBDb/subaru-Outback); [FreeSSM](https://github.com/Comer352L/FreeSSM) covers older systems, not modern UDS interchangeability. |
| 15 | Škoda | Definitions: [Enyaq](https://github.com/OBDb/Skoda-Enyaq); verify MEB revision and variant separately. |
| 16 | Renault | Definitions: [ZOE](https://github.com/OBDb/Renault-ZOE) and [DDT4All][ddt]; align pack generation and verify provenance/redistribution of any ECU definitions. |
| 17 | GMC | Definitions: [Sierra 1500](https://github.com/OBDb/gmc-Sierra-1500) and [GM service portal][gm]; narrower public sample than Bolt EV, no cross-truck validation. |
| 18 | Peugeot | Definitions: [208](https://github.com/OBDb/peugeot-208); check engine/EV generation against [Stellantis service info][stellantis]. |
| 19 | Mazda | Definitions: [CX-5](https://github.com/OBDb/mazda-CX-5) plus [FORScan](https://forscan.org/home.html); check generation, bus and regional ECU variant. |
| 20 | Dacia | Definitions: [Spring](https://github.com/OBDb/dacia-Spring) and [Duster](https://github.com/OBDb/Dacia-Duster); prefer a model-specific reply over Renault platform inference or a [DDT4All][ddt] label. |
| 21 | Ram | Definitions: [1500](https://github.com/OBDb/Ram-1500) includes `0x21` and `0x22`; do not assume Jeep routing or unrestricted gateway access. |
| 22 | Volvo | Limited: [Volvo TIS/VIDA](https://tis.volvocars.biz/) for procedures; the checked [EX30](https://github.com/OBDb/Volvo-EX30) enhanced signal set had no commands. |
| 23 | Lexus | Model-year captures: [2024 NX](#2024-lexus-nx), simulator-only. [2025 LBX](#2025-lexus-lbx--europe) blocked: no LBX-specific public diagnostic request/reply or wire decoder; tool and equipment coverage do not establish either. |
| 24 | Opel | Definitions: [Corsa-e](https://github.com/OBDb/VauxhallOpel-Corsa-e); distinguish Stellantis EV evidence from older GM-era Opel. |
| 25 | Citroën | Blocked: the [ë-C4 X SOC definition](https://github.com/OBDb/Citroen-eC4-X) has no model-year replay fixture, the [posted ë-C4-family trace](https://github.com/meatpiHQ/wican-fw/issues/788#issuecomment-4692982134) lacks model-year attribution, and [2024 Jumper fixtures](https://github.com/OBDb/Citroen-Jumper/tree/main/tests/test_cases/2024) are standard OBD-II Mode `01`, not OEM UDS `0x22`. |
| 26 | Fiat | Model-year captures: [2022 500e](#2022-fiat-500e); simulator-only, with market and powertrain variant unverified. See also [MultiECUScan's model/ECU matrix](https://www.multiecuscan.net/SupportedVehiclesList.aspx). |
| 27 | SEAT | Definitions: [Leon](https://github.com/OBDb/Seat-Leon) and [Ross-Tech measurements][ross]; select a specific MQB generation rather than a shared address list. |
| 28 | Cupra | Definitions: [Born](https://github.com/OBDb/Cupra-Born); check Cupra-specific revision and authorized route; shared MEB is not validation. |
| 29 | Buick | Definitions: [Envision](https://github.com/OBDb/Buick-Envision) and [GM service portal][gm]; align market/build, not Chevrolet ECU names. |
| 30 | Suzuki | Blocked: the model-year enhanced replies found for [Swift](https://github.com/OBDb/Suzuki-Swift), [Jimny](https://github.com/OBDb/Suzuki-Jimny), [SX4](https://github.com/OBDb/Suzuki-SX4), and [Splash](https://github.com/OBDb/Suzuki-Splash) use KWP `0x21`, outside the UDS `0x22` overlay path. |

If exact EU Cross evidence is delayed, prioritize an accessible **Bolt EV**, **Mustang Mach-E**, or **IONIQ 5/EV6** with matching public replies and owner consent rather than guessing LBX identifiers. Require a same-vehicle comparison and replay before marking any of them verified.

## First bundled overlay: 2022 Hyundai IONIQ 5 (NE)

The [2022 IONIQ 5 overlay](../../crates/cd-db/overlays/hyundai-ioniq-5-2022.json) uses BMS physical 11-bit CAN `0x7E4 → 0x7EC`, normal ISO-TP addressing and UDS `0x22` only. It exposes BMS state of charge, DC pack voltage and min/max cell voltage from `0101`, and displayed state of charge from `0105`. The [Torque definitions](https://github.com/Esprit1st/Hyundai-Ioniq-5-Torque-Pro-PIDs) independently distinguish BMS and displayed SOC, and [OBDb's 2022 owner report](https://github.com/OBDb/Hyundai-IONIQ-5/issues/418) corroborates `0105` replies for that model year.

Public capture evidence is specific to the model and model year, but the [pinned capture set](https://github.com/OBDb/Hyundai-IONIQ-5/tree/ef34ff0c8558a6ace743638ddf12770b2528e0d2/tests/test_cases/2022) does not establish market, pack variant, ECU software or all DLC access conditions. No hardware was tested by this project. The overlay is available in simulation only; do not generalize it to later years, EV6, or another E-GMP variant. The simulator generates synthetic data. The integration test separately plays two captured multi-frame replies through the adapter and decoder.

- **CLI:** `car-diag-cli --sim uds read 0101 --overlay hyundai-ioniq-5-2022 --ecu bms`. Read `0105` for displayed charge.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then select `hyundai-ioniq-5-2022`, `bms`, and `0101` or `0105`.

The [integration test](../../crates/cd-diag/tests/ev_oem.rs) quotes frames from OBDb contributors under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/), pinned and cited per DID in the overlays. Only spacing and adapter line endings were normalized; the frame bytes are unchanged. OBDb asks projects building with its data to get in touch before shipping (email `support@clutch.engineering` and the [Pelican Discord](https://discord.gg/AdJNJqF5vC)).

## Second bundled overlay: 2017 Chevrolet Bolt EV

The [2017 Bolt EV overlay](../../crates/cd-db/overlays/chevrolet-bolt-ev-2017.json) reuses the same 11-bit ISO-TP and UDS `0x22` read path. It addresses `0x7E4 → 0x7EC` and decodes raw pack state of charge from `43AF` (unsigned 16-bit big-endian × 100/65535) and displayed state of charge from `8334` (unsigned 8-bit × 100/255). The [pinned OBDb signalset](https://github.com/OBDb/Chevrolet-Bolt-EV/blob/7d11e737218526f39d0caabd587573f97255c645/signalsets/v3/default.json) and the public [Chevrolet Bolt PID list](https://github.com/mr23/ChevyBoltPIDs/blob/4cafb2bd8cd6ea2ed870289937da813eca6cfcf5/Chevrolet%20Bolt%20OBD2%20PIDs%2020231027%20-%20CSV.csv) agree on the request address and both formulas. The [OBDb 2017 command captures](https://github.com/OBDb/Chevrolet-Bolt-EV/tree/7d11e737218526f39d0caabd587573f97255c645/tests/test_cases/2017) provide the year-specific responses. Mach-E and EV6 also have model-year fixtures; Bolt EV adds two reads with a separate public decode reference and does not rely on shared Hyundai/Kia platform assumptions.

Evidence is specific to the captured model and model year, but the captures do not establish market, pack revision, ECU calibration, or DLC access conditions. No hardware was tested by this project; the overlay is blocked outside simulation and does not imply support for other years or the Bolt EUV. The integration test replays four pinned single-frame replies, separately from the synthetic simulator readings.

- **CLI:** `car-diag-cli --sim uds read 43AF --overlay chevrolet-bolt-ev-2017 --ecu hpcm2`. Read `8334` for displayed charge.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `chevrolet-bolt-ev-2017`, `hpcm2`, and `43AF` or `8334`.

## Third bundled overlay: 2021 Ford Mustang Mach-E

The [2021 Mach-E overlay](../../crates/cd-db/overlays/ford-mustang-mach-e-2021.json) uses the battery energy control module (BECM) at physical CAN `0x7E4 → 0x7EC` with normal 11-bit ISO-TP and UDS `0x22` only. DID `4801` reports high-resolution pack state of charge (unsigned 16-bit big-endian ÷ 500), and `4845` reports dashboard state of charge (unsigned byte ÷ 2). The [pinned OBDb signalset](https://github.com/OBDb/Ford-Mustang-Mach-E/blob/3377d8f31b68484701b60db49e8889ba47ab3a24/signalsets/v3/default.json) provides the formulas, and the [2021 fixtures](https://github.com/OBDb/Ford-Mustang-Mach-E/tree/3377d8f31b68484701b60db49e8889ba47ab3a24/tests/test_cases/2021) provide the wire replies and expected values. The Mach-E Record/Playback project corroborates the [BECM request address](https://github.com/sillygoose/mme-record/blob/3bfad3763d598132b7b4db8bf7425794d3826f76/source/json/module/modules.json) and the [DIDs and field widths](https://github.com/sillygoose/mme-record/blob/3bfad3763d598132b7b4db8bf7425794d3826f76/source/json/did/dids.json), not the model year of these captures.

Four pinned single-frame replies are replayed in the shared EV integration test, separately from the simulator's synthetic replies. The captures are model-year-specific, but do not establish market, pack variant, ECU software or all DLC access conditions. No hardware was tested by this project. The overlay is blocked outside simulation and does not imply support for other Mach-E model years or other Ford EVs.

- **CLI:** `car-diag-cli --sim uds read 4801 --overlay ford-mustang-mach-e-2021 --ecu becm`. Read `4845` for displayed charge.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `ford-mustang-mach-e-2021`, `becm`, and `4801` or `4845`.

## Fourth bundled overlay: 2022 Kia EV6

The [2022 EV6 overlay](../../crates/cd-db/overlays/kia-ev6-2022.json) uses physical CAN `0x7E4 → 0x7EC` and UDS `0x22` only. It reads DC pack voltage from `0101` (unsigned 16-bit big-endian ÷ 10) and observed A/C compressor speed from `0106` (unsigned byte × 20 rpm). Both use byte offset 12 after the positive response SID and DID echo. The [pinned Kia signalset](https://github.com/OBDb/Kia-EV6/blob/e409e865570157e61f471cf38fccca10360f28e0/signalsets/v3/default.json) documents the fields, and its [MY2022 command support](https://github.com/OBDb/Kia-EV6/blob/e409e865570157e61f471cf38fccca10360f28e0/tests/test_cases/2022/command_support.yaml) lists both commands.

The selected `0101` reply is from the Kia capture set and is byte-distinct from the pinned Hyundai MY2022 replies despite the shared pack-voltage layout. The Kia set also contains seven positive `0106` replies; there is no corresponding fixture in the pinned Hyundai MY2022 set. The shared EV test replays one Kia reply for each DID. This is EV6 model-year evidence, not an extrapolation from IONIQ 5, but it does not establish market, battery variant, ECU software, or DLC access conditions. No hardware was tested by this project; the overlay remains simulator-only.

- **CLI:** `car-diag-cli --sim uds read 0101 --overlay kia-ev6-2022 --ecu bms`. Read `0106` for observed compressor speed.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `kia-ev6-2022`, `bms`, and `0101` or `0106`.

## Fifth bundled overlay: 2024 Mercedes-Benz EQB

The [2024 EQB overlay](../../crates/cd-db/overlays/mercedes-benz-eqb-2024.json) uses physical 11-bit CAN `0x7E5 → 0x7ED` and UDS `0x22` only. Both reads decode two unsigned big-endian bytes after the SID and DID echo: `6050` reports pack state of charge (÷ 100), and `6075` reports pack voltage (× 0.025 V). The [pinned OBDb signalset](https://github.com/OBDb/Mercedes-Benz-EQB/blob/e1e91c953f7c23d6d11ee0e2a7f9c511e8f16739/signalsets/v3/default.json) supplies the formulas, and the [MY2024 command support file](https://github.com/OBDb/Mercedes-Benz-EQB/blob/e1e91c953f7c23d6d11ee0e2a7f9c511e8f16739/tests/test_cases/2024/command_support.yaml) lists both requests. The single-frame fixtures identify `0x7ED` as the reply address even though these signalset entries specify only `0x7E5`.

The shared EV integration test replays four pinned MY2024 EQB replies, separate from the synthetic simulator values. This is EQB model-year evidence, not proof of the exact market, pack, controller software, or DLC access conditions. The overlay is blocked outside simulation; it does not imply support for other EQB years or other Mercedes-Benz models. No hardware was tested by this project.

- **CLI:** `car-diag-cli --sim uds read 6050 --overlay mercedes-benz-eqb-2024 --ecu hv-battery`. Read `6075` for pack voltage.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `mercedes-benz-eqb-2024`, `hv-battery`, and `6050` or `6075`.

## Sixth bundled overlay: 2022 Nissan LEAF (ZE1)

The [2022 LEAF overlay](../../crates/cd-db/overlays/nissan-leaf-2022.json) reads the meter endpoint at physical 11-bit CAN `0x743 → 0x763` using only UDS `0x22`. DID `0E01` reports the odometer as an unsigned 24-bit big-endian kilometer count. DID `0E2D` reports displayed charge from byte offset 14 after the SID and DID echo. The [pinned OBDb signalset](https://github.com/OBDb/nissan-LEAF/blob/e9e7a0770febcdc3d083cf75d21422fe6af71c8e/signalsets/v3/default.json) supplies the layout, and the [MY2022 command support file](https://github.com/OBDb/nissan-LEAF/blob/e9e7a0770febcdc3d083cf75d21422fe6af71c8e/tests/test_cases/2022/command_support.yaml) lists both requests. The existing adapter configures the explicit reply filter and sends ISO-TP flow control to `0x743`; this reply address is not request ID plus eight. The LEAF's separate `0x21` pack reads are not included.

The shared EV test replays two odometer and two multi-frame charge replies from the pinned LEAF MY2022 captures. These establish model-year evidence, not the market, trim, pack revision, ECU software or diagnostic-port access conditions. No hardware was tested by this project; the overlay is blocked outside simulation and does not imply support for other LEAF model years.

- **CLI:** `car-diag-cli --sim uds read 0E01 --overlay nissan-leaf-2022 --ecu meter`. Read `0E2D` for displayed charge.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `nissan-leaf-2022`, `meter`, and `0E01` or `0E2D`.

## Seventh bundled overlay: 2017 Renault Zoe

The [2017 Zoe overlay](../../crates/cd-db/overlays/renault-zoe-2017.json) uses physical 11-bit CAN `0x7E4 → 0x7EC` and UDS `0x22` only. The power electronics report high-voltage battery voltage via DID `3203` (raw ÷ 2 V) and current via DID `3204` (raw ÷ 4 − 8192 A). Both raw counts are unsigned 16-bit big-endian after the SID and DID echo. The [pinned OBDb signalset](https://github.com/OBDb/Renault-ZOE/blob/5290904c384a27d8fe3a84aaad94c9f21058af43/signalsets/v3/default.json) supplies both formulas, and the [MY2017 command support file](https://github.com/OBDb/Renault-ZOE/blob/5290904c384a27d8fe3a84aaad94c9f21058af43/tests/test_cases/2017/command_support.yaml) lists both addressed requests.

The replay tests use five pinned MY2017 replies, including negative and zero current. The source does not identify the motor variant, battery pack, market, ECU software or diagnostic-port access conditions. The overlay is blocked outside simulation and does not imply support for other model years. The Zoe's other transports and pack-specific commands are not included. No hardware was tested by this project.

- **CLI:** `car-diag-cli --sim uds read 3203 --overlay renault-zoe-2017 --ecu power-electronics`. Read `3204` for current.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `renault-zoe-2017`, `power-electronics`, and `3203` or `3204`.

## Eighth bundled overlay: 2020 Opel Corsa-e

The [2020 Corsa-e overlay](../../crates/cd-db/overlays/opel-corsa-e-2020.json) uses only UDS `0x22` reads at physical 11-bit CAN `0x6B4 → 0x694`. DID `D410` reports calibrated high-voltage battery charge (raw ÷ 512 percent); DID `D815` reports high-voltage battery voltage (raw ÷ 16 V). Both read unsigned 16-bit big-endian counts after the SID and DID echo. The [pinned OBDb signalset](https://github.com/OBDb/VauxhallOpel-Corsa-e/blob/361c8038247726d5e66dc94e6bc65b6d127917dd/signalsets/v3/default.json) supplies the decoders, and the [MY2020 command support file](https://github.com/OBDb/VauxhallOpel-Corsa-e/blob/361c8038247726d5e66dc94e6bc65b6d127917dd/tests/test_cases/2020/command_support.yaml) lists both addressed requests, matching the reply ID in all four replayed frames.

The source groups the Opel and Vauxhall Corsa-e and does not establish which badge, market, pack revision, ECU software or diagnostic-port access conditions apply to the MY2020 captures. The overlay is blocked outside simulation. No hardware was tested by this project, and the evidence does not establish support for other years or for other Stellantis models.

- **CLI:** `car-diag-cli --sim uds read D410 --overlay opel-corsa-e-2020 --ecu hv-battery`. Read `D815` for voltage.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `opel-corsa-e-2020`, `hv-battery`, and `D410` or `D815`.

## Ninth bundled overlay: 2013 Subaru Outback

The [2013 Outback overlay](../../crates/cd-db/overlays/subaru-outback-2013.json) uses UDS `0x22` over physical 11-bit CAN `0x7E0 → 0x7E8`. DID `0005` reports engine coolant temperature and DID `10E7` reports engine oil temperature. Both decode the unsigned byte after the SID and DID echo as raw minus 40 °C. The [pinned OBDb signalset](https://github.com/OBDb/subaru-Outback/blob/14c186f045bcc6832cae70faa3a7ed912a0ae1f7/signalsets/v3/default.json) supplies the decoders; the [MY2013 command support file](https://github.com/OBDb/subaru-Outback/blob/14c186f045bcc6832cae70faa3a7ed912a0ae1f7/tests/test_cases/2013/command_support.yaml) lists both requests. This coolant DID is not the functional OBD-II Mode 01 PID.

The replay tests use four MY2013 replies. The source does not identify the market, engine variant, ECU software or diagnostic-port access conditions. The overlay is blocked outside simulation and does not imply support for other Outback years or variants. No hardware was tested by this project.

- **CLI:** `car-diag-cli --sim uds read 10E7 --overlay subaru-outback-2013 --ecu engine`. Read `0005` for coolant temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `subaru-outback-2013`, `engine`, and `0005` or `10E7`.

## Tenth bundled overlay: 2022 Mazda CX-5

The [2022 CX-5 overlay](../../crates/cd-db/overlays/mazda-cx5-2022.json) uses only UDS `0x22` reads over physical 11-bit CAN `0x7E0 → 0x7E8`. DIDs `0917` and `0918` report the two throttle position sensor voltages, not throttle opening or accelerator pedal position. Each decoder reads an unsigned 16-bit big-endian count after the SID and DID echo and divides it by 1000 to get volts. The [pinned OBDb signalset](https://github.com/OBDb/mazda-CX-5/blob/a05eb56eff8980e67a626adb5b0d3a6c8af144d4/signalsets/v3/default.json) supplies both decoders, and the [MY2022 command support file](https://github.com/OBDb/mazda-CX-5/blob/a05eb56eff8980e67a626adb5b0d3a6c8af144d4/tests/test_cases/2022/command_support.yaml) lists both addressed requests.

The replay tests use four MY2022 replies. The source does not identify the market, engine variant, ECU software or diagnostic-port access conditions. The overlay is blocked outside simulation and does not imply support for other CX-5 years or engines. No hardware was tested by this project.

- **CLI:** `car-diag-cli --sim uds read 0917 --overlay mazda-cx5-2022 --ecu engine`. Read `0918` for the second sensor.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `mazda-cx5-2022`, `engine`, and `0917` or `0918`.

## Eleventh bundled overlay: 2020 Jeep Wrangler

The [2020 Wrangler overlay](../../crates/cd-db/overlays/jeep-wrangler-2020.json) uses only UDS `0x22` over physical 11-bit CAN `0x7E0 → 0x7E8`. DID `012B` reports modeled catalyst temperature in °C; DID `15D4` reports low-temperature charge-air coolant pump speed in rpm. Each value is an unscaled unsigned 16-bit big-endian count after the SID and DID echo. The [pinned OBDb signalset](https://github.com/OBDb/jeep-Wrangler/blob/0ca984b9ab562d34b3089fac08018701220d703c/signalsets/v3/default.json) supplies both decoders, and the [MY2020 command support file](https://github.com/OBDb/jeep-Wrangler/blob/0ca984b9ab562d34b3089fac08018701220d703c/tests/test_cases/2020/command_support.yaml) lists both addressed requests.

The replay tests use four MY2020 replies. The source does not identify the market, engine variant, ECU software or gateway access conditions. The overlay is blocked outside simulation, does not bypass the gateway and does not imply support for other Wrangler years or engines. No hardware was tested by this project.

- **CLI:** `car-diag-cli --sim uds read 012B --overlay jeep-wrangler-2020 --ecu engine`. Read `15D4` for pump speed.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `jeep-wrangler-2020`, `engine`, and `012B` or `15D4`.

## Twelfth bundled overlay: 2022 GMC Sierra 1500

The [2022 Sierra 1500 overlay](../../crates/cd-db/overlays/gmc-sierra-1500-2022.json) uses only UDS `0x22` reads from the body control module at physical 11-bit CAN `0x241 → 0x641`. DIDs `5005`, `5006`, `5007`, and `5008` report front left, front right, rear right, and rear left tire pressures, respectively. Each decoder divides the unsigned 16-bit big-endian count after the SID and DID echo by 16 to get kPa. The [pinned OBDb signalset](https://github.com/OBDb/gmc-Sierra-1500/blob/32b1ca10276c5569c649cad704be31eb324a1f30/signalsets/v3/default.json) supplies the layout, and the [MY2022 command support file](https://github.com/OBDb/gmc-Sierra-1500/blob/32b1ca10276c5569c649cad704be31eb324a1f30/tests/test_cases/2022/command_support.yaml) lists all four addressed requests.

The replay tests use one pinned MY2022 reply per wheel. The source does not identify market, trim, engine variant, ECU software, or diagnostic-port access conditions. The overlay does not include sensor IDs, relearn, or other model years' addressing. It is blocked outside simulation; no hardware was tested by this project.

- **CLI:** `car-diag-cli --sim uds read 5005 --overlay gmc-sierra-1500-2022 --ecu bcm`. Choose `5006`, `5007`, or `5008` for the other wheels.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `gmc-sierra-1500-2022`, `bcm`, and a DID from `5005` through `5008`.

## Thirteenth bundled overlay: 2022 Ram 1500

The [2022 Ram 1500 overlay](../../crates/cd-db/overlays/ram-1500-2022.json) uses only UDS `0x22` reads from the powertrain control module at physical CAN `0x7E0 → 0x7E8`. DID `069E` reports variable valve timing oil pressure (first data byte × 4 kPa), and DID `14B1` reports filtered throttle inlet air temperature (second data byte − 64 °C). The [pinned OBDb signalset](https://github.com/OBDb/Ram-1500/blob/e9549f3740bbd1bc039edf2f172d2b8c24ce9ff9/signalsets/v3/default.json) defines both layouts, and [MY2022 command support](https://github.com/OBDb/Ram-1500/blob/e9549f3740bbd1bc039edf2f172d2b8c24ce9ff9/tests/test_cases/2022/command_support.yaml) lists both addressed reads.

The replay tests reproduce four pinned MY2022 replies, including zero and nonzero pressure and two distinct temperatures. The source does not identify the market, trim, engine variant, ECU software, or diagnostic-port access conditions. The overlay does not establish support for the Ram 1500 Classic, other engines, or other model years. Live use is blocked and no hardware was tested.

- **CLI:** `car-diag-cli --sim uds read 069E --overlay ram-1500-2022 --ecu engine`; use `14B1` for temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `ram-1500-2022`, `engine`, and `069E` or `14B1`.

## Fourteenth bundled overlay: 2024 Audi Q4 e-tron

The [2024 Audi Q4 e-tron overlay](../../crates/cd-db/overlays/audi-q4-e-tron-2024.json) uses only UDS `0x22` reads from the climate control module at physical CAN `0x746 → 0x7B0`. DID `2603` reports A/C compressor speed (unsigned byte × 100 rpm); DID `260A` reports outside temperature from the cabin sensor (unsigned byte ÷ 2 − 50 °C). The [pinned Audi OBDb signalset](https://github.com/OBDb/audi-Q4-e-tron/blob/ead0a66f6457db18dd34ae500a6632c3f05e3ea1/signalsets/v3/default.json) defines both layouts, and [MY2024 command support](https://github.com/OBDb/audi-Q4-e-tron/blob/ead0a66f6457db18dd34ae500a6632c3f05e3ea1/tests/test_cases/2024/command_support.yaml) lists both reads.

The replay tests use four Audi MY2024 single-frame replies, which do not require ISO-TP flow-control frames. The source does not identify market, trim, powertrain variant, ECU software, or diagnostic-port access. This does not establish applicability to other MEB vehicles. Live use is blocked; no hardware was tested and no climate controls were added.

- **CLI:** `car-diag-cli --sim uds read 2603 --overlay audi-q4-e-tron-2024 --ecu climate`; use `260A` for temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `audi-q4-e-tron-2024`, `climate`, and `2603` or `260A`.

## Fifteenth bundled overlay: 2021 Škoda Enyaq

The [2021 Škoda Enyaq overlay](../../crates/cd-db/overlays/skoda-enyaq-2021.json) uses only UDS `0x22` reads from the climate control module at physical CAN `0x746 → 0x7B0`. DIDs `260C` and `260D` report the front left and front right deflector temperatures in °C. Each uses one unsigned byte multiplied by 0.333, as specified in the [pinned Enyaq OBDb signalset](https://github.com/OBDb/Skoda-Enyaq/blob/62294bb80cfe6c2bcac7eddc8096fdb0ac733824/signalsets/v3/default.json). [MY2021 command support](https://github.com/OBDb/Skoda-Enyaq/blob/62294bb80cfe6c2bcac7eddc8096fdb0ac733824/tests/test_cases/2021/command_support.yaml) lists both reads; the single-frame replies need no ISO-TP flow-control frames.

The replay tests use four Enyaq MY2021 replies, not Audi fixtures. Sharing the simulator's climate CAN pair with the Q4 e-tron does not establish coverage across MEB models. The source does not identify market, trim, powertrain variant, ECU software, or diagnostic-port access. Live use is blocked, no hardware was tested, and no climate settings or controls were added.

- **CLI:** `car-diag-cli --sim uds read 260C --overlay skoda-enyaq-2021 --ecu climate`; use `260D` for the right deflector.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `skoda-enyaq-2021`, `climate`, and `260C` or `260D`.

## Sixteenth bundled overlay: 2022 Cupra Born

The [2022 Cupra Born overlay](../../crates/cd-db/overlays/cupra-born-2022.json) uses only UDS `0x22` reads at the climate control module's physical CAN pair `0x746 → 0x7B0`. DID `2607` reads the radiator fan's commanded duty (first data byte × 0.4%); it neither controls the fan nor reports actual fan speed. DID `27C4` reads windshield temperature (first data byte × 0.576 − 38.8 °C) and interior humidity (fifth data byte ÷ 2%). The [pinned Cupra OBDb signalset](https://github.com/OBDb/Cupra-Born/blob/f97307e1f6c55565c325df46f4a5dfe5303fa069/signalsets/v3/default.json) defines the decoders, and [MY2022 command support](https://github.com/OBDb/Cupra-Born/blob/f97307e1f6c55565c325df46f4a5dfe5303fa069/tests/test_cases/2022/command_support.yaml) lists both reads.

The tests replay two single-frame duty replies and two multi-frame temperature/humidity replies from the MY2022 Born fixtures. The simulator shares the climate CAN pair with the Audi and Škoda overlays, but the source does not establish compatibility across MEB models or identify the captured vehicle's market, trim, powertrain variant, ECU software, or diagnostic-port access. Live use is blocked and no hardware was tested.

- **CLI:** `car-diag-cli --sim uds read 27C4 --overlay cupra-born-2022 --ecu climate`; use `2607` for the duty readback.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `cupra-born-2022`, `climate`, and `2607` or `27C4`.

## Seventeenth bundled overlay: 2018 SEAT León

The [2018 SEAT León overlay](../../crates/cd-db/overlays/seat-leon-2018.json) uses only UDS `0x22` reads from the engine control module at physical CAN `0x7E0 → 0x7E8`. DIDs `102A` and `102B` report accelerator pedal sensor 1 and 2 voltages, respectively. Each decoder divides an unsigned 16-bit big-endian count by 5 to get mV. The [pinned León OBDb signalset](https://github.com/OBDb/Seat-Leon/blob/0c89db89227b2e473d47f10d7ebb236c8a9655e9/signalsets/v3/default.json) defines the decoders, and [MY2018 command support](https://github.com/OBDb/Seat-Leon/blob/0c89db89227b2e473d47f10d7ebb236c8a9655e9/tests/test_cases/2018/command_support.yaml) lists both addressed reads. The same DID numbers have different meanings at the transmission controller; this overlay does not query it.

The tests replay two MY2018 León single-frame replies per sensor. The source does not identify market, trim, engine variant, ECU software, or diagnostic-port access. The readings do not command the throttle or represent pedal position percentages. Live use is blocked; no hardware was tested.

- **CLI:** `car-diag-cli --sim uds read 102A --overlay seat-leon-2018 --ecu engine`; use `102B` for sensor 2.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `seat-leon-2018`, `engine`, and `102A` or `102B`.

## Eighteenth bundled overlay: 2018 Dacia Duster

The [2018 Dacia Duster overlay](../../crates/cd-db/overlays/dacia-duster-2018.json) uses only UDS `0x22` reads from the engine control module at physical CAN `0x7E0 → 0x7E8`. The [pinned Duster OBDb signalset](https://github.com/OBDb/Dacia-Duster/blob/3696cfacdd3490811f29e58bde9a38df4892f45e/signalsets/v3/default.json) and [MY2018 command support](https://github.com/OBDb/Dacia-Duster/blob/3696cfacdd3490811f29e58bde9a38df4892f45e/tests/test_cases/2018/command_support.yaml) specify the request address; the captured single-frame replies identify `0x7E8` as the response address. DID `2005` reports ECU supply voltage (unsigned 16-bit big-endian count ÷ 100 V). DID `2007` reports estimated engine oil temperature (count ÷ 10 − 273 °C), not a direct sensor measurement.

The tests replay two MY2018 replies per DID. The source does not identify market, generation, trim, engine variant, ECU software, or diagnostic-port access. It does not establish applicability to other Dusters or Renault-badged models. Live use is blocked, no hardware was tested, and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 2005 --overlay dacia-duster-2018 --ecu engine`; use `2007` for estimated oil temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `dacia-duster-2018`, `engine`, and `2005` or `2007`.

## Nineteenth bundled overlay: 2021 Peugeot 208

The [2021 Peugeot 208 overlay](../../crates/cd-db/overlays/peugeot-208-2021.json) uses only UDS `0x22` reads at the physical CAN pair `0x6A8 → 0x688`. DID `D421` reports A/C pressure (unsigned 16-bit big-endian count ÷ 1,000, in bar). DID `D78A` reports service battery voltage (unsigned 16-bit big-endian count ÷ 128, in V). The [pinned Peugeot OBDb signalset](https://github.com/OBDb/peugeot-208/blob/bdb80348b89e7e88561d0c51eaf91af9b67944cc/signalsets/v3/default.json) defines both layouts, and [MY2021 command support](https://github.com/OBDb/peugeot-208/blob/bdb80348b89e7e88561d0c51eaf91af9b67944cc/tests/test_cases/2021/command_support.yaml) lists both addressed reads.

The replay tests use two MY2021 Peugeot 208 single-frame replies per DID. The source does not identify market, trim, engine variant, ECU software, or diagnostic-port access. It does not establish applicability to the e-208 or to other Stellantis models. Live use is blocked, no hardware was tested, and no control operations were added.

- **CLI:** `car-diag-cli --sim uds read D78A --overlay peugeot-208-2021 --ecu engine`; use `D421` for A/C pressure.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `peugeot-208-2021`, `engine`, and `D421` or `D78A`.

## Twentieth bundled overlay: 2021 Buick Encore

The [2021 Buick Encore overlay](../../crates/cd-db/overlays/buick-encore-2021.json) uses only UDS `0x22` reads over physical CAN `0x7E0 → 0x7E8`. DID `1141` reports Ignition 1 voltage (unsigned byte ÷ 10 V). DID `1154` reports calculated engine oil temperature (unsigned byte − 40 °C), not a direct sensor measurement. The [pinned Encore OBDb signalset](https://github.com/OBDb/Buick-Encore/blob/2927f41a648dd65bdb15df7429ada275cc4fec41/signalsets/v3/default.json) defines both decoders, and [MY2021 command support](https://github.com/OBDb/Buick-Encore/blob/2927f41a648dd65bdb15df7429ada275cc4fec41/tests/test_cases/2021/command_support.yaml) lists both addressed reads.

The replay tests use two MY2021 Encore replies per DID. The source does not identify market, trim, ECU software, diagnostic-port access, or which engine variant was captured. The catalog lists both LUV and LE2 for US MY2021; it does not establish diagnostic applicability to either. The captures do not establish compatibility with the Encore GX. Live use is blocked, no hardware was tested, and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 1141 --overlay buick-encore-2021 --ecu engine`; use `1154` for calculated oil temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `buick-encore-2021`, `engine`, and `1141` or `1154`.

## Twenty-first bundled overlay: 2015 Volvo V60

The [2015 Volvo V60 overlay](../../crates/cd-db/overlays/volvo-v60-2015.json) uses only UDS `0x22` reads from the central electronic module at physical CAN `0x726 → 0x72E`. DID `4029` reports battery temperature (unsigned byte − 40 °C); DID `402A` reports low-voltage battery voltage (unsigned byte ÷ 20 + 6 V), not traction-battery voltage. The [pinned V60 OBDb signalset](https://github.com/OBDb/Volvo-V60/blob/917f101a0408e1c5bf4aec026cbebd4d0396f40c/signalsets/v3/default.json) defines both decoders, and [MY2015 command support](https://github.com/OBDb/Volvo-V60/blob/917f101a0408e1c5bf4aec026cbebd4d0396f40c/tests/test_cases/2015/command_support.yaml) lists both addressed reads.

The replay tests use two MY2015 V60 single-frame replies per DID. The source does not identify market, trim, engine or battery variant, ECU software, or diagnostic-port access. It does not establish compatibility with other V60 model years or with the V60 Cross Country. Live use is blocked, no hardware was tested, and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 402A --overlay volvo-v60-2015 --ecu cem`; use `4029` for battery temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `volvo-v60-2015`, `cem`, and `4029` or `402A`.

### 2024 Honda CR-V Hybrid

The [2024 Honda CR-V Hybrid overlay](../../crates/cd-db/overlays/honda-cr-v-hybrid-2024.json) uses only engine ECU UDS `0x22` reads over 29-bit physical CAN `0x18DA10F1 → 0x18DAF110`. The [pinned OBDb signalset](https://github.com/OBDb/Honda-CR-V-Hybrid/blob/675b7b9875e63e6c1587a4272cc64eb3c060ec21/signalsets/v3/default.json) identifies the `DA10` engine target; the captured replies supply the full response header. The reply bytes contain no separate ISO-TP target address byte. DID `2611` reports the air/gas ratio (unsigned big-endian value at data offset 8 × 29.4 ÷ 65535), not the commanded equivalence ratio. DID `2660` reports the odometer (24-bit unsigned km at data offset 43) and time since engine start (16-bit unsigned seconds at data offset 46).

[MY2024 command support](https://github.com/OBDb/Honda-CR-V-Hybrid/blob/675b7b9875e63e6c1587a4272cc64eb3c060ec21/tests/test_cases/2024/command_support.yaml) lists both reads. The replay tests use two MY2024 multi-frame replies per DID. The sources do not establish market, trim, exact engine variant, ECU software, bitrate, or diagnostic-port access. The overlay does not establish compatibility with non-hybrid CR-Vs, the Accord, or other model years. Live use is blocked; no hardware was tested and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 2660 --overlay honda-cr-v-hybrid-2024 --ecu engine`; use `2611` for air/gas ratio.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `honda-cr-v-hybrid-2024`, `engine`, and `2611` or `2660`.

### 2022 Fiat 500e

The [2022 Fiat 500e overlay](../../crates/cd-db/overlays/fiat-500e-2022.json) uses only UDS `0x22` DID `1004` over 29-bit physical CAN `0x18DA40F1 → 0x18DAF140`, with no separate ISO-TP address byte. The [pinned OBDb signalset](https://github.com/OBDb/FIAT-500e/blob/90f3842ed505130d4604e6437385956f72505a6b/signalsets/v3/default.json) identifies the `DA40` target and decodes the body control module's low-voltage battery reading as one unsigned data byte divided by 10 V. This is not traction-battery voltage.

The [MY2022 command support](https://github.com/OBDb/FIAT-500e/blob/90f3842ed505130d4604e6437385956f72505a6b/tests/test_cases/2022/command_support.yaml) lists this as the only supported command in that capture set. The replay tests use all five [single-frame replies](https://github.com/OBDb/FIAT-500e/blob/90f3842ed505130d4604e6437385956f72505a6b/tests/test_cases/2022/commands/DA40.40.221004.yaml). The sources do not establish market, trim, motor or battery pack variant, ECU software, bitrate, or diagnostic-port access. Coverage does not extend to other model years or generations. Live use is blocked; no hardware was tested and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 1004 --overlay fiat-500e-2022 --ecu bcm`.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `fiat-500e-2022`, `bcm`, and `1004`.

### 2021 BMW i3

The [2021 BMW i3 overlay](../../crates/cd-db/overlays/bmw-i3-2021.json) uses only UDS `0x22` reads from the high-voltage battery ECU over 11-bit physical CAN `0x6F1 → 0x607` with ISO-TP extended addressing: target byte `0x07` on requests and flow control, `0xF1` on replies. The [pinned OBDb signalset](https://github.com/OBDb/BMW-i3/blob/90fabdb2792a26aa5d81743b61498950e79de891/signalsets/v3/default.json) supplies the target byte and field layouts; the captured replies show the response byte. DID `DD68` reports pack voltage (one unsigned big-endian word ÷ 100 V); DID `DDBC` reports state of charge and the ECU-reported maximum and minimum (three successive unsigned big-endian words ÷ 10 %). These values are not charge setpoints.

[MY2021 command support](https://github.com/OBDb/BMW-i3/blob/90fabdb2792a26aa5d81743b61498950e79de891/tests/test_cases/2021/command_support.yaml) lists both reads. Tests replay single-frame voltage and multi-frame charge replies. The sources do not establish market, trim, exact battery or powertrain variant (including range-extender applicability), ECU software, bitrate, or diagnostic-port access. This does not establish compatibility with the i3s, the X5, or other model years. Live use is blocked, no hardware was tested, and no writes were added.

- **CLI:** `car-diag-cli --sim uds read DD68 --overlay bmw-i3-2021 --ecu battery`; use `DDBC` for state of charge.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `bmw-i3-2021`, `battery`, and `DD68` or `DDBC`.

### 2025 Toyota Corolla Cross hybrid — capture-backed reads

The [2025 Corolla Cross hybrid overlay](../../crates/cd-db/overlays/toyota-corolla-cross-2025-hybrid-captures.json) uses UDS `0x22` over 11-bit physical CAN `0x7D2 → 0x7DA`, with no separate ISO-TP address byte. The [pinned OBDb signalset][cross-signals] and [MY2025 command support](https://github.com/OBDb/Toyota-Corolla-Cross/blob/96c7cd12ae0225f37ef84769f3cf92ecfba55a71/tests/test_cases/2025/command_support.yaml) agree on the addressed reads: DID `1040` reports transaxle oil temperature (data byte 2 minus 40 °C) and DID `10B2` reports inverter coolant temperature (data byte 0 minus 40 °C). This does not replace the existing synthetic engine-specific overlays.

Tests replay all five single-frame replies for these two DIDs. The extended-address TPMS captures were not selected: they include unavailable values that the current field decoder cannot represent, and slot-to-wheel mapping remains unverified. The chosen captures establish neither market nor exact engine, battery, drivetrain, facelift, ECU software, bitrate, or diagnostic-port access. Live use is blocked, no hardware was tested, and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 1040 --overlay toyota-corolla-cross-2025-hybrid-captures --ecu hybrid`; use `10B2` for inverter coolant temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `toyota-corolla-cross-2025-hybrid-captures`, `hybrid`, and `1040` or `10B2`.

### 2023 Volkswagen ID.4

The [2023 Volkswagen ID.4 overlay](../../crates/cd-db/overlays/volkswagen-id4-2023.json) uses only UDS `0x22` reads from the climate control module over 11-bit physical CAN `0x746 → 0x7B0`, with no separate ISO-TP address byte. The [pinned ID.4 signalset](https://github.com/OBDb/Volkswagen-ID.4/blob/ebe939371debc1b20ee16d53c82893755fd4a37a/signalsets/v3/default.json) defines DID `2603` as A/C compressor speed (one unsigned byte × 100 rpm) and DID `260A` as outside temperature from the cabin sensor (one unsigned byte × 0.5 − 50 °C), not cabin temperature.

[MY2023 command support](https://github.com/OBDb/Volkswagen-ID.4/blob/ebe939371debc1b20ee16d53c82893755fd4a37a/tests/test_cases/2023/command_support.yaml) lists both reads. The tests replay two single-frame Volkswagen replies per DID; the simulator reuses the existing synthetic MEB climate replies, not captures from another model. The evidence does not establish market, trim, powertrain variant, ECU software, bitrate, diagnostic-port access, or support for other model years. Live use is blocked; no hardware was tested and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 2603 --overlay volkswagen-id4-2023 --ecu climate`; use `260A` for outside temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `volkswagen-id4-2023`, `climate`, and `2603` or `260A`.

### 2024 Lexus NX

The [2024 Lexus NX overlay](../../crates/cd-db/overlays/lexus-nx-2024.json) reads the hybrid control ECU with UDS `0x22` over 11-bit physical CAN `0x7D2 → 0x7DA`, with no separate ISO-TP address byte. The [pinned NX signalset](https://github.com/OBDb/Lexus-NX/blob/77702f7fa9c55833186ba51f678ee6581024e7d1/signalsets/v3/default.json) defines DID `1040` as transaxle oil temperature (data byte at offset 2 minus 40 °C) and DID `10B2` as inverter coolant temperature (data byte at offset 0 minus 40 °C).

[MY2024 command support](https://github.com/OBDb/Lexus-NX/blob/77702f7fa9c55833186ba51f678ee6581024e7d1/tests/test_cases/2024/command_support.yaml) lists both reads. The tests replay all six single-frame NX replies for these DIDs. The simulator shares the existing synthetic hybrid-control replies with the Corolla Cross; the NX decoder is backed by Lexus captures, not Toyota captures. The evidence does not identify market, trim, exact powertrain (including NX 350h versus NX 450h+), ECU software, bitrate, or diagnostic-port access. It does not establish applicability to other model years or Lexus models. Live use is blocked; no hardware was tested and no writes were added.

- **CLI:** `car-diag-cli --sim uds read 1040 --overlay lexus-nx-2024 --ecu hybrid`; use `10B2` for inverter coolant temperature.
- **GUI:** Connect in simulator mode, open **OEM diagnostics**, expand **Advanced: overlay, DID and direct address**, then choose `lexus-nx-2024`, `hybrid`, and `1040` or `10B2`.

[toyota-tech]: https://www.toyota-tech.eu/repair
[lexus-tech]: https://www.lexus-tech.eu/repair
[gts]: https://www.techdoc-toyota.com/api/diagnostic-tools/resource/td4-assets/diagnostic-tools/software-file/7/GTS+%20Independent%20User%20Guide.pdf
[uds]: https://www.iso.org/standard/72439.html
[isotp]: https://www.iso.org/standard/84211.html
[kwp]: https://www.iso.org/standard/23921.html
[cross-launch]: https://newsroom.toyota.eu/the-all-new-corolla-cross/
[cross-2025]: https://newsroom.toyota.eu/new-corolla-cross-brings-refined-suv-style-and-distinctive-gr-sport-grade/
[cross-us]: https://lemon-manuals.gy/Toyota/2025/Corolla%20Cross%20Hybrid%20S/Repair%20and%20Diagnosis/Accessories%20%26%20Equipment/Communication%20Devices/Can%20Communication%20System%20%28HEV%29%20-%20Circuit%20Tests%20%281%20Of%205%29%20%26%20Diagnostic%20Codes/CAN%20COMMUNICATION%20SYSTEM%20%28for%20HEV%20Model%29/Check%20CAN%20Communication%20Connection%20%5B11%2F2022%20-%20%5D/Procedure/
[cross-wiring]: https://www.tcorollacross.com/system_diagram-6268.html
[cross-ruptela]: https://vehicles.ruptela.com/vehicle/47708
[cross-signals]: https://github.com/OBDb/Toyota-Corolla-Cross/blob/96c7cd12ae0225f37ef84769f3cf92ecfba55a71/signalsets/v3/default.json
[cross-fixtures]: https://github.com/OBDb/Toyota-Corolla-Cross/tree/96c7cd12ae0225f37ef84769f3cf92ecfba55a71/tests/test_cases/2025
[cross-locks]: https://www.tcorollacross.com/customize_parameters-7051.html
[corolla-hybrid]: https://github.com/OBDb/Toyota-Corolla-Hybrid
[openpilot]: https://github.com/commaai/openpilot/blob/master/docs/CARS.md
[lbx-2025]: https://prensa.lexusauto.es/lexus-lbx-se-pone-al-dia-con-la-nueva-gama-2025/
[lbx-pack]: https://media.lexus.co.uk/wp-content/uploads/sites/3/pdf/250918-LBX-Press-Pack.pdf
[lbx-equipment]: https://media.lexus.co.uk/wp-content/uploads/sites/3/pdf/250403-LBX-Equip-List.pdf
[lbx-carista]: https://carista.com/en-eu/apps/supported-cars/lexus/lbx/1st-gen
[lbx-pelican]: https://pelican.clutch.engineering/cars/lexus/lbx
[yaris-platform]: https://newsroom.toyota.eu/dynamic-press-launch---new-yaris-cross/
[yaris-obdb]: https://github.com/OBDb/toyota-Yaris-Cross
[overlay]: ../../crates/cd-db/src/overlay.rs
[sim-cross20]: ../../crates/cd-db/overlays/toyota-corolla-cross-2025.json
[sim-cross18]: ../../crates/cd-db/overlays/toyota-corolla-cross-2025-2zr-fxe.json
[sim-lbx]: ../../crates/cd-db/overlays/lexus-lbx-2025.json
[oem]: ../../crates/cd-diag/src/oem.rs
[recipe]: ../../crates/cd-diag/src/recipe.rs
[field]: ../../crates/cd-db/src/lib.rs
[adapter]: ../../crates/cd-adapter/src/uds_client.rs
[socketcan]: ../../crates/cd-transport/src/isotp.rs
[acea]: https://www.acea.auto/fact/rmi-service-information/
[nastf]: https://support.nastf.org/support/solutions/articles/43000761450-oem-support-information
[gm]: https://www.acdelcotds.com/
[ross]: https://www.ross-tech.com/vcds/tour/m-blocks.php
[ddt]: https://github.com/cedricp/ddt4all
[stellantis]: https://www.stellantisiop.com/iop/app/landing/standard_access
