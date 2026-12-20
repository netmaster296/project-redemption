"""Tests for tools/savescompare.py: python -I tools/test_savescompare.py"""
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import savescompare  # noqa: E402


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


class Compare(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.saves = self.root / "saves"
        write(self.saves / "000000 - QUICKSAVE" / "savenfo.res", b"quick")
        write(self.saves / "000003 - Game3" / "SAVEGAME.sav", b"x" * 1000)
        write(self.saves / "000003 - Game3" / "savenfo.res", b"three")

    def tearDown(self):
        self.tmp.cleanup()

    def check(self, before, dirs=None):
        return savescompare.compare(before, savescompare.scan(dirs or [str(self.saves)]))

    def test_untouched_is_intact(self):
        before = savescompare.scan([str(self.saves)])
        self.assertEqual(len(before["files"]), 3)
        changes, notes = self.check(before)
        self.assertEqual((changes, notes), ([], []))

    def test_a_changed_added_or_removed_file_is_a_change(self):
        before = savescompare.scan([str(self.saves)])
        write(self.saves / "000000 - QUICKSAVE" / "savenfo.res", b"QUICK")
        changes, _ = self.check(before)
        self.assertEqual(len(changes), 1)
        self.assertTrue(changes[0].startswith("changed:"))
        write(self.saves / "000004 - New" / "savenfo.res", b"n")
        os.remove(self.saves / "000003 - Game3" / "savenfo.res")
        changes, _ = self.check(before)
        text = "\n".join(changes)
        self.assertIn("added:", text)
        self.assertIn("removed:", text)
        self.assertIn("folder added:", text)

    def test_same_bytes_with_a_new_time_is_only_a_note(self):
        before = savescompare.scan([str(self.saves)])
        target = self.saves / "000003 - Game3" / "savenfo.res"
        st = target.stat()
        os.utime(target, ns=(st.st_atime_ns, st.st_mtime_ns + 5_000_000_000))
        changes, notes = self.check(before)
        self.assertEqual(changes, [])
        self.assertEqual(len(notes), 1)

    def test_a_folder_that_appears_or_goes_is_a_change(self):
        cloud = self.root / "cloudsaves"
        before = savescompare.scan([str(self.saves), str(cloud)])
        self.assertEqual(before["absent"], [str(cloud)])
        write(cloud / "00000001" / "000001 - AUTOSAVE" / "savenfo.res", b"a")
        changes, _ = self.check(before, [str(self.saves), str(cloud)])
        self.assertTrue(any(c.startswith("folder appeared:") for c in changes), changes)

    def test_a_sibling_folder_is_not_the_players(self):
        # co-op's own folder beside the player's saves does not count: only the folders asked about are looked at.
        before = savescompare.scan([str(self.saves)])
        write(self.root / "coopsaves" / "host" / "000000 - QUICKSAVE" / "savenfo.res", b"coop")
        changes, notes = self.check(before)
        self.assertEqual((changes, notes), ([], []))


if __name__ == "__main__":
    unittest.main()
