# Skyline GCS

A lightweight Android ground-control app for MAVLink drones (ArduPilot first, PX4 modes
mapped, DJI via an optional flavor), built for cheap and mid-range phones, unreliable data and
strong sunlight. It includes a **built-in flight simulator with a virtual controller**, so pilots
can learn, practise and test missions entirely on the phone.

* **Kotlin + Jetpack Compose** UI (dark theme + high-contrast sunlight mode)
* **Rust core** (MAVLink 2 + signing, sessions, missions, validation, terrain, simulator), bound
  with **UniFFI** for the control plane and raw **JNI** for hot paths
* **MapLibre** offline maps · **Filament** 3D simulator view · **MediaCodec** low-latency video
* **Copernicus GLO-30** terrain · **OurAirports** no-fly data · `.tlog` logs + replay

## Status

| | |
|---|---|
| Rust workspace (6 crates) | builds, **65 tests passing**, clippy `-D warnings` clean, rustfmt clean |
| Simulator | flies AUTO missions, RTL, fences and all failsafes through real MAVLink; 6 shared scenarios pass |
| Scenario runner (pymavlink) | 6/6 pass against the built-in simulator over UDP |
| Kotlin pure-logic tests | 8/8 pass (stick shaping, RTP/H.264 depacketizing) |
| Android app | all screens and services written; **not yet compiled** (no Android SDK where this was produced) |
| ArduPilot SITL CI | workflow written; **first run pending** |

Full details: [docs/OPTIMIZATIONS.md](docs/OPTIMIZATIONS.md) (every feature → file → status)
and [docs/MILESTONE_REPORT.md](docs/MILESTONE_REPORT.md).

## Quick start

```sh
# Rust core: tests + a simulated mission rendered as an SVG
cd rust
cargo test --workspace
cargo run -p core-sim --example topdown --release -- topdown.svg

# Simulator as a UDP MAVLink vehicle (QGroundControl / MAVProxy can connect)
cargo run -p core-sim --example udp_vehicle --release -- 0.0.0.0:14550

# Android (needs SDK 36 + NDK + cargo-ndk)
cd ../android && gradle wrapper --gradle-version 8.14.3 && ./gradlew assembleStandardDebug
```

## Layout

```
rust/crates/core-proto     vehicle model, MAVLink codec/signing, mission/fence/rally, preflight, tlog
rust/crates/core-link      UDP/TCP/USB+BT bridge/internal/replay links, session, link quality
rust/crates/core-mission   survey grids, patterns, energy, no-fly index, validation
rust/crates/core-terrain   Copernicus ingest, LZ4 tiles, sampling, profiles, terrain-follow, TERRAIN_DATA
rust/crates/core-sim       400 Hz physics, flight controller, MAVLink vehicle, training, examples
rust/crates/core-android   UniFFI API, JNI hot paths, DJI shim
android/                   Kotlin/Compose app (+ `dji` flavor)
sim-tests/                 shared scenarios + ArduPilot SITL runner
docs/                      ARCHITECTURE, PROTOCOL, SIMULATOR, SAFETY, OPTIMIZATIONS, BUILDING, TESTING, ROADMAP, REGULATORY
.github/workflows          rust, sitl, android
```

## Safety

Failsafes, geofence and battery protection are configured and enforced **on the drone**; the
app verifies them before arming and never bypasses manufacturer safety systems. See
[docs/SAFETY.md](docs/SAFETY.md). Regulatory notes for Nigeria (NCAA, ONSA) are in
[docs/REGULATORY.md](docs/REGULATORY.md) — a planning aid, not legal advice.

The original build brief is kept in [docs/BUILD_PROMPT.md](docs/BUILD_PROMPT.md).
