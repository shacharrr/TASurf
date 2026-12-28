"""The editor's instant prediction against runs the game played (tests/predict.test.js, which needs Node)."""

import shutil
import subprocess
import unittest
from pathlib import Path

NODE = shutil.which("node")


class PredictTest(unittest.TestCase):
    @unittest.skipUnless(NODE, "Node isn't installed")
    def test_prediction_matches_the_game(self):
        r = subprocess.run([NODE, "--test", str(Path(__file__).with_name("predict.test.js"))], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
