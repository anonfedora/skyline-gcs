# Build prompt: Android drone ground-control app with built-in simulator

> Paste everything below into Claude Code (or another coding agent) at the root of an empty repository.
> Replace `[APP_NAME]` with your product name (working name suggestion: "Skyline GCS").

---

## Role and goal

You are a senior Android + Rust + flight-software engineer. Build **[APP_NAME]**: a lightweight, universal
Android ground-control app that connects to and controls drones from a phone, automates routes, helps avoid
obstacles, and includes a **built-in realistic flight simulator** with a **virtual controller**, so people can
learn, practise and test missions entirely on the phone.

Primary market: Nigeria and other emerging markets (cheap and mid-range Android phones, unreliable data,
strong sunlight, drone flights that need NCAA + ONSA permits). The app must be fast, offline-first and safe.

## Non-negotiable rules

1. **Safety first.** Safety-critical behaviour (lost-signal failsafe, geofence, low-battery return/land) must be
   configured and enforced **on the drone's flight controller**, never only in the app. The app verifies these
   settings before arming.
2. **Never bypass manufacturer safety systems** (DJI geofencing/no-fly databases, firmware restrictions, altitude
   limits). Do not reverse-engineer proprietary protocols.
3. **No real-flight testing in code or CI.** All automated testing uses the built-in simulator and ArduPilot SITL.
4. **The simulator is a fake MAVLink vehicle.** Every feature (controller, missions, fences, warnings, logs) must
   run through the exact same code path for simulated and real drones. No `if (simulator)` branches in UI or
   mission logic.
5. **Do not fake results.** Every claim that something works must be backed by a test or a build you ran.
   If you cannot build or test something in your environment (e.g. no Android SDK), say so explicitly and list
   what remains unverified.
6. Work milestone by milestone (below). At the end of each milestone: build, run all tests, update `docs/`,
   and summarise what was done, what was verified, and what is left.

## Technology stack (use exactly this unless you find a hard blocker; if so, explain and propose the closest alternative)

| Layer | Choice |
|---|---|
| UI | Kotlin + Jetpack Compose (Material 3, dark theme + high-contrast "sunlight mode") |
| Core | Rust workspace, bound to Kotlin with **UniFFI** (control plane) and raw **JNI** only for hot paths; built with **cargo-ndk**, wired into Gradle |
| Protocol | **MAVLink 2** via the Rust `mavlink` crate (ardupilotmega + common dialects), with **message signing** |
| Async | `tokio` in Rust |
| Math | `glam` (or `nalgebra`) |
| Maps | **MapLibre Native Android**, vector tiles, offline region packs |
| 3D sim view | **Filament** (or SceneView, the Kotlin wrapper on Filament). No Unity/Godot. |
| USB telemetry | `usb-serial-for-android` (FTDI, CP210x, CH340, CDC-ACM) |
| Video | Android **MediaCodec** in low-latency mode, rendered to `SurfaceView` |
| Terrain | **Copernicus DEM GLO-30**, downloaded per area, stored as compressed tiles |
| Airports / no-fly | **OurAirports** dataset (public domain) + user-editable restricted zones |
| DJI (optional) | **DJI Mobile SDK V5** in a separate Gradle product flavor (`dji`), never in the default build |
| Logs | Raw MAVLink telemetry logs (`.tlog`) + replay |
| CI | GitHub Actions: Rust tests + clippy, ArduPilot SITL headless mission tests, Android build |

Targets: Android minSdk 26, targetSdk latest stable, `arm64-v8a` only. Rust release profile: LTO, 1 codegen unit,
`panic = "abort"`, strip. R8 + resource shrinking for release.

## Repository layout

```
/rust
  /crates
    core-proto     # vehicle model, MAVLink message handling, mission/fence/rally types, unit conversions
    core-link      # connections: USB serial (via JNI bridge), UDP, TCP, Bluetooth SPP, internal sim link
    core-mission   # mission planning, survey grids, validation (battery, terrain, fences, no-fly zones)
    core-terrain   # DEM tile storage, sampling, terrain-follow profiles, terrain data for ArduPilot
    core-sim       # physics + simulated flight controller, exposed as a MAVLink vehicle
    core-android   # UniFFI API + JNI glue for the app
/android           # Kotlin/Compose app (+ `dji` flavor module)
/sim-tests         # scripted missions run against ArduPilot SITL and core-sim
/docs              # ARCHITECTURE, PROTOCOL, SIMULATOR, SAFETY, OPTIMIZATIONS (feature -> file map), BUILDING, TESTING, ROADMAP
/.github/workflows
```

## Features, best options and required optimizations

### 1. Connections
- Link types: USB serial to telemetry radios (SiK 433/915 MHz), UDP (Wi-Fi telemetry and PC SITL, default 14550),
  TCP, Bluetooth SPP, internal simulator link. One `Link` trait in Rust; the rest of the app is link-agnostic.
- Parse MAVLink on Rust threads, never the UI thread. Auto-reconnect keeping mission/fence state.
- Track link quality (packet loss %, `RADIO_STATUS` RSSI/noise) and show it permanently.
- MAVLink 2 signing with per-vehicle keys; pairing screen to set keys.

### 2. Telemetry and HUD
- Request only needed streams via `SET_MESSAGE_INTERVAL`: attitude 10-20 Hz, position/velocity 5 Hz,
  battery/GPS/system status 1-2 Hz. Send GCS heartbeat at 1 Hz.
- Keep latest state in Rust; push UI snapshots at most 30 Hz. Never recompose per message.
- HUD (artificial horizon, compass, altitude/speed tapes, battery, GPS, link, flight mode) drawn on one Compose
  `Canvas`.
- Spoken alerts via Android TTS (low battery, GPS lost, failsafe, return home).

### 3. Virtual controller
- Dual on-screen sticks, Mode 1/Mode 2. Right stick spring-centres; throttle does not.
- Expo curves, deadzones, rate presets (beginner/normal/expert); haptic detents at centre and edges.
- Swipe-to-arm, hold-to-confirm takeoff; optional tilt-to-steer.
- Sample input per frame (Choreographer); send **latest value only** as `MANUAL_CONTROL`: 50 Hz while sticks
  move, 10 Hz keep-alive when idle. Independent multi-touch pointers.
- Flight mode buttons (Stabilize, AltHold, Loiter/PosHold, RTL, Land, Auto) mapped per autopilot.

### 4. Physical gamepads
- Android `InputDevice` gamepad support (Bluetooth/USB-C), button/axis mapping screen, per-axis deadzone/expo.

### 5. Missions and automation
- MAVLink mission protocol: upload/download/clear, current-item tracking, resume.
- Tap-to-add waypoints (altitude, speed, hold time, camera actions), orbit, corridor, "fly here".
- **Survey grid generator** from a drawn polygon: line spacing from camera FOV + overlap, flight time,
  battery count, photo count.
- Pre-upload validation: battery needed vs available, max distance, altitude ceiling, terrain clearance,
  fences, airport/no-fly zones. Block or warn with clear reasons.
- "Test in simulator" button for any mission.

### 6. Geofence and no-fly zones
- MAVLink fence protocol (inclusion/exclusion polygons and circles, max altitude), enforced on the drone.
- Airport zones from OurAirports; editable restricted zones; default altitude ceiling = NCAA limit (configurable).

### 7. Terrain
- Copernicus GLO-30 tiles per area (download manager with resume, works on poor networks).
- Terrain-following missions (constant AGL); route profile chart with low-clearance points highlighted.
- Answer ArduPilot `TERRAIN_REQUEST` with `TERRAIN_DATA` so the drone has terrain onboard.

### 8. Obstacle awareness and avoidance
- Before flight: terrain clearance + tall-structure warnings + no-fly checks.
- In flight: 360° proximity radar from `OBSTACLE_DISTANCE` / `DISTANCE_SENSOR`, sound + vibration warnings.
- Configuration screens for ArduPilot proximity/avoidance parameters (`AVOID_*`, `OA_*`: BendyRuler, Dijkstra).
- DJI flavor: keep built-in obstacle sensing enabled; show per-model capability.
- Do not attempt phone-side real-time avoidance.

### 9. Live video
- Discover streams via MAVLink camera/video-stream messages; support RTSP and raw UDP H.264/H.265.
- MediaCodec low-latency decode (`KEY_LOW_LATENCY`, no B-frame buffering, drop stale frames), `SurfaceView`.
- HUD overlaid on top of video, never burned in.

### 10. Built-in simulator (flagship)
- `core-sim` exposes a MAVLink vehicle on the internal link (heartbeat, telemetry, mission/fence protocols,
  `MANUAL_CONTROL`, commands) compatible with ArduPilot Copter semantics.
- Physics at fixed **400 Hz** on its own thread: 6-DOF rigid body, quadratic thrust with first-order motor lag,
  rotor yaw torque, drag, ground effect, Dryden-style wind gusts, battery voltage sag + capacity,
  sensor noise (GPS drift, compass, baro), crash detection (hard landing, flip, terrain/obstacle contact).
- Simulated flight controller: cascaded PID (rate -> angle -> velocity -> position) like ArduPilot; modes
  Stabilize, AltHold, Loiter, RTL, Land, Auto. Failsafes (link loss, low battery) behave like ArduPilot defaults.
- Rendering decoupled from physics (interpolate between steps). Filament 3D view: terrain mesh from DEM with LOD,
  chase/FPV/top-down cameras, lightweight drone model, instanced trees/buildings. A 2D top-down mode for
  low-end phones. Cap 60/30 fps; drop to 30 fps under thermal pressure (`PowerManager` thermal headroom).
- **Training mode**: guided lessons (hover, square, figure-eight, precision landing, RTL in wind), scoring,
  replay, and failure drills (GPS loss, low battery, link loss).
- Also support connecting to ArduPilot SITL on a PC over UDP for high-fidelity tuning.

### 11. DJI adapter (flavor `dji`, last milestone)
- Wrap DJI MSDK V5 telemetry, virtual stick and waypoint APIs behind the same vehicle interface.
- Clear per-model capability matrix; requires DJI app key + activation; never bypass DJI safety features.

### 12. Logs, replay, compliance
- Record raw `.tlog` (about 1-5 MB/flight); replay any log through the same pipeline (map + HUD).
- Download onboard dataflash logs (`LOG_REQUEST_*`).
- Flight records (pilot, drone, permit reference, area, duration) export to PDF/CSV for NCAA and clients;
  store permit details locally.
- Retention policy (default 30 days) with export-before-delete.

### 13. Safety UX
- Pre-flight checklist that blocks arming until passed: GPS fix/HDOP, battery, compass/EKF health,
  failsafes configured on the drone, fence set, permit on file (warning in simulator only).
- Large, always-visible RTL and LAND buttons; confirmation for dangerous actions (disarm in air, fence override).

### 14. Performance and battery
- Foreground service while connected; Wi-Fi low-latency lock; wake lock; keep screen on during flight.
- No per-frame allocations on hot paths; Rust owns high-rate state; Compose reads throttled snapshots.
- App size target: base APK under 40 MB (3D assets and terrain downloaded on demand).

## Testing (required)

- Rust unit tests: MAVLink encode/decode, mission/fence protocol state machines, survey-grid maths, mission
  validation, terrain sampling, physics invariants (hover equilibrium, energy, drag), controller PID stability.
- Simulator integration tests: scripted missions against `core-sim` (takeoff, waypoints, RTL, fence breach,
  link-loss failsafe, low battery).
- **ArduPilot SITL in CI** (headless `sim_vehicle.py` / Docker): the same scripted missions must pass against
  real ArduPilot firmware.
- Replay tests from recorded `.tlog` files.
- Android: build release in CI; Compose UI tests for the controller and pre-flight checklist.

## Milestones

1. Rust workspace: `core-proto`, `core-link` (UDP + internal), `core-sim` with physics + flight controller as a
   MAVLink vehicle, 2D top-down debug view. Tests + SITL CI.
2. Android app shell: connection screen, HUD, virtual controller, gamepad, arm/takeoff/land/RTL, pre-flight
   checklist, foreground service. USB serial + Bluetooth links.
3. Maps (MapLibre offline), waypoint missions, survey grids, fences, no-fly zones, mission validation.
4. Terrain (Copernicus download manager, terrain follow, `TERRAIN_DATA`), proximity radar, avoidance config.
5. Filament 3D simulator view, wind/battery realism, training mode with scoring and replay.
6. Live video, logs + replay, compliance exports, retention.
7. DJI flavor adapter.

## Deliverables per milestone

- Working code, passing tests, `docs/OPTIMIZATIONS.md` updated (every optimization above mapped to the file that
  implements it, marked done or not done), and a short report: what was built, what was verified (commands run
  and results), what is not verified and why, and what is next.

Start with Milestone 1. Before writing code, print a short plan for it (files, crates, test list), then build it.
