#!/usr/bin/env bash
# Exercise run_scenarios.py against the built-in simulator over UDP (no ArduPilot needed).
# A fresh vehicle process is started for each scenario (faults like GPS loss must not leak).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="$ROOT/rust/target/release/examples/udp_vehicle"
SPEED="${SPEED:-8}"
PIDFILE="$(mktemp)"
(cd "$ROOT/rust" && cargo build -q -p core-sim --example udp_vehicle --release)
export BIN SPEED PIDFILE
trap 'kill "$(cat "$PIDFILE")" 2>/dev/null || true; rm -f "$PIDFILE"' EXIT
python3 "$ROOT/sim-tests/sitl/run_scenarios.py" --connect udpout:127.0.0.1:5770 --speedup "$SPEED" --reboot-cmd "$ROOT/sim-tests/sitl/restart_local.sh" "$@"
