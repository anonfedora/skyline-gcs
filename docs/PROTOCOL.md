# Protocol

MAVLink 2 via the Rust `mavlink` crate 0.21 (`ardupilotmega` dialect, which includes `common`),
with `mav2-message-extensions` (needed for `mission_type` on fence/rally transfers) and
`mav2-message-signing`.

## Identity

GCS system id **255**, component **190** (MAV_COMP_ID_MISSIONPLANNER). Vehicle assumed system
1 component 1; the session locks onto the first non-GCS heartbeat from component 1 and ignores
other systems (single-vehicle sessions).

## Framing and resync (`core-proto/src/codec.rs`)

`Framer` accepts arbitrary byte chunks (serial reads, datagrams). It finds STX (0xFD/0xFE),
computes the frame length (including the 13-byte signature when `incompat_flags & 1`), and
rejects v2 headers with unknown incompatibility bits immediately (a false STX inside payload).
Frames that fail CRC/parse are rejected one byte past their STX, so a corrupt byte costs at
most one frame. Tested with split chunks, leading garbage and fake STX bytes.

## Signing

`signing_key_from_passphrase(p) = SHA-256(p)` — the MAVProxy / Mission Planner convention, so a
key set here matches one set with `signing setup <passphrase>` in MAVProxy. Once enabled with
`allow_unsigned = false`, unsigned and wrongly signed frames are dropped (tested). The pairing UI
is Settings → Link security.

## Streams (`core-proto/src/streams.rs`)

Requested with `MAV_CMD_SET_MESSAGE_INTERVAL` on every (re)connect:

| Message | Hz |
|---|---|
| ATTITUDE (30) | 15 |
| GLOBAL_POSITION_INT (33), VFR_HUD (74) | 5 |
| SYS_STATUS (1), GPS_RAW_INT (24) | 2 |
| BATTERY_STATUS (147), EKF_STATUS_REPORT (193), MISSION_CURRENT (42) | 1 |
| OBSTACLE_DISTANCE (330) | 10 |
| DISTANCE_SENSOR (132) | 5 |
| TERRAIN_REPORT (136) | 0.2 |

`plan_for_link(loss)` halves everything except attitude when packet loss exceeds 15 %
(Settings → low-bandwidth). Also requested once: HOME_POSITION (242), AUTOPILOT_VERSION (148),
VIDEO_STREAM_INFORMATION (269, all streams) via `MAV_CMD_REQUEST_MESSAGE`.

## Heartbeat and link loss

GCS heartbeat 1 Hz. The session declares link lost after 3 s without a vehicle heartbeat
(`LINK_TIMEOUT_MS`), emits `Alert::LinkLost`, and when heartbeats return re-runs the connect
sequence (streams, home, fence verification) while keeping the mission cache — auto-reconnect.
The *drone* decides what happens on link loss (FS_GCS_ENABLE / FS_GCS_TIMEOUT).

## MANUAL_CONTROL

x = pitch (forward +), y = roll (right +), z = throttle 0..1000, r = yaw, ±1000 range. Sent
**latest value only** at 50 Hz while sticks moved in the last 250 ms, 10 Hz keep-alive
otherwise, and only while the controller screen is active (`core-link/src/manual.rs`).

## Mission protocol (`core-proto/src/mission.rs`)

Upload: `MISSION_COUNT` → vehicle `MISSION_REQUEST_INT(seq)` → `MISSION_ITEM_INT` → … →
`MISSION_ACK`. Download: `MISSION_REQUEST_LIST` → `MISSION_COUNT` → `MISSION_REQUEST_INT` …
→ GCS `MISSION_ACK`. Clear: `MISSION_CLEAR_ALL`. Timeouts 1.5 s, 5 retries; legacy
`MISSION_REQUEST` is answered with `MISSION_ITEM_INT`. The same machines handle mission, fence
(`MAV_MISSION_TYPE_FENCE`) and rally types. `MissionServer` is the vehicle side (used by the
simulator and DJI shim). Tested: round trip, every-3rd-message loss, type isolation, timeout.

Frames: relative-altitude items use `MAV_FRAME_GLOBAL_RELATIVE_ALT`, terrain-following items
`MAV_FRAME_GLOBAL_TERRAIN_ALT` (the non-`_INT` names; the `_INT` aliases are deprecated).

## Fences

Inclusion/exclusion polygons (`MAV_CMD_NAV_FENCE_POLYGON_VERTEX_*`, param1 = vertex count) and
circles (`MAV_CMD_NAV_FENCE_CIRCLE_*`, param1 = radius). Altitude ceiling is the onboard
`FENCE_ALT_MAX` parameter. Rally points: `MAV_CMD_NAV_RALLY_POINT`.

## Terrain (`core-terrain/src/ardupilot.rs`)

`TERRAIN_REQUEST{lat, lon, grid_spacing, mask}`: each set bit `b` of the 56-bit mask is a 4×4
block at grid offset `(b / 8) * 4` north, `(b % 8) * 4` east. One `TERRAIN_DATA` per bit, at
most 8 per request (radio bandwidth). Matches AP_Terrain and MAVProxy.

## Commands used

ARM/DISARM (`MAV_CMD_COMPONENT_ARM_DISARM`, force magic 21196 only for confirmed in-air stop),
`NAV_TAKEOFF`, `DO_SET_MODE` (custom mode per autopilot — `core-proto/src/modes.rs` maps
ArduCopter and PX4), `MISSION_START`, `DO_SET_MISSION_CURRENT`, `DO_REPOSITION` (fly here,
COMMAND_INT), `SET_MESSAGE_INTERVAL`, `REQUEST_MESSAGE`, `PARAM_*`, `LOG_REQUEST_*`.

## .tlog

8-byte big-endian UNIX µs timestamp + raw frame, per frame (Mission Planner/MAVProxy format).
Replays go through `core-link/src/replay.rs` → a normal session (tested end-to-end).
