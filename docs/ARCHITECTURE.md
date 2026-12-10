# Architecture

Skyline GCS is a thin Kotlin/Compose UI on top of a Rust core. Everything that must be fast,
deterministic or testable without a phone — MAVLink, vehicle state, missions, validation,
terrain, and the whole flight simulator — lives in Rust and is tested on every commit.

```
┌───────────────────────────── Android app (Kotlin, Jetpack Compose) ─────────────────────────────┐
│ Connect · Fly (HUD, sticks, radar, video/sim view) · Plan (MapLibre) · Train · Logs · Permits   │
│        ▲ StateFlow<VehicleSnapshot> ≤30 Hz          │ commands (UniFFI)    │ sticks/bytes (JNI)  │
└────────┼────────────────────────────────────────────┼──────────────────────┼─────────────────────┘
         │                                  libskyline_core.so (core-android)│
┌────────┴────────────────────────────────────────────▼──────────────────────▼─────────────────────┐
│ core-link  Session (tokio task per vehicle): codec ▸ VehicleState ▸ snapshots ▸ alerts          │
│            heartbeat 1 Hz · stream rates · MANUAL_CONTROL 50/10 Hz · mission/fence/rally         │
│            transfers · TERRAIN_DATA · dataflash logs · .tlog · signing                           │
│            Links: UDP · TCP · byte bridge (USB serial, Bluetooth SPP, DJI shim) · internal · replay│
│ core-proto MAVLink 2 codec+signing · mission protocol state machines · fences · preflight · tlog │
│ core-mission survey grid · patterns · energy · OurAirports/no-fly index · validation             │
│ core-terrain Copernicus GLO-30 ingest · .skt tiles (LZ4) · sampling · profile · follow · AP terrain│
│ core-sim   400 Hz 6-DOF physics · wind · battery · sensors · cascaded PID FC · failsafes ·       │
│            MAVLink vehicle · real-time runner + render interpolation · training scoring          │
└─────────────────────────────────────────────────────────────────────────────────────────────────┘
                         ▲ internal link (same bytes as a radio)            ▲ UDP/TCP/USB/BT
                    built-in simulator                         real drone / ArduPilot SITL
```

## The one rule that shapes everything

**The simulator is a MAVLink vehicle.** `connect_sim` opens an in-process link
(`core_link::internal_pair`) and starts `core_sim::SimVehicle` on the far end. The session,
codec, mission uploader, checklist, HUD, alerts and logs are byte-for-byte the same code that
talks to a real drone. There are no `if (simulator)` branches in UI or mission logic. The only
place the link type matters is a *policy input*: the permit check is `Required` on real links
and `WarnOnly` on simulated ones (`core-proto/src/preflight.rs`, chosen in
`core-android/src/lib.rs::preflight`).

The DJI flavor follows the same rule in reverse: `DjiShim` turns DJI MSDK telemetry into
MAVLink and pushes it into a normal session, so DJI aircraft also need no UI branches.

## Threads

| Thread | Owner | Work |
|---|---|---|
| main (UI) | Android | Compose; reads `StateFlow` snapshots; never parses MAVLink |
| `gcs-io` ×2 | tokio (Rust) | sessions, codecs, UDP/TCP I/O, transfers |
| `sim-physics` | Rust | 400 Hz fixed-step physics + flight controller (simulator only) |
| `usb-rx` / `usb-tx`, `bt-rx` / `bt-tx` | Kotlin | blocking device I/O, bytes handed to Rust via direct ByteBuffers |
| `video-decode`, `video-udp`/`video-rtsp` | Kotlin | RTP depacketizing + MediaCodec |
| Choreographer | Android | per-frame stick sampling (1 JNI call) and sim render reads |

## Data flow for one telemetry message

1. Bytes arrive (UDP datagram, USB read, internal channel) → `LinkIo.rx` (pooled buffer).
2. `Session::on_bytes` → `Codec::decode` (streaming framer, CRC, signature check).
3. `VehicleState::apply` updates the latest state and raises edge-triggered `Alert`s.
4. Every 33 ms, if anything changed, one `Snapshot` (`Copy`) goes to the listener →
   UniFFI → `CoreRepository._snapshot.value = …` → Compose recomposes once.

## Control plane vs hot paths

* **UniFFI** (`core-android/src/lib.rs`, generated Kotlin in `uniffi.skyline_core`): connect,
  modes, missions, survey, validation, terrain, simulator control, training, logs.
* **Raw JNI** (`core-android/src/jni_hot.rs`, `NativeBridge.kt`):
  `setSticks` (one atomic store), `pushSerial`/`popSerial` (direct buffers),
  `fillRender` (15 floats into a direct buffer for the 3D/2D view).

## Repository map

| Path | What |
|---|---|
| `rust/crates/core-proto` | wire protocol and pure state machines |
| `rust/crates/core-link` | transports, session, link quality, stick slot, replay |
| `rust/crates/core-mission` | planning and validation |
| `rust/crates/core-terrain` | DEM storage and terrain services |
| `rust/crates/core-sim` | simulator, harness, examples (`topdown`, `udp_vehicle`) |
| `rust/crates/core-android` | UniFFI API, JNI hot paths, DJI shim |
| `android/app/src/main` | the app (standard flavor) |
| `android/app/src/dji` | DJI MSDK V5 adapter (flavor `dji`) |
| `sim-tests/scenarios` | JSON scenarios shared by built-in sim and ArduPilot SITL |
| `sim-tests/sitl` | pymavlink runner + SITL/local launch scripts |
| `tools/make_models.py` | generates the tiny glTF models |
