"""Cut the benchmark's scenes: python rust/bench/make_scenes.py RUNS_DIR MAPS_DIR

Each scene is a stretch of a run a person played (its start state, what they pressed, where they were) and the map's
brushes within reach of it, as rust/bench/scenes/NAME.json and NAME.tacl.
"""

import json
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent.parent
sys.path[:0] = [str(REPO), str(REPO / "tests")]
from make_run_fixture import near_path  # noqa: E402
from tasurf.bspmap import read_clip  # noqa: E402
from tasurf.editor import _move_settings  # noqa: E402
from tasurf.runcsv import read_run  # noqa: E402

REACH = 700.0  # units a solver may stray from the person's path and still meet the real map
SCENES = {  # name: run, map, first tick, last tick, what it is
    "ramp_entry": ("surf_beginner_rec_001", "surf_beginner", 1345, 1400, "onto a ramp at 860 u/s"),
    "full_ramp": ("surf_beginner_rec_001", "surf_beginner", 3437, 3600, "a long ramp from its top to its end"),
    "ramp_to_ramp": ("surf_leet_xl_beta7z_rec_001", "surf_leet_xl_beta7z", 200, 385, "three ramps in a row"),
}
SETTINGS = ["dt", "gravity", "airaccelerate", "accelerate", "friction", "stopspeed", "maxspeed", "maxvelocity", "stepsize",
            "bounce", "bunnyhop"]


def main() -> None:
    runs, maps = map(Path, sys.argv[1:3])
    out = Path(__file__).resolve().parent / "scenes"
    for name, (run_name, map_name, first, last, what) in SCENES.items():
        run = read_run(runs / f"{run_name}.csv")
        col = {c: run.floats(c)[:last + 1] for c in ("x", "y", "z", "vx", "vy", "vz", "yaw", "forwardmove", "sidemove")}
        col |= {c: run.ints(c)[:last + 1] for c in ("buttons", "on_ground", "ducked")}
        points = list(zip(*(col[c][first - 1:] for c in "xyz")))
        (out / f"{name}.tacl").write_bytes(near_path(read_clip(maps / f"{map_name}.bsp"), points, REACH))
        settings = _move_settings(run)
        keep = max(0, first - 200)  # the ticks before tell its stamina and any duck under way
        doc = {"what": f"{what} ({map_name}, ticks {first} to {last} of {run_name})", "first": first - keep,
               "settings": [float(settings[k]) for k in SETTINGS], "ticks": [[col[c][t] for c in col] for t in range(keep, last + 1)]}
        (out / f"{name}.json").write_text(json.dumps(doc, separators=(",", ":")) + "\n", encoding="utf-8", newline="\n")
    s1 = (4352.0, -5184.0, 1104.0)  # surf_goliath's stage 1: off its platform and along the first ramp
    path = [(s1[0] - x, s1[1], s1[2] - x * 0.6) for x in range(0, 6000, 200)]
    (out / "goliath.tacl").write_bytes(near_path(read_clip(maps / "surf_goliath.bsp"), path, 1500.0))


if __name__ == "__main__":
    main()
