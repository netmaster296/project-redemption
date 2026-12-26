"""Offline regression tests for tools/globals.py, tools/dlg.py, tools/voice_factory/voice_factory.py,
tools/package_release.ps1, and platform/web/redemption_web.js.
"""

import hashlib
import importlib.util
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
TOOLS = REPO / "tools"


def _load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    assert spec and spec.loader
    spec.loader.exec_module(mod)
    return mod


globals_mod = _load_module("pr_tools_globals", TOOLS / "globals.py")
dlg_mod = _load_module("pr_tools_dlg", TOOLS / "dlg.py")

try:
    voice_mod = _load_module("pr_tools_voice_factory", TOOLS / "voice_factory" / "voice_factory.py")
    VOICE_IMPORT_ERR = None
except Exception as exc:
    voice_mod = None
    VOICE_IMPORT_ERR = str(exc)


def _build_gff_with_empty_struct_and_globals() -> bytes:
    """Synthesizes a GFF V3.2 containing an empty struct (count=0, DataOrDataOffset=0xFFFFFFFF)
    plus CatBoolean/ValBoolean, CatNumber/ValNumber, CatString/ValString, CatLocation/ValLocation.
    """
    labels = [
        b"EmptySub",
        b"CatBoolean",
        b"ValBoolean",
        b"CatNumber",
        b"ValNumber",
        b"CatString",
        b"ValString",
        b"CatLocation",
        b"ValLocation",
        b"Name",
        b"String",
    ]
    label_bytes = b"".join(l.ljust(16, b"\0")[:16] for l in labels)

    field_data = bytearray()

    def add_cexostr(text: str) -> int:
        off = len(field_data)
        raw = text.encode("latin-1")
        field_data.extend(struct.pack("<I", len(raw)))
        field_data.extend(raw)
        return off

    def add_void(raw: bytes) -> int:
        off = len(field_data)
        field_data.extend(struct.pack("<I", len(raw)))
        field_data.extend(raw)
        return off

    # Struct 0: root (9 fields: 0..8)
    # Struct 1: empty struct (count=0, DataOrDataOffset=0xFFFFFFFF!)
    # Struct 2: CatBoolean[0] -> Name="FLAG_A" (field 9)
    # Struct 3: CatNumber[0]  -> Name="NUM_X" (field 10)
    # Struct 4: CatString[0]  -> Name="STR_S" (field 11)
    # Struct 5: ValString[0]  -> String="hello" (field 12)
    # Struct 6: CatLocation[0]-> Name="LOC_P" (field 13)
    list_indices = bytearray()

    def add_list(struct_ids) -> int:
        off = len(list_indices)
        list_indices.extend(struct.pack(f"<I{len(struct_ids)}I", len(struct_ids), *struct_ids))
        return off

    l_cb = add_list([2])
    l_cn = add_list([3])
    l_cs = add_list([4])
    l_vs = add_list([5])
    l_cl = add_list([6])

    v_bool = add_void(bytes([0b1000_0000]))
    v_num = add_void(struct.pack("<b", -7))
    v_loc = add_void(struct.pack("<6f", 1.0, 2.0, 3.0, 0.0, 1.0, 0.0))

    s_flag = add_cexostr("FLAG_A")
    s_num = add_cexostr("NUM_X")
    s_str = add_cexostr("STR_S")
    s_val = add_cexostr("hello")
    s_loc = add_cexostr("LOC_P")

    fields = [
        (14, 0, 1),        # 0: EmptySub -> struct 1 (count=0, offset=0xFFFFFFFF)
        (15, 1, l_cb),     # 1: CatBoolean
        (13, 2, v_bool),   # 2: ValBoolean
        (15, 3, l_cn),     # 3: CatNumber
        (13, 4, v_num),    # 4: ValNumber
        (15, 5, l_cs),     # 5: CatString
        (15, 6, l_vs),     # 6: ValString
        (15, 7, l_cl),     # 7: CatLocation
        (13, 8, v_loc),    # 8: ValLocation
        (10, 9, s_flag),   # 9: Name = "FLAG_A"
        (10, 9, s_num),    # 10: Name = "NUM_X"
        (10, 9, s_str),    # 11: Name = "STR_S"
        (10, 10, s_val),   # 12: String = "hello"
        (10, 9, s_loc),    # 13: Name = "LOC_P"
    ]
    field_indices = struct.pack("<9I", *range(9))
    structs = [
        (0xFFFFFFFF, 0, 9),           # 0: root
        (0, 0xFFFFFFFF, 0),           # 1: empty struct with 0xFFFFFFFF offset
        (0, 9, 1),                    # 2
        (0, 10, 1),                   # 3
        (0, 11, 1),                   # 4
        (0, 12, 1),                   # 5
        (0, 13, 1),                   # 6
    ]

    s_bytes = b"".join(struct.pack("<3I", *s) for s in structs)
    f_bytes = b"".join(struct.pack("<3I", *f) for f in fields)
    sections = [
        (s_bytes, len(structs)),
        (f_bytes, len(fields)),
        (label_bytes, len(labels)),
        (bytes(field_data), len(field_data)),
        (field_indices, len(field_indices)),
        (bytes(list_indices), len(list_indices)),
    ]
    hdr = bytearray(b"GFF V3.2")
    off = 56
    for sec, cnt in sections:
        hdr.extend(struct.pack("<2I", off, cnt))
        off += len(sec)
    return bytes(hdr) + b"".join(sec for sec, _ in sections)


class TestGlobalsTool(unittest.TestCase):
    def test_empty_struct_and_all_global_categories(self):
        top = globals_mod.read_gff(_build_gff_with_empty_struct_and_globals())
        self.assertEqual(top["EmptySub"], {})
        booleans, numbers, strings, locations = globals_mod.extract_globals(top)
        self.assertEqual(booleans, {"FLAG_A": 1})
        self.assertEqual(numbers, {"NUM_X": -7})
        self.assertEqual(strings, {"STR_S": "hello"})
        self.assertEqual(locations["LOC_P"], (1.0, 2.0, 3.0, 0.0, 1.0, 0.0))


class TestDlgTool(unittest.TestCase):
    def test_nested_struct_and_kotor2_params(self):
        dump = """\
  Meta {struct 42}
    Author = "obsidian"
  StartingList [1 items]
    [0] {struct 0}
      Index = 0
      Active = resref c_global_ge
      Not = 0
      Param1 = 1
      Param2 = 5
      Param3 = 0
      ParamStrA = "203TEL_PLOT"
      Active2 = resref c_flag
      Not2 = 1
      Param1b = 2
  EntryList [1 items]
    [0] {struct 0}
      Speaker = "atton"
      Script = resref a_give_item
      ActionParam1 = 3
      ActionParam2 = 0
      ActionParamStrA = "w_lsabr_001"
"""
        parsed = dlg_mod.parse(dump.splitlines())
        self.assertEqual(parsed["Meta"]["Author"], "obsidian")
        link = parsed["StartingList"][0]
        cond = dlg_mod.condition(link)
        self.assertEqual(cond, "c_global_ge(1, 5, '203TEL_PLOT') AND NOT c_flag(2)")
        scripts = dlg_mod.format_scripts(parsed["EntryList"][0])
        self.assertEqual(scripts, ["a_give_item(3, 'w_lsabr_001')"])


@unittest.skipIf(voice_mod is None, f"voice_factory optional deps unavailable: {VOICE_IMPORT_ERR}")
class TestVoiceFactory(unittest.TestCase):
    def test_deinterleave_snac_filters_control_tokens(self):
        # One valid 7-token frame surrounded by Orpheus control tokens (< 10).
        frame = [10 + 1, 10 + 4096 + 2, 10 + 2 * 4096 + 3, 10 + 3 * 4096 + 4, 10 + 4 * 4096 + 5, 10 + 5 * 4096 + 6, 10 + 6 * 4096 + 7]
        tokens = [1, 5] + frame[:3] + [4] + frame[3:] + [2]
        l0, l1, l2 = voice_mod.deinterleave_snac(tokens)
        self.assertEqual(l0.tolist(), [[1]])
        self.assertEqual(l1.tolist(), [[2, 5]])
        self.assertEqual(l2.tolist(), [[3, 4, 6, 7]])

    def test_generate_lip_v1_clamps_short_duration_consistently(self):
        import numpy as np

        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "tiny.lip"
            n = voice_mod.generate_lip_v1(np.zeros(0, dtype=np.float32), 48000, out)
            self.assertEqual(n, 2)
            raw = out.read_bytes()
            self.assertEqual(raw[:8], b"LIP V1.0")
            duration, count = struct.unpack_from("<fI", raw, 8)
            self.assertEqual(count, 2)
            t0, s0 = struct.unpack_from("<fB", raw, 16)
            t1, s1 = struct.unpack_from("<fB", raw, 21)
            self.assertEqual((t0, s0, s1), (0.0, 0, 0))
            self.assertAlmostEqual(duration, 0.05, places=5)
            self.assertAlmostEqual(t1, duration, places=5)


class TestReleasePackagingAndWebGuard(unittest.TestCase):
    def test_redemption_web_js_guards_null_ptr(self):
        js = (REPO / "platform" / "web" / "redemption_web.js").read_text(encoding="utf-8")
        self.assertIn("if (ptr === 0)", js)
        self.assertIn("finally {", js)

    def test_package_release_ps1_uses_single_quoted_quickstart(self):
        ps1 = (TOOLS / "package_release.ps1").read_text(encoding="utf-8")
        self.assertIn("$Quickstart = @'", ps1)
        self.assertNotIn('$Quickstart = @"', ps1)

    @unittest.skipUnless(sys.platform == "win32" and shutil.which("powershell"), "Windows PowerShell test")
    def test_package_release_ps1_end_to_end_synthetic(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            rel = root / "release"
            pack = root / "pack"
            out = root / "dist"
            rel.mkdir()
            pack.mkdir()
            for name in ("redemption.exe", "redemption-cli.exe", "redemption-lobby.exe"):
                (rel / name).write_bytes(b"MZ_SYNTHETIC")
            (pack / "redeemed_anim.toml").write_text("version = 1\n", encoding="utf-8")

            cmd = [
                "powershell",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                str(TOOLS / "package_release.ps1"),
                "-ReleaseDir",
                str(rel),
                "-PackDir",
                str(pack),
                "-SkipSpaceShips",
                "-OutDir",
                str(out),
                "-Version",
                "0.9.0-test",
            ]
            res = subprocess.run(cmd, capture_output=True, text=True)
            self.assertEqual(res.returncode, 0, res.stdout + res.stderr)

            zip_path = out / "ProjectRedemption-windows-x64.zip"
            self.assertTrue(zip_path.is_file())
            self.assertFalse((out / "stage_win_x64").exists(), "staging folder should be cleaned up")

            # Verify SHA256SUMS.txt matches zip
            sums = (out / "SHA256SUMS.txt").read_text(encoding="utf-8").strip()
            digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
            self.assertEqual(sums, f"{digest}  ProjectRedemption-windows-x64.zip")

            # Verify release_manifest.json and embedded release_info.json for the auto-updater
            import json
            exe_digest = hashlib.sha256((rel / "redemption.exe").read_bytes()).hexdigest()
            manifest = json.loads((out / "release_manifest.json").read_text(encoding="utf-8"))
            self.assertEqual(manifest["version"], "0.9.0-test")
            self.assertEqual(manifest["tag"], "v0.9.0-test")
            self.assertEqual(manifest["zip_sha256"], digest)
            self.assertEqual(manifest["exe_sha256"], exe_digest)
            self.assertEqual(manifest["zip_size"], zip_path.stat().st_size)

            # Verify README_QUICKSTART.txt has literal `redemption.exe` and zero stray CR/control bytes
            with zipfile.ZipFile(zip_path) as zf:
                readme_bytes = zf.read("README_QUICKSTART.txt")
                release_info = json.loads(zf.read("release_info.json").decode("utf-8"))
            self.assertEqual(release_info["version"], "0.9.0-test")
            self.assertEqual(release_info["tag"], "v0.9.0-test")
            self.assertEqual(release_info["exe_sha256"], exe_digest)
            readme = readme_bytes.decode("utf-8")
            self.assertIn("`redemption.exe`", readme)
            self.assertIn("0.9.0-test", readme)
            self.assertNotIn(b"\redemption.exe", readme_bytes)
            for idx, b in enumerate(readme_bytes):
                if b < 0x20 and b not in (9, 10, 13):
                    self.fail(f"Unexpected control byte {b:#04x} at offset {idx}")
                if b == 13 and (idx + 1 >= len(readme_bytes) or readme_bytes[idx + 1] != 10):
                    self.fail(f"Stray CR byte at offset {idx}")

            # Verify expanded clean-room guard rejects retail .2da files in pack/
            (pack / "leak.2da").write_bytes(b"2DA V2.b")
            bad_res = subprocess.run(cmd, capture_output=True, text=True)
            self.assertNotEqual(bad_res.returncode, 0, "forbidden .2da inside pack/ must fail packaging")


if __name__ == "__main__":
    unittest.main()
