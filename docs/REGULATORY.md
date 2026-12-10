# Regulatory notes (Nigeria) — planning aid, not legal advice

Operators flying in Nigeria generally need authorisation from the **Nigerian Civil Aviation
Authority (NCAA)** and, for many operations, security clearance from the **Office of the
National Security Adviser (ONSA)**. Requirements, ceilings and airport buffers change; always
confirm the current rules and the exact conditions of your permit with NCAA before flying.

How the app supports compliance:

| Need | Where |
|---|---|
| Store permit/clearance references and validity | Permits screen (`compliance/ComplianceScreen.kt`) |
| Block real flights without a valid permit on file | Pre-flight checklist (`preflight.rs`, permit policy) |
| Altitude ceiling default 122 m (400 ft), configurable | Settings → Safety limits; can be written to `FENCE_ALT_MAX` |
| Airport awareness | OurAirports (public domain) extract for Nigeria, 67 aerodromes, with default buffers: large 9 km, medium 5 km, small 3 km, heliports 1 km (app defaults, **not** NCAA values) |
| Restricted areas (military, prisons, events) | user zones (API now, editor UI on roadmap) |
| Flight logbook for NCAA / clients | CSV + PDF exports; automatic records on arm/disarm |
| Data minimisation | flight data stays on the phone; 30-day retention with export first |

Update the airport extract from https://github.com/davidmegginson/ourairports-data
(`airports.csv`, filter `iso_country = NG`).
