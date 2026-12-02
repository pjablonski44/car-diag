# BMW catalog coverage and gaps

BMW is [rank 9](brands.md). The [catalog](../../crates/cd-db/catalog/bmw.json) records EU calendar years and US model years, not verified diagnostic coverage.

| Scope | Unresolved coverage or exclusion |
| --- | --- |
| EU country and body ranges | [ADAC's German BMW catalog](https://www.adac.de/rund-ums-fahrzeug/autokatalog/marken-modelle/bmw/) groups some body and M variants under a shared model series. Chassis suffixes, carryovers and dates in other EU countries need BMW brochures and [EEA registrations](https://www.eea.europa.eu/en/datahub/datahubitem-view/fa8b1229-3db6-495d-b18e-9c9b3267c02b). The US inventory separates dedicated M nameplates and some Gran Coupé/Gran Turismo series. |
| US model-year transitions and special editions | [EPA records](https://www.fueleconomy.gov/feg/download.shtml) sometimes group bodies under an engine badge. In particular, some 1999 and 2006 3 Series records need exact body and model-year reconciliation with BMW ordering guides and [NHTSA vPIC](https://vpic.nhtsa.dot.gov/api/). Some Alpina variants use BMW EPA brand records; independently registered Alpina models are not merged into the German BMW listing. |
| Fuel distinctions | The i3 range extender is grouped with petrol plug-in hybrids because the schema has no separate range-extended EV fuel. Mild-hybrid coverage is bounded by explicit variant or fuel evidence; an ordinary petrol/diesel label does not establish the presence or absence of a 48 V system. Missing model-year records for i8 and recent plug-in powertrains need original BMW ordering guides. |
| Pilots and distinct marques | BMW's [US ActiveE program](https://www.press.bmwgroup.com/usa/article/detail/T0124511EN_US/adventurers-and-explorers-take-note:-the-recruitment-process-for-bmw%E2%80%99s-first-all-electric-high-performance-vehicle-the-bmw-activee-now-open?language=en_US) was a field trial, not a regular retail range. The iX5 Hydrogen pilot and next-generation EVs without documented in-window market availability are excluded. MINI and Rolls-Royce are separate marques. |

## Engine variant coverage

- **EU:** All 137 entries have at least one engine record. Selected German ADAC technical sheets support trim dates, displacement, codes where provided, and system power. These do not exhaust body, drivetrain, and country variants; for example, the 5 Series diesel entry covers multiple chassis, and the 530d Gran Turismo specification does not establish the sedan or Touring engine range.
- **US:** EPA model-year files supply displacement evidence for conventional and hybrid vehicles, not confirmation of retail carryover, engine codes, or combined electric output. The 2025 M5 sedan code and selected i3, i4, and iX outputs are sourced from BMW. The i5 and i7 and additional model years and drivetrains in those electric ranges still need dated BMW ratings; EPA component numbers are omitted.

An engine record covers only its cited model years or dated configuration. Nominal-displacement records can group different engines with the same displacement. Missing codes, power values, year-by-year changes, and configurations remain unverified.
