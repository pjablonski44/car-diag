# Opel catalog coverage and gaps

Opel is [rank 24](brands.md). The [catalog](../../crates/cd-db/catalog/opel.json) records EU availability; it does not establish diagnostics for a particular vehicle.

| Scope | Unresolved coverage or exclusion |
| --- | --- |
| EU countries and fuels | The [German ADAC inventory](https://www.adac.de/rund-ums-fahrzeug/autokatalog/marken-modelle/opel/) does not establish availability in every EU country. Reconcile early Agila, Astra Classic and Zafira fuel transitions and country-specific end dates. The schema has no LPG fuel category: factory LPG variants of ADAM, Agila, Astra, Corsa, Crossland, Insignia, KARL, Meriva, Mokka and Zafira are excluded, including their petrol-mode listings. CNG and E85 flex-fuel variants are recorded separately from conventional petrol. |
| Commercial vans and pickups | Combo, Movano, Vivaro and Campo have multiple weights and approval classes. The [EU light-duty type-approval regulation](https://eur-lex.europa.eu/legal-content/EN/TXT/?uri=CELEX%3A32007R0715) scopes M1, M2, N1 and N2 vehicles by reference mass (up to 2,610 kg, with extension possible up to 2,840 kg); this is not the same as gross vehicle weight. Model and fuel availability do not establish an individual van’s approval, OBD interface or diagnostic functions. Earlier commercial years and medium/heavy-duty configurations need class-specific evidence. The first [Vivaro fuel-cell fleet vehicle](https://www.media.stellantis.com/em-en/opel/press/into-the-hydrogen-based-future-now-with-opel-vivaro-e-hydrogen) is documented; series-wide model years and Movano Hydrogen deliveries are unresolved. |
| Model names and non-combustion vehicles | Ampera and Ampera-e are distinct plug-in-hybrid and battery-electric models. Zafira Life and its later Zafira-named facelift are grouped as a single van generation, separate from the older Zafira MPV. The electric Rocks is a quadricycle, not evidence of passenger-car emissions OBD-II. |
| US | No in-window US retail Opel-branded entries were corroborated. Buick, Saturn, Chevrolet and other rebadged versions are not Opel entries. |

## Powertrain evidence

Powertrain years are European calendar years. The catalog distinguishes documented codes, displacements and output variants, and rounds sourced cubic centimetres half up to litres. ADAC technical data anchor the German variants; Polish Astra Classic II evidence covers the later Astra G petrol years. A missing code means the identifier was not established for that configuration, not that a related model's code applies.

Hybrid and battery-electric ratings identify vehicle output, not a sum of separately published component ratings. The 2021 Vivaro-e Hydrogen has a 100 kW traction motor and a separate 45 kW fuel-cell stack. Opel published 90 kW for the original Movano-e, while ADAC lists 100 kW for the dated German trim; the catalog uses Opel's rating. For the facelift Movano Electric, the production German specifications list 205 kW, rather than the 200 kW announced before launch.

Matching powertrain specifications may be shared across battery capacities and van bodies; the cited configurations are not an exhaustive list of trims, battery options, national sales periods or commercial approval classes.
