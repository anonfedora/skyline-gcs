#!/usr/bin/env python3
"""Run sim-tests/scenarios/*.json against a MAVLink vehicle (ArduPilot SITL in CI).

    # ArduPilot SITL (CI): sim_vehicle.py -v ArduCopter --no-mavproxy -w --speedup 5 &
    python3 sim-tests/sitl/run_scenarios.py --connect tcp:127.0.0.1:5760 --speedup 5

    # Built-in Skyline simulator over UDP (developer check of this runner):
    cargo run -p core-sim --example udp_vehicle --release -- 127.0.0.1:5770 5 &
    python3 sim-tests/sitl/run_scenarios.py --connect udpout:127.0.0.1:5770 --speedup 5

Same scenario semantics as rust/crates/core-sim/tests/scenarios.rs. Faults use ArduPilot SITL
parameters (SIM_GPS1_ENABLE / SIM_GPS_DISABLE, SIM_BATT_VOLTAGE), which the built-in
simulator also implements.
"""
import argparse
import glob
import json
import math
import os
import sys
import time

from pymavlink import mavutil
from pymavlink.dialects.v20 import ardupilotmega as apm

COPTER_MODES = {"STABILIZE": 0, "ALT_HOLD": 2, "AUTO": 3, "GUIDED": 4, "LOITER": 5, "RTL": 6, "LAND": 9, "POSHOLD": 16}
MODE_NAMES = {v: k for k, v in COPTER_MODES.items()}
EARTH = 6371008.8


def offset(lat, lon, north, east):
    return lat + math.degrees(north / EARTH), lon + math.degrees(east / (EARTH * math.cos(math.radians(lat))))


def dist(a, b):
    dn = math.radians(b[0] - a[0]) * EARTH
    de = math.radians(b[1] - a[1]) * EARTH * math.cos(math.radians(a[0]))
    return math.hypot(dn, de)


class Vehicle:
    def __init__(self, url, speedup):
        self.m = mavutil.mavlink_connection(url, source_system=255, source_component=190, dialect="ardupilotmega")
        self.speedup = speedup
        self.state = {"mode": None, "armed": False, "alt": 0.0, "pos": None, "seq": 0, "reached": set(), "texts": []}
        self.home = None
        self.heartbeat = True
        self.sticks = None
        self._last_hb = 0
        self._last_sticks = 0

    def pump(self, seconds):
        end = time.time() + seconds / self.speedup
        while time.time() < end:
            now = time.time()
            if self.heartbeat and now - self._last_hb > 1.0 / self.speedup:
                self._last_hb = now
                self.m.mav.heartbeat_send(apm.MAV_TYPE_GCS, apm.MAV_AUTOPILOT_INVALID, 0, 0, apm.MAV_STATE_ACTIVE)
            if self.sticks and now - self._last_sticks > 0.1 / self.speedup:
                self._last_sticks = now
                self.m.mav.manual_control_send(self.m.target_system or 1, *self.sticks, 0)
            msg = self.m.recv_match(blocking=True, timeout=0.02)
            if msg is None:
                continue
            t = msg.get_type()
            if t == "HEARTBEAT" and msg.type != apm.MAV_TYPE_GCS:
                self.state["mode"] = MODE_NAMES.get(msg.custom_mode, str(msg.custom_mode))
                self.state["armed"] = bool(msg.base_mode & apm.MAV_MODE_FLAG_SAFETY_ARMED)
            elif t == "GLOBAL_POSITION_INT":
                self.state["alt"] = msg.relative_alt / 1000.0
                self.state["pos"] = (msg.lat * 1e-7, msg.lon * 1e-7)
                if self.home is None and msg.lat != 0:
                    self.home = self.state["pos"]
            elif t == "HOME_POSITION":
                self.home = (msg.latitude * 1e-7, msg.longitude * 1e-7)
            elif t == "MISSION_CURRENT":
                self.state["seq"] = msg.seq
            elif t == "MISSION_ITEM_REACHED":
                self.state["reached"].add(msg.seq)
            elif t == "STATUSTEXT":
                self.state["texts"].append(msg.text)

    def wait(self, cond, timeout):
        end = time.time() + timeout / self.speedup
        while time.time() < end:
            self.pump(0.2)
            if cond():
                return True
        return False

    def cmd(self, command, *p):
        p = list(p) + [0] * (7 - len(p))
        self.m.mav.command_long_send(self.m.target_system or 1, 1, command, 0, *p)
        self.pump(0.3)

    def set_mode(self, name):
        self.cmd(apm.MAV_CMD_DO_SET_MODE, apm.MAV_MODE_FLAG_CUSTOM_MODE_ENABLED, COPTER_MODES[name])

    def set_param(self, name, value):
        self.m.mav.param_set_send(self.m.target_system or 1, 1, name.encode(), float(value), apm.MAV_PARAM_TYPE_REAL32)
        self.pump(0.3)

    def upload(self, mission_type, items):
        """MAVLink mission protocol (COUNT -> REQUEST_INT/ITEM_INT -> ACK) with retries."""
        ts = self.m.target_system or 1
        self.m.mav.mission_count_send(ts, 1, len(items), mission_type)
        deadline = time.time() + 30
        while time.time() < deadline:
            msg = self.m.recv_match(type=["MISSION_REQUEST_INT", "MISSION_REQUEST", "MISSION_ACK"], blocking=True, timeout=1.5)
            if msg is None:
                self.m.mav.mission_count_send(ts, 1, len(items), mission_type)
                continue
            if getattr(msg, "mission_type", 0) != mission_type:
                continue
            if msg.get_type() == "MISSION_ACK":
                return msg.type == apm.MAV_MISSION_ACCEPTED
            it = items[msg.seq]
            self.m.mav.mission_item_int_send(ts, 1, msg.seq, it["frame"], it["cmd"], 0, 1, *it["p"], it["x"], it["y"], it["z"], mission_type)
        return False


def item(cmd, frame=apm.MAV_FRAME_GLOBAL_RELATIVE_ALT, p=(0, 0, 0, 0), lat=0.0, lon=0.0, z=0.0):
    return {"cmd": cmd, "frame": frame, "p": list(p), "x": int(lat * 1e7), "y": int(lon * 1e7), "z": z}


def build_mission(home, spec):
    out = [item(apm.MAV_CMD_NAV_WAYPOINT, apm.MAV_FRAME_GLOBAL, lat=home[0], lon=home[1])]
    for s in spec:
        c = s["cmd"]
        if c == "takeoff":
            out.append(item(apm.MAV_CMD_NAV_TAKEOFF, z=s["alt"]))
        elif c == "speed":
            out.append(item(apm.MAV_CMD_DO_CHANGE_SPEED, apm.MAV_FRAME_MISSION, p=(1, s["ms"], -1, 0)))
        elif c == "waypoint":
            la, lo = offset(home[0], home[1], s["north"], s["east"])
            out.append(item(apm.MAV_CMD_NAV_WAYPOINT, p=(s.get("hold", 0), 0, 0, float("nan")), lat=la, lon=lo, z=s["alt"]))
        elif c == "rtl":
            out.append(item(apm.MAV_CMD_NAV_RETURN_TO_LAUNCH, apm.MAV_FRAME_MISSION))
        elif c == "land":
            out.append(item(apm.MAV_CMD_NAV_LAND))
    return out


def fence_circle(home, radius):
    return [item(apm.MAV_CMD_NAV_FENCE_CIRCLE_INCLUSION, apm.MAV_FRAME_GLOBAL, p=(radius, 0, 0, 0), lat=home[0], lon=home[1])]


def run(v, sc):
    s = v.state
    for step in sc["steps"]:
        if "do" in step:
            d = step["do"]
            if d == "mode":
                v.set_mode(step["mode"])
            elif d == "arm":
                # Real ArduPilot refuses to arm until EKF/GPS settle after boot: retry for 90 s.
                for _ in range(45):
                    v.cmd(apm.MAV_CMD_COMPONENT_ARM_DISARM, 1)
                    if v.wait(lambda: s["armed"], 2):
                        break
                else:
                    return f"arm refused: {s['texts'][-5:]}"
            elif d == "takeoff":
                v.cmd(apm.MAV_CMD_NAV_TAKEOFF, 0, 0, 0, float("nan"), float("nan"), float("nan"), step["alt"])
            elif d == "upload":
                if not v.upload(apm.MAV_MISSION_TYPE_MISSION, build_mission(v.home, sc["mission"])):
                    return "mission upload failed"
            elif d == "upload_fence":
                if not v.upload(apm.MAV_MISSION_TYPE_FENCE, fence_circle(v.home, sc["fence"]["inclusion_circle_m"])):
                    return "fence upload failed"
            elif d == "mission_start":
                v.cmd(apm.MAV_CMD_MISSION_START)
            elif d == "fly_to":
                la, lo = offset(v.home[0], v.home[1], step["north"], step["east"])
                v.m.mav.command_int_send(v.m.target_system or 1, 1, apm.MAV_FRAME_GLOBAL_RELATIVE_ALT, apm.MAV_CMD_DO_REPOSITION,
                                         0, 0, -1, 1, 0, float("nan"), int(la * 1e7), int(lo * 1e7), step["alt"])
            elif d == "gcs_heartbeat":
                v.heartbeat = step["on"]
            elif d == "set_param":
                v.set_param(step["name"], step["value"])
            elif d == "sticks":
                v.sticks = (step["x"], step["y"], step["z"], step["r"])
            elif d == "fault":
                if step.get("gps"):
                    v.set_param("SIM_GPS1_ENABLE", 0)  # ArduPilot >= 4.6
                    v.set_param("SIM_GPS_DISABLE", 1)  # older ArduPilot / built-in sim
                if "battery_soc" in step:
                    v.set_param("SIM_BATT_VOLTAGE", 13.6)  # below BATT_LOW_VOLT 14.0 on a 4S profile
            v.pump(0.2)
        elif "wait" in step:
            w, to = step["wait"], step.get("timeout", 30)
            if w == "seconds":
                v.pump(step["value"])
                ok = True
            elif w == "alt_above":
                ok = v.wait(lambda: s["alt"] > step["value"], to)
            elif w == "mode":
                ok = v.wait(lambda: s["mode"] == step["value"], to)
            elif w == "mode_in":
                ok = v.wait(lambda: s["mode"] in step["values"], to)
            elif w == "disarmed":
                ok = v.wait(lambda: not s["armed"], to)
            elif w == "reached":
                ok = v.wait(lambda: step["seq"] in s["reached"] or s["seq"] > step["seq"], to)
            else:
                return f"unknown wait {w}"
            if not ok:
                return f"timeout waiting {step} (mode={s['mode']} alt={s['alt']:.1f} armed={s['armed']})"
        elif "assert" in step:
            a = step["assert"]
            if a == "alt_near":
                ok = abs(s["alt"] - step["value"]) <= step["tol"]
            elif a == "dist_home_below":
                ok = s["pos"] is not None and dist(v.home, s["pos"]) < step["value"]
            elif a == "not_crashed":
                ok = not any(t.lower().startswith("crash") for t in s["texts"])
            else:
                return f"unknown assert {a}"
            if not ok:
                return f"assert failed {step} (alt={s['alt']:.1f} pos={s['pos']} home={v.home})"
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--connect", default="tcp:127.0.0.1:5760")
    ap.add_argument("--speedup", type=float, default=1.0)
    ap.add_argument("--scenarios", default=os.path.join(os.path.dirname(__file__), "..", "scenarios"))
    ap.add_argument("--only", default=None)
    ap.add_argument("--reboot-cmd", default=None, help="shell command to restart the vehicle between scenarios")
    args = ap.parse_args()
    failures = []
    for path in sorted(glob.glob(os.path.join(args.scenarios, "*.json"))):
        sc = json.load(open(path))
        if args.only and args.only not in sc["name"]:
            continue
        if args.reboot_cmd:
            os.system(args.reboot_cmd)
        v = Vehicle(args.connect, args.speedup)
        v.m.wait_heartbeat(timeout=60)
        v.m.mav.request_data_stream_send(v.m.target_system, 1, apm.MAV_DATA_STREAM_ALL, 5, 1)
        for mid, hz in [(33, 5), (42, 2), (0, 1)]:
            v.cmd(apm.MAV_CMD_SET_MESSAGE_INTERVAL, mid, 1e6 / hz)
        v.cmd(apm.MAV_CMD_REQUEST_MESSAGE, 242)
        if not v.wait(lambda: v.home is not None and v.state["pos"] is not None, 60):
            failures.append(f"{sc['name']}: no position/home")
            continue
        # Wait for EKF/GPS to be ready to arm (SITL takes ~20-40 s after boot).
        v.pump(5)
        err = run(v, sc)
        print(("PASS " if err is None else "FAIL ") + sc["name"] + ("" if err is None else f": {err}"), flush=True)
        if err:
            failures.append(f"{sc['name']}: {err}")
        v.m.close()
    if failures:
        print("\n".join(failures))
        sys.exit(1)


if __name__ == "__main__":
    main()
