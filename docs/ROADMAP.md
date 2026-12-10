# Roadmap

| # | Milestone | State |
|---|---|---|
| 1 | Rust workspace: core-proto, core-link (UDP + internal), core-sim physics + FC as MAVLink vehicle, 2D top-down debug view, tests, SITL CI | **Done.** Rust verified (65 tests). SITL workflow written, first CI run pending. |
| 2 | Android shell: connect screen, HUD, virtual controller, gamepad, arm/takeoff/land/RTL, checklist, foreground service, USB serial + Bluetooth | Code complete, **not yet compiled** |
| 3 | Maps (MapLibre offline), waypoints, survey, fences, no-fly zones, validation | Rust done + tested; UI code complete, not compiled |
| 4 | Terrain (download manager, follow, TERRAIN_DATA), proximity radar, avoidance config | Rust done + tested; UI/worker not compiled |
| 5 | Filament 3D view, wind/battery realism, training mode with scoring and replay | Physics/scoring/replay done + tested; 3D view not compiled; DEM terrain mesh partial |
| 6 | Live video, logs + replay, compliance exports, retention | Depacketizer tested; rest not compiled |
| 7 | DJI flavor adapter | Shim tested; adapter needs DJI key + hardware |

## Next steps, in order

1. Run CI once (rust, sitl, android). Fix whatever the first Android compile and the first
   ArduPilot SITL run report — expect small API mismatches in MapLibre/SceneView/DJI calls,
   and possibly scenario timing on real firmware (e.g. ArduPilot's arming checks and EKF
   settling, which the runner already retries for 90 s).
2. Measure the release APK against the 40 MB budget; measure cold start on a ~₦100k phone.
3. Bench-test on hardware without propellers: SiK radio over USB, HC-05 over Bluetooth,
   gamepad, video from a companion computer (`udp://:5600`).
4. Close the partial items in OPTIMIZATIONS.md:
   * mission editor: per-waypoint speed and camera actions, resume button, terrain-follow toggle
   * restricted-zone editor UI; tall-structure dataset (user-marked masts first)
   * DEM-driven terrain mesh in the 3D view with chunked LOD + skirts; GPU instancing for trees
   * per-vehicle signing keys stored in Android Keystore
5. Field test with an NCAA-permitted operator, in the simulator first, then visual-line-of-sight.

## Known limitations

* The simulator's estimator is a complementary filter, not EKF3; use SITL for tuning.
* Video: H.264/H.265 only (no MJPEG); RTSP over TCP interleaved only.
* Single vehicle per session (no swarms).
* Regulatory content (ceiling default, airport radii) is a planning aid, not legal advice — see
  REGULATORY.md.
