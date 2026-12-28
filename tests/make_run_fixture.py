"""Make a movement test fixture from a run the game played: python tests/make_run_fixture.py RUN.csv MAP.bsp OUT.json.gz

The fixture holds what the game did each tick, as exact floats, and the map's brushes within reach of that path
(not the map). tests/predict.test.js plays the same inputs through the editor's movement and compares every tick.
"""

from __future__ import annotations

import argparse
import base64
import gzip
import json
import re
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from tasurf.bspmap import read_clip  # noqa: E402
from tasurf.editor import _move_settings  # noqa: E402
from tasurf.runcsv import read_run  # noqa: E402

REACH = 96.0  # units round the path: the player's box, a tick's fall at terminal speed and the ground checks
FLOATS = {"x": "x", "y": "y", "z": "z", "vx": "vx", "vy": "vy", "vz": "vz", "base_vx": "base_vx", "base_vy": "base_vy",
          "base_vz": "base_vz", "yaw": "yaw", "fwd": "forwardmove", "side": "sidemove"}


def near_path(clip: bytes, points: list[tuple[float, float, float]], reach: float = REACH) -> bytes:
    """The TACL data with only the brushes within reach of the points, and the entities those belong to."""
    version, n_brushes, n_planes, n_text = struct.unpack_from("<4I", clip, 4)
    table = list(struct.iter_unpack("<4I", clip[20:20 + 16 * n_brushes]))
    at = 20 + 16 * n_brushes
    planes = list(struct.iter_unpack("<4f", clip[at:at + 16 * n_planes]))
    text = clip[at + 16 * n_planes:at + 16 * n_planes + n_text].decode("latin-1")
    entities = re.findall(r"\{[^{}]*\}", text)
    by_model = {int(m.group(1)): e for e in entities if (m := re.search(r'"model"\s+"\*(\d+)"', e))}

    def origin(model: int) -> list[float]:
        m = re.search(r'"origin"\s+"([^"]*)"', by_model.get(model, ""))
        return [float(v) for v in m.group(1).split()] if m else [0.0, 0.0, 0.0]

    kept, out, models = [], [], set()
    for first, count, contents, model in table:
        sides, o = planes[first:first + count], origin(model)
        lo, hi = [-1e9] * 3, [1e9] * 3
        for *n, d in sides:
            for a in range(3):
                if n[a] == 1:
                    hi[a] = min(hi[a], d + o[a])
                elif n[a] == -1:
                    lo[a] = max(lo[a], -d + o[a])
        if any(all(lo[a] - reach <= p[a] <= hi[a] + reach for a in range(3)) for p in points):
            kept.append((len(out), count, contents, model))
            out += sides
            models.add(model)
    wanted = [e for e in entities if (m := re.search(r'"model"\s+"\*(\d+)"', e)) and int(m.group(1)) in models]
    targets = {t for e in wanted for t in re.findall(r'"(?:target|landmark)"\s+"([^"]*)"', e)}
    wanted += [e for e in entities if (m := re.search(r'"targetname"\s+"([^"]*)"', e)) and m.group(1) in targets and e not in wanted]
    body = "\n".join(wanted).encode("latin-1")
    body += b"\0" * (-len(body) % 4)
    return (b"TACL" + struct.pack("<4I", version, len(kept), len(out), len(body)) + b"".join(struct.pack("<4I", *b) for b in kept)
            + b"".join(struct.pack("<4f", *p) for p in out) + body)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("run", type=Path)
    ap.add_argument("map", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--maxspeed", type=float, help="the speed the run really had (runs before plugin 0.16 say 260 with a knife out, which is 250)")
    args = ap.parse_args()
    run = read_run(args.run)
    data = {"name": args.run.stem, "map": run.header["map"], "move": _move_settings(run)}
    if args.maxspeed:
        data["move"]["maxspeed"] = args.maxspeed
    data |= {k: run.floats(col) for k, col in FLOATS.items()}
    data |= {k: run.ints(k) for k in ("buttons", "on_ground", "ducked")}
    points = list(zip(data["x"], data["y"], data["z"]))
    data["clip"] = base64.b64encode(near_path(read_clip(args.map), points)).decode()
    with gzip.GzipFile(args.out, "wb", mtime=0) as f:
        f.write(json.dumps(data, separators=(",", ":")).encode())


if __name__ == "__main__":
    main()
