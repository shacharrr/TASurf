"""The editor's instant prediction against runs the game played (tests/predict.test.js, which needs Node)."""

import importlib.util
import shutil
import subprocess
import unittest
from pathlib import Path

NODE = shutil.which("node")
BUILD = Path(__file__).resolve().parent.parent / "rust" / "movement" / "build_wasm.py"


class PredictTest(unittest.TestCase):
    def test_the_page_has_the_current_movement(self):
        spec = importlib.util.spec_from_file_location("build_wasm", BUILD)
        build = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(build)
        self.assertEqual(build.HASH.read_text(encoding="ascii").strip(), build.source_hash(),
                         "rust/movement changed: run python rust/movement/build_wasm.py")

    @unittest.skipUnless(NODE, "Node isn't installed")
    def test_prediction_matches_the_game(self):
        r = subprocess.run([NODE, "--test", str(Path(__file__).with_name("predict.test.js"))], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
