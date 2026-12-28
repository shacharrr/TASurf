"""The replay bot's byte patches (plugin/scripting/tasurf/botmove.sp): each must point at the byte its signature leaves open."""

import re
import unittest
from pathlib import Path

SP = Path(__file__).resolve().parent.parent / "plugin" / "scripting" / "tasurf" / "botmove.sp"


class BotMoveTest(unittest.TestCase):
    def test_each_patch_changes_a_byte_its_signature_doesnt_fix(self):
        text = SP.read_text(encoding="utf-8")
        patches = re.findall(r'g_BotMove\[(\d)\]\.name = "(\w+)".*\n\tg_BotMove\[\1\]\.offset = (\d+);', text)
        self.assertEqual([name for _, name, _ in patches], ["BotJump", "BotSolidMask"])
        for i, name, offset in patches:
            signature = re.search(rf'BotMove_WriteSignature\(f, g_BotMove\[{i}\]\.name, "([0-9A-F ]+)"\)', text)
            self.assertIsNotNone(signature, name)
            # 2A is SourceMod's wildcard: the plugin finds the place again whether or not it's patched already
            self.assertEqual(signature[1].split()[int(offset)], "2A", name)


if __name__ == "__main__":
    unittest.main()
