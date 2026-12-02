# Jeep catalog coverage and gaps

Jeep is [rank 13](brands.md). The [catalog](../../crates/cd-db/catalog/jeep.json) records US model years and EU calendar years. Availability does not verify diagnostic support or coding.

| Scope | Unresolved coverage or exclusion |
| --- | --- |
| EU national dates and aliases | [ADAC's German Jeep listings](https://www.adac.de/rund-ums-fahrzeug/autokatalog/marken-modelle/jeep/) are not a census of the EU. The EU Cherokee KJ/KK and the US Liberty use local evidence, as do Compass and Grand Cherokee series aliases. Early diesel, long-wheelbase, specialist trim and late Compass delivery dates need country-specific brochures and [EEA registrations](https://www.eea.europa.eu/en/datahub/datahubitem-view/fa8b1229-3db6-495d-b18e-9c9b3267c02b). |
| Electrified variants | EU Avenger and US Wagoneer S are recorded separately. The Avenger 4xe is an ordinary hybrid, unlike the plug-in Compass, Renegade, Wrangler and Grand Cherokee 4xe. European Wagoneer S and Recon announcements are not evidence of in-window local retail deliveries. |
| Diesel and flex-fuel scope | The German Patriot Eco+ LPG is outside the current fuel schema. The [2017 US diesel certification release](https://media.stellantisnorthamerica.com/newsrelease.do?id=18476&mid=1) does not establish retail availability for the 2017 Grand Cherokee EcoDiesel; the [EPA model-year download](https://www.fueleconomy.gov/feg/download.shtml) does not identify that year. Verify retail dates, fleet availability, and vehicle-class boundaries by powertrain before assigning emissions OBD-II applicability. |
| US changeover years and body variants | The 2017 Compass, 2018 Wrangler and 2022 Grand Cherokee have overlap between two generations. EPA fields distinguish some carryovers, but complete body, wheelbase and special-edition dates (including Wagoneer L and Grand Wagoneer L) need order guides or [NHTSA vPIC](https://vpic.nhtsa.dot.gov/api/). |
