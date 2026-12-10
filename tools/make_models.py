#!/usr/bin/env python3
"""Generate the simulator's tiny glTF models (no external tools, stdlib only).

    python3 tools/make_models.py android/app/src/main/assets/models

quad.glb : body + 4 arms + 4 rotor discs + nose marker (~60 kB, ~570 triangles, vertex colours)
tree.glb : trunk + 2 cones (unit height, scaled in-app)
"""
import json
import math
import struct
import sys
from pathlib import Path


def box(cx, cy, cz, sx, sy, sz, col):
    hx, hy, hz = sx / 2, sy / 2, sz / 2
    faces = [((1, 0, 0), [(1, -1, -1), (1, 1, -1), (1, 1, 1), (1, -1, 1)]),
             ((-1, 0, 0), [(-1, -1, 1), (-1, 1, 1), (-1, 1, -1), (-1, -1, -1)]),
             ((0, 1, 0), [(-1, 1, -1), (-1, 1, 1), (1, 1, 1), (1, 1, -1)]),
             ((0, -1, 0), [(-1, -1, 1), (-1, -1, -1), (1, -1, -1), (1, -1, 1)]),
             ((0, 0, 1), [(-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)]),
             ((0, 0, -1), [(1, -1, -1), (-1, -1, -1), (-1, 1, -1), (1, 1, -1)])]
    v, n, c, idx = [], [], [], []
    for nrm, quad in faces:
        b = len(v)
        for (x, y, z) in quad:
            v.append((cx + x * hx, cy + y * hy, cz + z * hz)); n.append(nrm); c.append(col)
        idx += [b, b + 1, b + 2, b, b + 2, b + 3]
    return v, n, c, idx


def cylinder(cx, cy, cz, r_bot, r_top, h, col, seg=16):
    v, n, c, idx = [], [], [], []
    for i in range(seg):
        a0, a1 = 2 * math.pi * i / seg, 2 * math.pi * (i + 1) / seg
        b = len(v)
        for (a, r, y) in [(a0, r_bot, 0), (a1, r_bot, 0), (a1, r_top, h), (a0, r_top, h)]:
            v.append((cx + r * math.cos(a), cy + y, cz + r * math.sin(a)))
            n.append((math.cos(a), (r_bot - r_top) / max(h, 1e-6), math.sin(a))); c.append(col)
        idx += [b, b + 2, b + 1, b, b + 3, b + 2]
        # caps
        for (y, r, up) in [(0, r_bot, -1), (h, r_top, 1)]:
            if r <= 0:
                continue
            bb = len(v)
            v += [(cx, cy + y, cz), (cx + r * math.cos(a0), cy + y, cz + r * math.sin(a0)), (cx + r * math.cos(a1), cy + y, cz + r * math.sin(a1))]
            n += [(0, up, 0)] * 3; c += [col] * 3
            idx += [bb, bb + 1, bb + 2] if up < 0 else [bb, bb + 2, bb + 1]
    return v, n, c, idx


def merge(parts):
    V, N, C, I = [], [], [], []
    for v, n, c, i in parts:
        base = len(V)
        V += v; N += n; C += c; I += [base + k for k in i]
    return V, N, C, I


def write_glb(path, mesh):
    V, N, C, I = mesh
    pos = b"".join(struct.pack("<3f", *p) for p in V)
    nrm = b"".join(struct.pack("<3f", *(x / (math.sqrt(sum(t * t for t in q)) or 1) for x in q)) for q in N)
    col = b"".join(struct.pack("<4f", *cc, 1.0) for cc in C)
    ind = b"".join(struct.pack("<H", k) for k in I)
    pad = lambda b: b + b"\x00" * ((4 - len(b) % 4) % 4)
    blobs = [pad(pos), pad(nrm), pad(col), pad(ind)]
    offs, o = [], 0
    for b in blobs:
        offs.append(o); o += len(b)
    binary = b"".join(blobs)
    mins = [min(p[k] for p in V) for k in range(3)]
    maxs = [max(p[k] for p in V) for k in range(3)]
    gltf = {
        "asset": {"version": "2.0", "generator": "skyline make_models.py"},
        "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
        "materials": [{"pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 1], "metallicFactor": 0.1, "roughnessFactor": 0.7}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1, "COLOR_0": 2}, "indices": 3, "material": 0}]}],
        "buffers": [{"byteLength": len(binary)}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": offs[0], "byteLength": len(pos), "target": 34962},
            {"buffer": 0, "byteOffset": offs[1], "byteLength": len(nrm), "target": 34962},
            {"buffer": 0, "byteOffset": offs[2], "byteLength": len(col), "target": 34962},
            {"buffer": 0, "byteOffset": offs[3], "byteLength": len(ind), "target": 34963},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(V), "type": "VEC3", "min": mins, "max": maxs},
            {"bufferView": 1, "componentType": 5126, "count": len(V), "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": len(V), "type": "VEC4"},
            {"bufferView": 3, "componentType": 5123, "count": len(I), "type": "SCALAR"},
        ],
    }
    js = json.dumps(gltf, separators=(",", ":")).encode()
    js += b" " * ((4 - len(js) % 4) % 4)
    total = 12 + 8 + len(js) + 8 + len(binary)
    with open(path, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total))
        f.write(struct.pack("<I4s", len(js), b"JSON")); f.write(js)
        f.write(struct.pack("<I4s", len(binary), b"BIN\x00")); f.write(binary)
    assert len(I) < 65536 and len(V) < 65536


def quad():
    dark, arm, rotor, nose = (0.12, 0.13, 0.15), (0.25, 0.26, 0.3), (0.55, 0.85, 1.0), (1.0, 0.35, 0.1)
    parts = [box(0, 0, 0, 0.16, 0.06, 0.22, dark), box(0, 0.035, -0.12, 0.05, 0.03, 0.03, nose)]
    for (x, z) in [(0.18, -0.18), (-0.18, -0.18), (0.18, 0.18), (-0.18, 0.18)]:
        parts.append(box(x / 2, 0, z / 2, abs(x) + 0.02, 0.02, 0.02, arm))
        parts.append(box(x / 2, 0, z / 2, 0.02, 0.02, abs(z) + 0.02, arm))
        parts.append(cylinder(x, 0.01, z, 0.012, 0.012, 0.03, dark, 8))
        parts.append(cylinder(x, 0.04, z, 0.12, 0.12, 0.004, rotor, 20))
    return merge(parts)


def tree():
    return merge([cylinder(0, 0, 0, 0.05, 0.04, 0.35, (0.36, 0.25, 0.15), 8),
                  cylinder(0, 0.25, 0, 0.3, 0.0, 0.45, (0.13, 0.45, 0.18), 12),
                  cylinder(0, 0.5, 0, 0.22, 0.0, 0.5, (0.16, 0.52, 0.2), 12)])


if __name__ == "__main__":
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    out.mkdir(parents=True, exist_ok=True)
    write_glb(out / "quad.glb", quad())
    write_glb(out / "tree.glb", tree())
    for f in ("quad.glb", "tree.glb"):
        print(f, (out / f).stat().st_size, "bytes")
