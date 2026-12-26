"""No raw control bytes in the tracked text files.

An edit made through a Python string that isn't raw turns `\\b` into a backspace and `\\x00` into a NUL: a
regex then never matches, and ripgrep skips a file with a NUL as binary, so a code search there comes back empty. Tab, newline and carriage return are the only control
characters allowed.

usage: python -I tools/test_textfiles.py
"""
import subprocess
import sys
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
TEXT = {".py", ".rs", ".cfg", ".md", ".sh", ".tsv", ".txt", ".toml", ".js", ".json", ".nss", ".yml", ".yaml", ".ps1", ".bat", ".wgsl"}
ALLOWED = {9, 10, 13}


def offenders():
    """(path, line number, byte) for each control byte in a tracked text file."""
    files = subprocess.run(["git", "-C", str(REPO), "ls-files", "-z"], capture_output=True, check=True).stdout
    found = []
    for name in files.decode("utf-8", "replace").split("\0"):
        path = REPO / name
        if not name or path.suffix.lower() not in TEXT or not path.is_file():
            continue
        data = path.read_bytes()
        for n, line in enumerate(data.split(b"\n"), 1):
            for c in line:
                if c < 0x20 and c not in ALLOWED or c == 0x7F:
                    found.append((name, n, c))
                    break
    return found


class TextFiles(unittest.TestCase):
    def test_no_control_bytes(self):
        bad = offenders()
        self.assertEqual(bad, [], "\n".join(f"{p}:{n}: byte {c:#04x} (write it as an escape)" for p, n, c in bad))


if __name__ == "__main__":
    sys.exit(unittest.main())
