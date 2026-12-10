# Optimizations and features → file map

Status legend:
* **Done · tested**: implemented and covered by a test that was run (Rust `cargo test`,
  JVM unit test, or the pymavlink scenario runner).
* **Done · unbuilt**: implemented in Kotlin/Android but **not compiled or run yet** (no Android
  SDK in the environment that produced this repo — see BUILDING.md). Expect small fixes on
  first build.
* **Partial**: works but with a stated gap. **Not done**: open.

Paths are relative to the repo root. `rust/crates/` is abbreviated `rc/`; `android/app/src/main/java/com/skyline/gcs/` is `app/`.

## 1. Connections

| Item | File(s) | Status |
|---|---|---|
| One `Link` trait, rest of app link-agnostic | `rc/core-link/src/lib.rs` | Done · tested |
| UDP (Wi-Fi telemetry, PC SITL, default 14550), learns peer | `rc/core-link/src/udp.rs` | Done · tested (loopback) |
| TCP with reconnect + exponential backoff/jitter | `rc/core-link/src/tcp.rs`, `reconnect.rs` | Done · tested (backoff) |
| USB serial (FTDI, CP210x, CH340, CDC-ACM) via usb-serial-for-android | `app/link/UsbSerialLink.kt`, `res/xml/usb_device_filter.xml`, `rc/core-link/src/bridge.rs` | Done · unbuilt |
| Bluetooth SPP | `app/link/BluetoothSppLink.kt` | Done · unbuilt |
| Internal simulator link | `rc/core-link/src/lib.rs::internal_pair` | Done · tested |
| Parse MAVLink on Rust threads, never UI thread | `rc/core-link/src/session.rs` | Done · tested |
| Auto-reconnect keeping mission/fence state | `session.rs` (`MissionCache`, `on_connected` re-run) | Done · tested (link-loss detect); reconnect path covered by logic, not a dedicated test |
| Link quality: packet loss from sequence gaps (wraparound, reboot-safe) | `rc/core-link/src/quality.rs` | Done · tested |
| RADIO_STATUS RSSI/noise | `rc/core-proto/src/vehicle.rs` | Done · tested (via sim) |
| Link quality shown permanently | `app/ui/hud/HudCanvas.kt` (status bar) | Done · unbuilt |
| MAVLink 2 signing, per-vehicle keys, pairing screen | `rc/core-proto/src/codec.rs`, `app/settings/SettingsScreen.kt` (Link security) | Done · tested (Rust); per-vehicle key storage **Partial** (one passphrase per session) |
| No per-packet allocation in steady state | `rc/core-link/src/pool.rs`, `codec.rs` scratch buffers | Done · tested (pool) |

## 2. Telemetry and HUD

| Item | File(s) | Status |
|---|---|---|
| `SET_MESSAGE_INTERVAL` stream plan (attitude 15 Hz, position 5 Hz, status 1-2 Hz) | `rc/core-proto/src/streams.rs` | Done · tested |
| Low-bandwidth plan for weak links | `streams.rs::plan_for_link`, `GcsCore.set_low_bandwidth` | Done |
| GCS heartbeat 1 Hz | `session.rs` | Done · tested |
| Latest state in Rust; UI snapshots ≤ 30 Hz only when changed | `session.rs::push_ui`, `CoreRepository.kt` | Done · tested (Rust side) |
| Never recompose per message | `CoreRepository.kt` (`StateFlow` of `Copy` snapshot) | Done · unbuilt |
| HUD on ONE Compose Canvas (horizon, compass, tapes, battery, GPS, link, mode) | `app/ui/hud/HudCanvas.kt` | Done · unbuilt; text formatting allocates small strings per draw (≤30 Hz) — **Partial** for "zero allocation" |
| Spoken alerts (TTS) + vibration | `app/safety/SpokenAlerts.kt`, edge-triggered in `rc/core-proto/src/vehicle.rs` | Done · tested (edges) / unbuilt (TTS) |

## 3. Virtual controller

| Item | File(s) | Status |
|---|---|---|
| Dual sticks, Mode 1/Mode 2 | `app/ui/controller/VirtualSticks.kt`, `StickShaping.kt` | Done · tested (JVM: mapping) |
| Right stick spring-centres, throttle holds | `VirtualSticks.kt` | Done · unbuilt (Compose UI test written) |
| Expo, deadzone, rate presets | `StickShaping.kt`, `settings/ControlTypes.kt` | Done · tested (JVM) |
| Haptic detents centre/edges | `VirtualSticks.kt` | Done · unbuilt |
| Swipe-to-arm, hold-to-confirm take-off | `ConfirmControls.kt`, `FlightScreen.kt` | Done · unbuilt (UI test written) |
| Optional tilt-to-steer (game rotation vector) | `VirtualSticks.kt` | Done · unbuilt |
| Sample per frame (Choreographer), one JNI call | `VirtualSticks.kt`, `rc/core-android/src/jni_hot.rs::setSticks` | Done · unbuilt (Rust side tested) |
| Latest value only, 50 Hz moving / 10 Hz idle | `rc/core-link/src/manual.rs` | Done · tested |
| Independent multi-touch pointers | `VirtualSticks.kt` (pointer ownership per pad) | Done · unbuilt |
| Mode buttons mapped per autopilot | `FlightScreen.kt`, `rc/core-proto/src/modes.rs` (ArduCopter + PX4) | Done · tested (mapping) |

## 4. Physical gamepads

| Item | File(s) | Status |
|---|---|---|
| InputDevice gamepads (BT / USB-C) | `app/input/GamepadInput.kt`, `MainActivity.kt` | Done · unbuilt |
| Mapping screen with axis auto-detect, per-axis deadzone/expo/invert | `app/input/GamepadMappingScreen.kt` | Done · unbuilt |
| Arming not mappable to a button (safety) | `GamepadInput.kt` | Done |

## 5. Missions and automation

| Item | File(s) | Status |
|---|---|---|
| Upload/download/clear, retries, packet-loss tolerant | `rc/core-proto/src/mission.rs` | Done · tested |
| Current-item tracking | `vehicle.rs` (MISSION_CURRENT), map highlight in `MissionScreen.kt` | Done |
| Resume | `commands.rs::set_current_mission_item` | **Partial** — command exists, no UI button yet |
| Tap-to-add waypoints (alt, hold) | `app/ui/mission/MissionScreen.kt` | Done · unbuilt; per-waypoint speed/camera action editing **Partial** |
| Orbit, corridor, fly-here | `rc/core-mission/src/patterns.rs`, `commands.rs::fly_here` | Done · tested |
| Survey grid: spacing from FOV + overlap, flight time, batteries, photos, camera-limited speed | `rc/core-mission/src/survey.rs`, `energy.rs` | Done · tested |
| Pre-upload validation with reasons (battery, distance, ceiling, terrain, fence, no-fly, structures) | `rc/core-mission/src/validate.rs` | Done · tested |
| "Test in simulator" | `MissionScreen.kt` | Done · unbuilt |

## 6. Geofence and no-fly zones

| Item | File(s) | Status |
|---|---|---|
| Fence protocol (inclusion/exclusion polygons & circles), enforced on drone | `rc/core-proto/src/fence.rs`, `mission.rs` | Done · tested (incl. sim RTL on breach) |
| OurAirports zones, NG extract bundled (67 aerodromes) | `rc/core-mission/src/nofly.rs`, `android/app/src/main/assets/airports/NG.csv` | Done · tested on real data |
| Grid spatial index (O(1) lookup) | `nofly.rs::ZoneIndex` | Done · tested |
| User-editable restricted zones | `GcsCore.add_restricted_circle/polygon` | **Partial** — API done, no editor UI |
| Default ceiling = NCAA 400 ft (122 m), configurable | `rc/core-mission/src/lib.rs`, `settings/AppSettings.kt` | Done |

## 7. Terrain

| Item | File(s) | Status |
|---|---|---|
| Copernicus GLO-30 tile naming/URLs, bbox planning | `rc/core-terrain/src/download.rs` | Done · tested |
| Download manager with resume on poor networks (WorkManager + HTTP Range) | `app/terrain/TerrainDownloadWorker.kt` | Done · unbuilt |
| GeoTIFF ingest → compact `.skt` (LZ4 chunks, lazy LRU) | `ingest.rs`, `tile.rs` | Done · tested |
| Terrain-follow (TERRAIN frame, or densified relative fallback) | `rc/core-terrain/src/follow.rs` | Done · tested; UI toggle **Partial** (API `terrain_follow`, not in editor yet) |
| Route profile chart with low points | `profile.rs`, `app/ui/mission/ProfileChart.kt` | Done · unbuilt chart |
| Answer TERRAIN_REQUEST with TERRAIN_DATA | `rc/core-terrain/src/ardupilot.rs`, wired in `core-android` session | Done · tested |

## 8. Obstacle awareness

| Item | File(s) | Status |
|---|---|---|
| Pre-flight terrain clearance, tall structures, no-fly | `validate.rs` | Done · tested; structure dataset **Partial** (type exists, no data source) |
| 360° radar from OBSTACLE_DISTANCE / DISTANCE_SENSOR | `vehicle.rs`, `app/ui/proximity/ProximityRadar.kt` | Done · tested (Rust + sim proximity) |
| Sound + vibration warnings | `SpokenAlerts.kt` | Done · unbuilt |
| AVOID_* / OA_* / PRX config screen | `app/ui/avoidance/AvoidanceConfig.kt` | Done · unbuilt |
| DJI: keep built-in sensing, per-model capability | `android/app/src/dji/.../DjiVehicleAdapter.kt` | Done · unbuilt |
| No phone-side real-time avoidance | by design | Done |

## 9. Live video

| Item | File(s) | Status |
|---|---|---|
| Discover streams via VIDEO_STREAM_INFORMATION | `session.rs` (requests id 269, `on_video_stream`) | Done |
| RTSP (TCP interleaved) and raw UDP H.264/H.265 (RTP or Annex-B) | `app/video/VideoSources.kt`, `RtpDepacketizer.kt` | Done · tested (depacketizer JVM tests); RTSP unbuilt |
| MediaCodec KEY_LOW_LATENCY, no B-frame buffering, drop stale frames | `app/video/LowLatencyDecoder.kt` | Done · unbuilt |
| SurfaceView output | `app/video/VideoSurface.kt` | Done · unbuilt |
| HUD overlaid, never burned in | `FlightScreen.kt` layering | Done |

## 10. Built-in simulator

| Item | File(s) | Status |
|---|---|---|
| MAVLink vehicle (heartbeat, streams, missions/fences, MANUAL_CONTROL, commands, params) | `rc/core-sim/src/vehicle.rs` | Done · tested |
| Fixed 400 Hz physics on own thread | `physics.rs`, `runner.rs` | Done · tested |
| 6-DOF, quadratic thrust + motor lag, yaw torque, drag, ground effect | `physics.rs` | Done · tested |
| Dryden-style gusts | `wind.rs` | Done · tested |
| Battery sag + capacity | `battery.rs` | Done · tested |
| Sensor noise (GPS drift, compass, baro) | `estimator.rs` | Done · tested (GPS loss scenario) |
| Crash detection (hard landing, flip, terrain/obstacle) | `physics.rs`, `world.rs` | Done · tested (hard landing) |
| Cascaded PID rate→angle→velocity→position | `control.rs`, `pid.rs`, `fc.rs` | Done · tested (hover, wind, missions) |
| Modes Stabilize, AltHold, Loiter, RTL, Land, Auto (+Guided, PosHold) | `fc.rs` | Done · tested |
| Failsafes like ArduPilot defaults | `fc.rs`, `params.rs` | Done · tested (link loss, battery, fence, GPS) |
| Rendering decoupled + interpolated | `runner.rs::RenderBuffer`, `app/ui/sim/SimView.kt` | Done · tested (Rust) / unbuilt (view) |
| Filament 3D, chase/FPV/top-down cameras, lightweight drone model | `app/ui/sim/Sim3DView.kt`, `assets/models/quad.glb` | Done · unbuilt |
| Terrain mesh from DEM with LOD | `app/ui/sim/TerrainMeshBuilder.kt` | **Partial** — builder supports heights + 3-ring LOD; view uses a flat field; ring borders may overlap (needs chunked LOD + skirts) |
| Instanced trees/buildings | `Sim3DView.kt` | **Partial** — separate ModelNodes sharing one asset, not GPU instancing |
| 2D top-down mode for low-end phones | `SimView.kt::Sim2DView`, `rc/core-sim/examples/topdown.rs` | Done (Rust example tested) |
| 60/30 fps cap, thermal headroom drop to 30 | `app/ui/sim/FrameGovernor.kt` | Done · unbuilt |
| Training lessons + scoring + replay + drills | `training.rs`, `app/ui/training/TrainingScreen.kt` | Done · tested (scoring) |
| Connect to ArduPilot SITL over UDP | Connect screen → UDP | Done |

## 11. DJI adapter (flavor `dji`)

| Item | File(s) | Status |
|---|---|---|
| Separate product flavor, never in default build | `android/app/build.gradle.kts`, `src/dji/` | Done |
| Telemetry, virtual stick, waypoints behind the same vehicle interface | `rc/core-android/src/dji_shim.rs`, `src/dji/.../DjiVehicleAdapter.kt`, `DjiWaypoints.kt` | Shim done · tested; adapter unbuilt (needs DJI app key + SDK) |
| Capability matrix, never bypass DJI safety | `DjiVehicleAdapter.kt` KDoc | Done (verify per model) |

## 12. Logs, replay, compliance

| Item | File(s) | Status |
|---|---|---|
| Raw `.tlog` record | `rc/core-proto/src/tlog.rs`, `session.rs`, `compliance/FlightRecorder.kt` (auto on arm) | Done · tested |
| Replay through the same pipeline | `rc/core-link/src/replay.rs` | Done · tested (`core-sim/tests/replay.rs`) |
| Onboard dataflash download (LOG_REQUEST_*) with gap re-requests | `rc/core-proto/src/logs.rs`, `session.rs` | Done · tested (with loss) |
| Flight records → PDF / CSV | `app/compliance/Exports.kt`, `FlightRecords.kt` (Room) | Done · unbuilt |
| Permit storage (NCAA / ONSA) | `FlightRecords.kt`, `ComplianceScreen.kt` | Done · unbuilt |
| Retention 30 days, export-before-delete | `app/compliance/RetentionWorker.kt` | Done · unbuilt |

## 13. Safety UX

| Item | File(s) | Status |
|---|---|---|
| Checklist blocks arming (GPS/HDOP, battery, EKF/compass, failsafes on drone, fence, permit) | `rc/core-proto/src/preflight.rs`, `app/safety/PreflightPanel.kt` | Done · tested (Rust), UI test written |
| Permit: warning only in simulator (policy input, no UI branch) | `preflight.rs::PermitPolicy` | Done · tested |
| Always-visible large RTL/LAND | `FlightScreen.kt` | Done · unbuilt |
| Confirmation for in-air disarm | `FlightScreen.kt`, `commands.rs::force_disarm` | Done · unbuilt |
| Confirmation for fence override | — | **Not done** (no fence-override action exists; ArduPilot fence can be disabled only via params here) |

## 14. Performance and battery

| Item | File(s) | Status |
|---|---|---|
| Foreground service while connected | `app/service/FlightService.kt` | Done · unbuilt |
| Wi-Fi low-latency lock, wake lock, keep screen on | `FlightService.kt`, `MainActivity.kt`, `FlightScreen.kt` | Done · unbuilt |
| No per-frame allocations on hot paths (sticks, render read, serial) | `jni_hot.rs`, `VirtualSticks.kt`, `SimView.kt::RenderReader`, `UsbSerialLink.kt` | Done (USB writer copies once per write — **Partial**) |
| Rust owns high-rate state; Compose reads throttled snapshots | `session.rs`, `CoreRepository.kt` | Done |
| Base APK < 40 MB; 3D assets tiny, terrain on demand | CI size gate in `.github/workflows/android.yml`; models 70 KB; terrain downloaded | Gate written, **not measured yet**. Native lib: 1.9 MB (x86_64 host release build, stripped) — arm64 expected similar |
| Rust release: LTO, 1 CGU, panic=abort, strip | `rust/Cargo.toml` | Done · built |
| R8 + resource shrinking, arm64-v8a only, minSdk 26 | `android/app/build.gradle.kts`, `proguard-rules.pro` | Done · unbuilt |
| Uncompressed, page-aligned .so | `build.gradle.kts` (`useLegacyPackaging = false`) | Done · unbuilt |
