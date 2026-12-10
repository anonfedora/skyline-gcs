#!/usr/bin/env bash
# (Re)start the built-in simulator UDP vehicle; used by local_check.sh between scenarios.
if [ -s "$PIDFILE" ]; then kill "$(cat "$PIDFILE")" 2>/dev/null || true; sleep 0.3; fi
"$BIN" 127.0.0.1:5770 "$SPEED" > /dev/null 2>&1 &
echo $! > "$PIDFILE"
sleep 0.5
