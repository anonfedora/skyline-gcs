#!/usr/bin/env bash
# (Re)start headless ArduPilot Copter SITL with a wiped EEPROM; used between scenarios in CI.
# Env: ARDUPILOT (checkout dir), SPEEDUP (default 5), PIDFILE.
set -e
ARDUPILOT="${ARDUPILOT:-$HOME/ardupilot}"
SPEEDUP="${SPEEDUP:-5}"
PIDFILE="${PIDFILE:-/tmp/sitl.pid}"
if [ -s "$PIDFILE" ]; then kill "$(cat "$PIDFILE")" 2>/dev/null || true; sleep 1; fi
cd "$ARDUPILOT"
# Abuja home, 476 m MSL. -w wipes parameters so every scenario starts from defaults.
build/sitl/bin/arducopter --model + --speedup "$SPEEDUP" -w -I0 \
  --defaults Tools/autotest/default_params/copter.parm \
  --home 9.0579,7.4951,476,0 > /tmp/sitl.log 2>&1 &
echo $! > "$PIDFILE"
sleep 3
