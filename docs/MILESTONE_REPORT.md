# Milestone report

Produced in one session against the build brief (`docs/BUILD_PROMPT.md`). The brief asked for
milestone-by-milestone work; this delivery contains the full project structure for all seven
milestones, with Milestone 1 (Rust core + simulator + tests) complete and verified, and the
Android/CI parts written but not yet built.

## What was built

* **Rust workspace** (≈10 k lines, 6 crates): MAVLink 2 codec with signing and resync; session
  with stream plan, heartbeat, link-loss detection, auto-reconnect state, stick scheduling,
  mission/fence/rally transfers, TERRAIN_DATA, dataflash download, tlog record/replay; survey,
  patterns, energy, OurAirports no-fly index, validation; Copernicus terrain pipeline; full
  simulator (physics, wind, battery, sensors, cascaded PID, modes, failsafes, MAVLink vehicle,
  real-time runner, training scoring); UniFFI API, JNI hot paths, DJI shim.
* **Android app** (≈4 k lines Kotlin): connect (UDP/TCP/USB/Bluetooth/simulator/replay/DJI),
  flight screen (single-Canvas HUD, sticks, radar, RTL/LAND, swipe-to-arm, hold-to-confirm,
  checklist), gamepad + mapping, mission planner on MapLibre (waypoints, survey, corridor,
  orbit, fence, fly-here, validation, profile chart, offline areas, test-in-simulator), terrain
  downloader, 3D/2D simulator views with frame governor, training, logs/replay/dataflash,
  permits/records/PDF/CSV/retention, settings (controller, safety limits, avoidance params,
  signing), spoken alerts, foreground service with Wi-Fi low-latency lock; DJI flavor adapter.
* **Tests and CI**: shared JSON scenarios, Rust scenario runner, pymavlink SITL runner,
  GitHub Actions for Rust, ArduPilot SITL, Android build/size gate/UI tests, DJI flavor.
* **Data/assets**: Nigeria OurAirports extract (67 aerodromes), generated glTF models
  (`tools/make_models.py`).

## What was verified (commands run, results)

| Command | Result |
|---|---|
| `cd rust && cargo fmt --all -- --check` | clean |
| `RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `RUSTFLAGS="-D warnings" cargo test --workspace` | 65 passed, 0 failed |
| `cargo run -p core-sim --example topdown --release` | 130 s mission flown, landed 0.9 m from home, no crash (`docs/img/topdown.svg`) |
| `cargo run -p core-android --features bindgen --bin uniffi-bindgen -- generate --library target/debug/libskyline_core.so --language kotlin` | 6,361-line Kotlin binding generated; every GcsCore method the app calls cross-checked against it |
| kotlinc 2.0.21 + JUnit 4: `StickShapingTest`, `RtpDepacketizerTest` | 8 passed |
| `./sim-tests/sitl/local_check.sh` (pymavlink runner vs simulator over UDP) | 6/6 PASS |
| `python3 tools/make_models.py` + structural glb check | valid glTF 2.0 binaries |

## Not verified, and why

| Item | Why | How it gets verified |
|---|---|---|
| Android compile, Compose UI tests, APK size | no Android SDK; Google Maven blocked in this environment | `.github/workflows/android.yml` |
| ArduPilot SITL scenarios | building ArduPilot was not possible in this environment | `.github/workflows/sitl.yml` |
| arm64 cross-compile of the Rust core | no NDK here | CI job `android-native` |
| Dependency versions in `libs.versions.toml` | could not resolve against Google Maven | first Gradle sync |
| DJI adapter | needs DJI app key, SDK download and an aircraft | `dji-flavor` CI job + bench test |
| USB/Bluetooth/video on real hardware | no hardware | bench test plan in ROADMAP |

## Next

See [ROADMAP.md](ROADMAP.md): run CI and fix the first Android/SITL findings, measure APK size,
bench-test radios and video, then close the *Partial* items in OPTIMIZATIONS.md.
