# Building

## Prerequisites

| Tool | Version | Notes |
|---|---|---|
| Rust | stable ≥ 1.88 (developed on 1.97) | `rustup target add aarch64-linux-android` |
| cargo-ndk | latest | `cargo install cargo-ndk` |
| Android Studio | current stable | SDK 36, NDK r27+ (`ANDROID_NDK_HOME`) |
| JDK | 17 | |
| Python 3 + pymavlink | for SITL scenarios | `pip install pymavlink` |

## Rust core (any OS)

```sh
cd rust
cargo test --workspace            # 65 tests incl. 6 simulator scenarios and tlog replay
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p core-sim --example topdown --release -- topdown.svg   # 2D debug flight
cargo run -p core-sim --example udp_vehicle --release -- 0.0.0.0:14550   # sim for QGC/MAVProxy
```

## Android

```sh
cd android
gradle wrapper --gradle-version 8.14.3   # once: creates gradlew + wrapper jar
./gradlew assembleStandardDebug          # builds Rust via cargo-ndk + generates UniFFI bindings
./gradlew testStandardDebugUnitTest      # JVM unit tests
./gradlew connectedStandardDebugAndroidTest   # Compose UI tests on a device/emulator
```

What `preBuild` does (`android/app/build.gradle.kts`):

1. `cargoNdk`: `cargo ndk -t arm64-v8a --platform 26 build -p core-android --release` into
   `build/rustJniLibs` (packaged as `libskyline_core.so`).
2. `uniffiBindings`: builds the host debug library and runs
   `uniffi-bindgen generate --library target/debug/libskyline_core.so --language kotlin`.
   **The release library is stripped, which removes the metadata UniFFI reads**, so bindings are
   always generated from the unstripped host build. Bindings are platform-independent.

A snapshot of the generated bindings is in `android/app/uniffi-bindings-snapshot/` for browsing
(not on the source path).

### DJI flavor

Register at developer.dji.com, create an app with package `com.skyline.gcs.dji`, then:

```sh
./gradlew assembleDjiRelease -PDJI_APP_KEY=your_key
```

Check `libs.versions.toml` → `djiSdk` against DJI's current MSDK V5 release and model list.

### Release signing

`./gradlew assembleStandardRelease` is signed with the debug key unless `android/keystore.properties`
exists — both it and `android/keystore/` are gitignored, so each checkout needs its own (or a copy
of the project's real one, handled out of band, never committed).

Generate one once:

```sh
keytool -genkeypair -v -keystore android/keystore/release.jks -alias skyline-gcs \
  -keyalg RSA -keysize 2048 -validity 10000 \
  -dname "CN=Skyline GCS, OU=Engineering, O=Skyline GCS, L=Kaduna, ST=Kaduna State, C=NG"
```

then `android/keystore.properties`:

```properties
storeFile=keystore/release.jks
storePassword=...
keyAlias=skyline-gcs
keyPassword=...
```

**Back up `android/keystore/release.jks` and the passwords somewhere durable, off this machine.**
Every update to an already-installed/published app must be signed with the *same* key — lose it
and there is no recovery; the only way forward is a new application ID with no upgrade path from
the old installs.

### Dependency versions

`android/gradle/libs.versions.toml` pins versions current to the best of our knowledge at
creation time. They were **not resolved** in the environment that produced this repo (Google
Maven was unreachable). On first open, let Android Studio sync and bump anything it flags.

## What was verified where

| Part | Verified by |
|---|---|
| Rust workspace | `cargo test`, `clippy -D warnings`, `fmt --check` — run, all passing |
| UniFFI Kotlin generation | run; 6.4 k lines generated, every API name the app uses checked against it |
| Pure Kotlin (stick shaping, RTP depacketizer, NAL utils) | compiled with kotlinc 2.0.21, 8 JUnit tests passing |
| pymavlink scenario runner | run against the built-in simulator over UDP, 6/6 scenarios passing |
| Android app (Compose, MapLibre, Filament, MediaCodec, Room, WorkManager) | **not compiled** — no Android SDK available |
| ArduPilot SITL job | **not run** — workflow written; first CI run will validate |
| arm64 cross-compile | **not run** — CI job `android-native` does it |
