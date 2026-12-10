# Testing

No test ever flies a real aircraft. Everything runs against the built-in simulator or
ArduPilot SITL.

## Rust (65 tests, `cd rust && cargo test --workspace`)

| Area | Tests |
|---|---|
| MAVLink codec | split/garbage/fake-STX resync; signed accept, wrong-key reject, unsigned reject |
| Mission protocol | upload→download round trip; upload with every 3rd message dropped; fence/mission type isolation; timeout |
| Fences | inclusion/exclusion/ceiling breach detection; items round trip |
| Preflight | blocks on disabled FS_GCS_ENABLE; permit blocks on real links, warns in sim |
| Vehicle state | battery alert edges fire once; proximity nearest sector |
| Logs | tlog write/read/replay timing; dataflash download with 1/7 packet loss |
| Link | UDP loopback; sequence-gap loss with wraparound; reboot not counted; 50 Hz/10 Hz stick scheduling; backoff; session connect → stream requests → link-loss alert |
| Mission planning | survey spacing/footprint/coverage/GSD; rotated grids; best angle; energy; orbit radius; corridor offsets; validation (ok mission; terrain, ceiling, distance, zone, battery) |
| No-fly | synthetic CSV; **real OurAirports Nigeria extract** (Abuja, Lagos detected) |
| Terrain | tile sample/save/load/compression; GeoTIFF float ingest; Copernicus names; terrain-follow AGL; ArduPilot TERRAIN_DATA grid layout |
| Physics invariants | open-loop hover equilibrium; free fall → hard-landing crash; drift → wind speed; roll direction |
| Models | battery sag/drain; Dryden mean/variance; Gaussian RNG moments; PID integrator clamp + disturbance rejection |
| Flight (lockstep, real MAVLink bytes) | take-off + hover hold; hover in 7 m/s gusty wind (RMS < 2.5 m); AUTO mission → RTL → land/disarm < 3 m from home; GCS link loss → RTL; low battery → RTL/Land; GPS loss in Loiter → Land without crash; polygon fence breach → RTL; Stabilize sticks climb + proximity data near tree line; arming refused in AUTO |
| Scenarios | every `sim-tests/scenarios/*.json` (6) |
| Replay | 20 s simulated flight recorded to .tlog, replayed at 8× through a live session |
| Full stack (real time) | Kotlin-facing API → session → internal link → simulator thread: connect, preflight (permit = warning), arm, take-off |
| DJI shim | telemetry → MAVLink snapshot; RTL → GoHome; sticks; mission upload → MissionReady |

## Scenarios (`sim-tests/scenarios`)

Shared JSON format, two runners:

* `rust/crates/core-sim/tests/scenarios.rs` — built-in simulator, lockstep (`cargo test`).
* `sim-tests/sitl/run_scenarios.py` — any MAVLink vehicle via pymavlink:
  * ArduPilot SITL in CI (`.github/workflows/sitl.yml`, Copter-4.6, `--speedup 5`, wiped
    EEPROM per scenario via `start_sitl.sh`).
  * Built-in simulator over UDP for a local self-check: `./sim-tests/sitl/local_check.sh`.

| Scenario | Expectation |
|---|---|
| 01 takeoff_hover | reach 20 m, hold ±1.5 m and < 3 m drift, land |
| 02 waypoint_mission_rtl | fly 3 waypoints in AUTO, RTL, disarm < 4 m from home |
| 03 fence_breach_rtl | 40 m inclusion circle, fly to 100 m → RTL before 60 m |
| 04 link_loss_failsafe | stop GCS heartbeats → RTL within 15 s → land at home |
| 05 low_battery | voltage below BATT_LOW_VOLT → RTL or LAND |
| 06 gps_loss_land | GPS off in LOITER → LAND, no crash |

## Kotlin

* JVM unit tests (`app/src/test`): `StickShapingTest` (deadzone, expo, Mode 1/2, MANUAL_CONTROL
  ranges, beginner scaling), `RtpDepacketizerTest` (FU-A reassembly, STAP-A parameter sets,
  sequence gap drops frame). These 8 tests were compiled and run with kotlinc 2.0.21 + JUnit 4.
* Compose UI tests (`app/src/androidTest`): `ControllerUiTest` (swipe-to-arm needs a full swipe;
  right stick springs back, throttle holds), `PreflightUiTest` (ARM disabled while any item
  blocks; enabled with warnings only). Written, not yet run (needs emulator; CI job `ui-tests`).

## Not covered yet

* Instrumented tests for USB serial and Bluetooth (need hardware; manual test plan in ROADMAP).
* Video pipeline on device (decoder latency measurement).
* Terrain download worker against the real Copernicus bucket.
