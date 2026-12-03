# Tesla catalog coverage and gaps

Tesla is [rank 11](brands.md). The [catalog](../../crates/cd-db/catalog/tesla.json) records US model years and EU calendar years. All entries are battery-electric and outside combustion-emissions OBD-II applicability; inclusion does not verify diagnostic access or coding.

| Scope | Unresolved coverage or exclusion |
| --- | --- |
| EU markets and early deliveries | [ADAC's German Tesla listings](https://www.adac.de/rund-ums-fahrzeug/autokatalog/marken-modelle/tesla/) cover German variants and are not a census of EU deliveries. National Roadster and early Model S/3 dates, shipping gaps, and private imports require additional local registration or order records. |
| Refreshes and trims | Model 3 and Model Y refreshes stay in their original generations, as in the ADAC series; battery and motor variants are not separate nameplates. Tesla's [new Model Y launch material](https://www.tesla.com/learn/introducing-new-model-y) is dated by calendar year, which does not establish model-year cutovers for every US VIN. |
| Cybertruck weight and market | [NHTSA documents the US 2024 model](https://www.nhtsa.gov/vehicle/2024/Tesla/Cybertruck); the catalog makes no US light-duty combustion OBD claim about its weight class. No EU series-sale homologation was established. Individual registrations do not establish an EU retail range. |
| Outside the passenger and light-vehicle inventory | The Tesla Semi is a heavy commercial vehicle. The announced next Roadster is not included without documented in-window customer availability. |

## Motor evidence

- Every catalog year has at least one documented traction motor or drive-unit configuration. This is not an exhaustive inventory of trims, regional variants or running changes. A motor code without power identifies a documented configuration whose rating is not verified. Tesla's US VIN position 8 denotes drive-unit types, not motor identifiers; model-year ranges supported by that evidence are recorded in entry source notes.
- EU ratings use dated German ADAC technical sheets. Where an AWD sheet appears to give the sum of the individual motors or conflicts with other specifications, the catalog keeps the documented code without treating the power as a verified system rating. Calendar years can include both an outgoing and a replacement configuration.
- US power comes from Tesla specifications or explicitly attributed Tesla ratings, including its model-specific EPA certification applications. Conversions from US horsepower are rounded to the nearest kW. A separately named front or rear motor is rated on its own; its output is not an AWD system figure. EPA fuel-economy listings corroborate model years, not power. The refreshed US Model X ratings start at MY2022; the MY2021 lineup still includes the outgoing drivetrains despite refreshed deliveries starting in calendar 2021.
- Some US years have only drive-unit identification, particularly for pre-refresh Model S and X and several Model 3 and Y configurations. Published peak, battery-limited and certification outputs are not necessarily comparable. The catalog does not infer combined power by adding two motors, transplant German ratings to US trims, or assign ratings to a model year solely because a certification reused a prior-year test vehicle.
