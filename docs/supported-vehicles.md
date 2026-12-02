# Vehicle profiles and roadmap

This list tracks **OEM diagnostic overlays**, not general OBD-II compatibility. Standard OBD-II can work without an overlay, subject to the vehicle and adapter. **Added** means the overlay is bundled and exercised in the simulator; none of the overlays below are verified on real vehicles or enable real-vehicle coding. **Planned** means a candidate, not working or promised support.

Platform and year ranges help identify candidates. An overlay applies to an exact model year and engine; sharing a platform does not establish that ECU addresses, DIDs or decoding are shared. The roadmap prioritizes European variants, whose availability can differ by country.

## Toyota and Lexus

| Make | Model / variant | Model year(s) | Platform | Status |
| --- | --- | --- | --- | --- |
| Toyota | Corolla Cross 2.0 L Hybrid (M20A-FXS) | 2025 | TNGA GA-C | Added · `toyota-corolla-cross-2025` |
| Lexus | LBX 1.5 L Hybrid (M15A-FXE) | 2025 | TNGA GA-B | Added · `lexus-lbx-2025` |
| Toyota | Corolla Cross 1.8 L Hybrid (2ZR-FXE) | 2025 | TNGA GA-C | Added · `toyota-corolla-cross-2025-2zr-fxe` |
| Toyota | Yaris Cross 1.5 L Hybrid (M15A-FXE) | 2025 | TNGA GA-B | Added · `toyota-yaris-cross-2025` |
| Toyota | Yaris 1.5 L Hybrid (M15A-FXE) | 2025 | TNGA GA-B | Added · `toyota-yaris-2025` |
| Toyota | Corolla 1.8 L Hybrid (2ZR-FXE) | 2025 | TNGA GA-C | Added · `toyota-corolla-2025` |
| Toyota | Corolla 2.0 L Hybrid | 2019–2025 | TNGA GA-C | Planned |
| Toyota | C-HR 1.8 L Hybrid (2ZR-FXE, second generation) | 2025 | TNGA GA-C | Added · `toyota-c-hr-2025` |
| Toyota | C-HR 2.0 L Hybrid / Plug-in Hybrid (second generation) | 2024–2025 | TNGA GA-C | Planned |
| Toyota | RAV4 Hybrid / Plug-in Hybrid (XA50) | 2019–2025 | TNGA GA-K | Planned |
| Toyota | Camry Hybrid (XV70) | 2019–2024 | TNGA GA-K | Planned |
| Toyota | bZ4X | 2022–2025 | e-TNGA | Planned |
| Toyota | Land Cruiser 250 | 2024–2025 | TNGA GA-F | Planned |
| Lexus | UX Hybrid | 2019–2025 | TNGA GA-C | Planned |
| Lexus | NX Hybrid / Plug-in Hybrid (second generation) | 2022–2025 | TNGA GA-K | Planned |
| Lexus | RX Hybrid / Plug-in Hybrid (fifth generation) | 2023–2025 | TNGA GA-K | Planned |
| Lexus | ES Hybrid (XZ10) | 2019–2025 | TNGA GA-K | Planned |
| Toyota | Land Cruiser 5.7 L (3UR-FE) | 2013 | J200 | Added · `toyota-land-cruiser-2013` |
| Lexus | LX 570 (3UR-FE) | 2013 | J200 | Added · `lexus-lx570-2013` |

## Other makes

| Make | Model / variant | Model year(s) | Platform | Status |
| --- | --- | --- | --- | --- |
| Volkswagen | Golf TDI (CRUA) | 2015 | MQB (Mk7) | Added · `vw-golf-2015` |
| Volkswagen | Golf (Mk8) | 2020–2025 | MQB Evo | Planned |
| Škoda | Octavia (fourth generation) | 2020–2025 | MQB Evo | Planned |
| SEAT | Leon (fourth generation) | 2020–2025 | MQB Evo | Planned |
| Audi | A3 (8Y) | 2020–2025 | MQB Evo | Planned |
| Volkswagen | ID.3 / ID.4 | 2021–2025 | MEB | Planned |
| Hyundai | Ioniq 5 | 2021–2025 | E-GMP | Planned |
| Kia | EV6 | 2021–2025 | E-GMP | Planned |
| Peugeot | 208 / e-208 (second generation) | 2020–2025 | CMP / e-CMP | Planned |
| Renault | Clio (fifth generation) | 2019–2025 | CMF-B | Planned |
| Dacia | Sandero (third generation) | 2021–2025 | CMF-B | Planned |

## Try the 2025 overlays

```sh
car-diag --sim uds read E100 --overlay toyota-corolla-cross-2025 --ecu engine
car-diag --sim uds read E100 --overlay toyota-corolla-cross-2025-2zr-fxe --ecu engine
car-diag --sim uds read E100 --overlay lexus-lbx-2025 --ecu engine
```

These examples decode a synthetic engine coolant temperature on HS-CAN, not a Toyota or Lexus service DID. See [adding a vehicle profile](ADDING_VEHICLES.md) for the evidence required to verify a real-vehicle definition.
