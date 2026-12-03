# Vehicle coverage plan

Build an evidence-backed catalog for the EU and US before claiming model-specific support. The catalog records which vehicles were sold and which functions can be verified; it does not assign ECU addresses, select an OEM overlay, or grant permission to write. The [existing vehicle roadmap](supported-vehicles.md) lists simulator fixtures and candidates, not confirmed hardware compatibility.

## 1. Rank the first 30 makes

Use the [2024 make ranking](vehicles/brands.md) as the order for the first catalog pass. It combines EU-27 new passenger-car registrations and US new-vehicle sales as a proxy for registrations. Keep the data year, source links and market limitations alongside the ranking. Do not infer model availability from a make's rank.

## 2. Catalog models and generations through 2025

For each make, inventory **all in-scope models and generations**, not just current or high-volume models. Include discontinued nameplates, regional names and relevant fuel variants, and record the year range for each market separately if the ranges differ. Use these screening cutoffs:

| Market and scope | Start |
| --- | --- |
| US passenger cars and applicable light-duty vehicles | 1996 model year as the starting point; check fuel and vehicle class for later phase-ins ([EPA][epa], [CARB][carb]). |
| EU passenger cars, petrol (including petrol hybrids) | 2001 for the general all-types requirement ([Directive 98/69/EC][eobd]). |
| EU passenger cars, diesel (including diesel hybrids) | 2004 for the general all-types requirement; some classes phased in later ([Directive 98/69/EC][eobd]). |

Treat these dates as catalog filters, not proof of compatibility. Explicitly document exceptions and later phase-ins; do not apply combustion-emissions rules to a battery-electric model. Keep EVs sold in the period in the inventory with emissions OBD-II marked not applicable unless the specific offered function has evidence.

1. Start with regional OEM brochures, model-year ordering guides or service information. Cross-check US model-year names against [NHTSA vPIC][vpic] and European names against [EEA registration data][eea] and national sources such as [KBA model series statistics][kba]. A name in an identifier or registration dataset is not enough to establish a generation or every year's availability.
2. Attach public, redistributable evidence for each entry's market, dates, generation and fuel. Keep an explicit gap list for missing years, unresolved aliases and markets with incomplete source coverage. A brand is not complete until those gaps are resolved or documented as exclusions.
3. Use one PR per make, in ranking order. Review the source inventory and the catalog together; do not substitute guessed dates or rebadged model data to fill gaps.

### Catalog contract

Store one versioned JSON file per make at `crates/cd-db/catalog/<make>.json`, separate from `crates/cd-db/overlays/`. The document has `version`, `make` and `entries`. Each entry has `model`, `generation`, inclusive `years` (start and end), `markets` (`eu` and/or `us`), `fuel`, and `source` (one or more public URLs with notes on what each establishes). Split entries when the fuel or applicability dates differ. Use controlled fuel values that distinguish petrol, diesel, their hybrids and plug-in hybrids, and electric; add other fuels only with explicit eligibility rules.

The `cd-db` loader rejects unknown fields, empty names or source lists, invalid years, years after 2025, and duplicate or overlapping entries for the same normalized make/model/generation/market/fuel. It checks lower bounds against the market and fuel rule (including the 1997 US diesel screening year). Use an optional `obd2_from` and cite the applicable rule when a later emissions phase-in is established for the entry. Electric and hydrogen fuel-cell entries use the market's inventory window but are not emissions OBD-II entries. Catalog validation is separate from runtime compatibility and vehicle selection.

Every entry must have a nonempty `engines` list that covers every year in its inclusive range. Different variants may cover different years. For each variant, record the published engine or motor identifier in `code` when known, `displacement_l` in litres for combustion engines (including hybrids), the entry's `fuel`, optional `power_kw`, inclusive `years` within the entry, and a `source` list with public URLs and notes for the specifications and applicability. Put sales names, trims, octane ratings and other descriptive qualifiers in source notes, not in `code`. For electric and fuel-cell powertrains, omit displacement and give a published code or power figure. Evidence without a published code or power figure may supplement an entry's source notes but does not count as a powertrain record. Do not infer a code or claim more precision than the source provides. Power values must describe a consistent measurement within the entry; note when a value refers to the complete hybrid system rather than its combustion engine.

Keep distinct sourced power or displacement variants separate. Overlapping year ranges for the same normalized code, displacement and power are rejected; preserve label-only distinctions and their applicable years in the source notes on the shared record. An engine row applies to the entry's markets; split the parent entry by market if offerings differ. Document unresolved years and variants in the make's gap list; do not use placeholder records to satisfy validation. Full entry-year coverage does not imply an exhaustive variant inventory or verify diagnostic compatibility.

| Rank | Make | Catalog | Unresolved coverage |
| --- | --- | --- | --- |
| 1 | Toyota | [JSON](../crates/cd-db/catalog/toyota.json) | [Gaps](vehicles/toyota-gaps.md) |
| 2 | Ford | [JSON](../crates/cd-db/catalog/ford.json) | [Gaps](vehicles/ford-gaps.md) |
| 3 | Chevrolet | [JSON](../crates/cd-db/catalog/chevrolet.json) | [Gaps](vehicles/chevrolet-gaps.md) |
| 4 | Volkswagen | [JSON](../crates/cd-db/catalog/volkswagen.json) | [Gaps](vehicles/volkswagen-gaps.md) |
| 5 | Honda | [JSON](../crates/cd-db/catalog/honda.json) | [Gaps](vehicles/honda-gaps.md) |
| 6 | Hyundai | [JSON](../crates/cd-db/catalog/hyundai.json) | [Gaps](vehicles/hyundai-gaps.md) |
| 7 | Kia | [JSON](../crates/cd-db/catalog/kia.json) | [Gaps](vehicles/kia-gaps.md) |
| 8 | Nissan | [JSON](../crates/cd-db/catalog/nissan.json) | [Gaps](vehicles/nissan-gaps.md) |
| 9 | BMW | [JSON](../crates/cd-db/catalog/bmw.json) | [Gaps](vehicles/bmw-gaps.md) |
| 10 | Mercedes-Benz | [JSON](../crates/cd-db/catalog/mercedes-benz.json) | [Gaps](vehicles/mercedes-benz-gaps.md) |
| 11 | Tesla | [JSON](../crates/cd-db/catalog/tesla.json) | [Gaps](vehicles/tesla-gaps.md) |
| 12 | Audi | [JSON](../crates/cd-db/catalog/audi.json) | [Gaps](vehicles/audi-gaps.md) |
| 13 | Jeep | [JSON](../crates/cd-db/catalog/jeep.json) | [Gaps](vehicles/jeep-gaps.md) |
| 14 | Subaru | [JSON](../crates/cd-db/catalog/subaru.json) | [Gaps](vehicles/subaru-gaps.md) |
| 15 | Škoda | [JSON](../crates/cd-db/catalog/skoda.json) | [Gaps](vehicles/skoda-gaps.md) |
| 16 | Renault | [JSON](../crates/cd-db/catalog/renault.json) | [Gaps](vehicles/renault-gaps.md) |
| 17 | GMC | [JSON](../crates/cd-db/catalog/gmc.json) | [Gaps](vehicles/gmc-gaps.md) |
| 18 | Peugeot | [JSON](../crates/cd-db/catalog/peugeot.json) | [Gaps](vehicles/peugeot-gaps.md) |
| 19 | Mazda | [JSON](../crates/cd-db/catalog/mazda.json) | [Gaps](vehicles/mazda-gaps.md) |
| 20 | Dacia | [JSON](../crates/cd-db/catalog/dacia.json) | [Gaps](vehicles/dacia-gaps.md) |
| 21 | Ram | [JSON](../crates/cd-db/catalog/ram.json) | [Gaps](vehicles/ram-gaps.md) |
| 22 | Volvo | [JSON](../crates/cd-db/catalog/volvo.json) | [Gaps](vehicles/volvo-gaps.md) |
| 23 | Lexus | [JSON](../crates/cd-db/catalog/lexus.json) | [Gaps](vehicles/lexus-gaps.md) |
| 24 | Opel | [JSON](../crates/cd-db/catalog/opel.json) | [Gaps](vehicles/opel-gaps.md) |
| 25 | Citroën | [JSON](../crates/cd-db/catalog/citroen.json) | [Gaps](vehicles/citroen-gaps.md) |
| 26 | Fiat | [JSON](../crates/cd-db/catalog/fiat.json) | [Gaps](vehicles/fiat-gaps.md) |
| 27 | SEAT | [JSON](../crates/cd-db/catalog/seat.json) | [Gaps](vehicles/seat-gaps.md) |
| 28 | Cupra | [JSON](../crates/cd-db/catalog/cupra.json) | [Gaps](vehicles/cupra-gaps.md) |
| 29 | Buick | [JSON](../crates/cd-db/catalog/buick.json) | [Gaps](vehicles/buick-gaps.md) |
| 30 | Suzuki | [JSON](../crates/cd-db/catalog/suzuki.json) | [Gaps](vehicles/suzuki-gaps.md) |

## 3. Add and verify functions model by model

Give each eligible combustion or hybrid entry the generic OBD-II baseline, without an OEM overlay. Report it as **available where the vehicle, adapter and protocol support it**; do not mark a catalog entry hardware-verified just because the model falls after the mandate. Identify supported PIDs from actual responses instead of assuming every vehicle implements all of them.

| Mode | What the app currently does |
| --- | --- |
| `01` | Probe support and read live data from supported PIDs. |
| `02` | Attempt to capture frame 0's trigger DTC in pre-clear evidence; there is no general freeze-frame viewer. |
| `03`, `07`, `0A` | Read stored, pending and permanent emissions DTCs, respectively, when the ECU responds. |
| `04` | Clear stored and pending emissions DTCs on supported 11-bit OBD-II CAN targets, only with explicit confirmation, safety checks, saved evidence and readback. It can erase freeze frames and reset readiness; the evidence file cannot restore them. |
| `09` | Read the VIN in the desktop Vehicle screen using PID `02` and the supported CAN response format; this is not general Mode 09 support. |

Track OEM functions separately for each exact market, year, engine and ECU part/firmware:

1. Start with read-only data. Add an overlay only with credible public documentation for the exact bus, ECU addresses, DID, decoder and applicability. Declare HS-CAN or MS-CAN per ECU, check the required adapter support, and verify the raw-to-decoded values. Without evidence, keep the entry generic-only; a common platform or a simulator result is not hardware evidence.
2. A teaching fixture can use synthetic data, but it must carry `simulator_only: true` and `verified: false` with an honest source. A simulator fixture does not count as implemented OEM coverage for the real model. See [adding vehicles](ADDING_VEHICLES.md).
3. Keep OEM coding simulator-only under the [coding safety policy](SAFETY.md). Even with public documentation, limit simulator coding to reversible changes with confirmation, backup and readback. This plan does not authorize real-vehicle coding, flashing, or changes to those safeguards.
4. Record catalog status, generic functionality, simulator results and hardware-verified capabilities separately. For hardware evidence, record the market, exact vehicle variant, adapter/protocol, ECU part/firmware and anonymized sample. Test non-response and adapter limitations, and run the workspace checks before merging a make's PR.

[epa]: https://www.epa.gov/sites/default/files/2013-08/documents/420f02016.pdf
[carb]: https://ww2.arb.ca.gov/resources/fact-sheets/board-diagnostic-ii-obd-ii-systems-fact-sheet/printable/print
[eobd]: https://eur-lex.europa.eu/eli/dir/1998/69/oj/eng
[vpic]: https://vpic.nhtsa.dot.gov/api/
[eea]: https://www.eea.europa.eu/en/datahub/datahubitem-view/fa8b1229-3db6-495d-b18e-9c9b3267c02b
[kba]: https://www.kba.de/DE/Statistik/Produktkatalog/produkte/Fahrzeuge/fz10/fz10_gentab.html
