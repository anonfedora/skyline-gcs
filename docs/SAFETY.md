# Safety

## Principles (non-negotiable)

1. **Safety lives on the flight controller.** Lost-link failsafe, geofence and battery
   failsafe are configured and enforced by the drone (ArduPilot `FS_*`, `FENCE_*`,
   `BATT_FS_*`). The phone can die, freeze or lose the radio; the drone must still come home.
   The app *verifies* these settings before arming and never substitutes for them.
2. **Never bypass manufacturer safety.** DJI GEO zones, FlySafe database, altitude limits and
   firmware restrictions are untouched by the DJI adapter. No proprietary protocols are
   reverse-engineered.
3. **No real-flight testing in code or CI.** All automated tests use the built-in simulator and
   ArduPilot SITL.
4. **One code path.** The simulator is a MAVLink vehicle; no `if (simulator)` in UI or mission
   logic, so what is tested is what flies.

## Pre-flight checklist (`core-proto/src/preflight.rs`, `PreflightPanel.kt`)

Arming is blocked until every item passes:

| Check | Source | Blocks |
|---|---|---|
| Telemetry link up, loss < 20 % | heartbeat, MAVLink sequence gaps | yes |
| GPS 3D fix, ≥ 8 satellites | GPS_RAW_INT | yes |
| HDOP ≤ 1.4 | GPS_RAW_INT eph | yes |
| EKF attitude/velocity/position good, compass variance OK | EKF_STATUS_REPORT | yes |
| Battery ≥ 80 % and ≥ 3.7 V/cell | SYS_STATUS | yes |
| Home position set | HOME_POSITION | yes |
| Geofence uploaded to the drone | mission protocol (fence type) | yes |
| Full parameter list downloaded | PARAM_VALUE | yes |
| FS_THR_ENABLE, FS_GCS_ENABLE ≥ 1 | onboard params | yes |
| BATT_FS_LOW_ACT, BATT_FS_CRT_ACT set | onboard params | yes |
| FENCE_ENABLE, FENCE_ACTION set; FENCE_ALT_MAX ≤ 122 m | onboard params | yes |
| RTL_ALT ≥ 10 m | onboard params | yes |
| NCAA / ONSA permit on file | local permit store | yes on real links, **warning in simulator** |

The swipe-to-arm control opens the checklist; the ARM button is disabled while any item blocks
(Compose UI test `PreflightUiTest`).

## Dangerous actions

* Arm: swipe the full width, then pass the checklist.
* Take-off: hold to confirm (1.2 s).
* Disarm on the ground: hold 0.8 s. **In the air:** hold 2.5 s, then a dialog explains the
  drone will fall; only then `force_disarm` (ArduPilot magic 21196) is sent.
* RTL and LAND: always visible, 96×64 dp, high-contrast — one tap, no confirmation (they make
  the flight safer).
* Arming from a gamepad button is deliberately impossible.

## Alerts

Edge-triggered in Rust (each fires once per event): low/critical battery, GPS lost/recovered,
failsafe STATUSTEXT, returning home, landing, obstacle < 5 m, link lost/restored, critical
STATUSTEXT. Spoken via Android TTS on the alarm stream (audible with media muted), with
vibration and a tone for urgent ones.

## Obstacle awareness

* Before flight: terrain clearance along every leg (Copernicus DEM), tall-structure warnings,
  airport/no-fly zones (OurAirports + user zones), fence — all in `core-mission/validate.rs`.
* In flight: 360° radar from OBSTACLE_DISTANCE / DISTANCE_SENSOR with voice + vibration.
* Avoidance is configured on and executed by the flight controller (AVOID_*, OA_* BendyRuler
  /Dijkstra). The phone **does not** attempt real-time avoidance.

## Simulator limits

A good simulator score does not certify a pilot or a mission. Wind, GPS and battery models are
approximations (see SIMULATOR.md). Always fly a new mission first in the simulator, then
conservatively in the field within visual line of sight.
