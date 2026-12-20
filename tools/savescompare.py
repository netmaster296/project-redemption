#!/usr/bin/env python3
"""Byte comparison of save folders before and after a run to confirm read-only directories stay untouched.

    python -I tools/savescompare.py snapshot FILE DIR [DIR ...]   # record every file under each DIR (size, SHA-256, mtime)
    python -I tools/savescompare.py compare  FILE DIR [DIR ...]   # compare DIRs with the snapshot; exit 1 if any file differs

`compare` prints `saves intact: N files, M bytes identical` or what changed: files added, removed, changed (different
bytes) and, as a note that does not fail the check, files rewritten with identical bytes (a new modification time).
Folders added or removed count too. A DIR that does not exist is recorded as absent; if it appears later that is a change.
Only reads the folders it is given.
"""
import hashlib
import json
import os
import sys


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def scan(dirs):
    """{'files': {path: [size, sha256, mtime_ns]}, 'dirs': [path, ...], 'absent': [dir, ...]} for each DIR."""
    files, folders, absent = {}, [], []
    for root in dirs:
        root = os.path.normpath(root)
        if not os.path.isdir(root):
            absent.append(root)
            continue
        folders.append(root)
        for here, subdirs, names in os.walk(root):
            for d in subdirs:
                folders.append(os.path.join(here, d))
            for name in names:
                path = os.path.join(here, name)
                st = os.stat(path)
                files[path] = [st.st_size, sha256(path), st.st_mtime_ns]
    return {"files": files, "dirs": sorted(folders), "absent": sorted(absent)}


def compare(before, after):
    """(changes, notes): changes are lines that fail the check, notes do not."""
    changes, notes = [], []
    b, a = before["files"], after["files"]
    for path in sorted(set(b) | set(a)):
        if path not in a:
            changes.append(f"removed: {path}")
        elif path not in b:
            changes.append(f"added: {path}")
        elif b[path][:2] != a[path][:2]:
            changes.append(f"changed: {path} ({b[path][0]} -> {a[path][0]} bytes)")
        elif b[path][2] != a[path][2]:
            notes.append(f"rewritten with the same bytes: {path}")
    for d in sorted(set(before["dirs"]) ^ set(after["dirs"])):
        changes.append(("folder removed: " if d in before["dirs"] else "folder added: ") + d)
    for d in sorted(set(before["absent"]) ^ set(after["absent"])):
        changes.append(("folder appeared: " if d in before["absent"] else "folder gone: ") + d)
    return changes, notes


def main(argv):
    if len(argv) < 3 or argv[0] not in ("snapshot", "compare"):
        print(__doc__)
        return 2
    action, snap, dirs = argv[0], argv[1], argv[2:]
    state = scan(dirs)
    if action == "snapshot":
        with open(snap, "w", encoding="utf-8") as f:
            json.dump(state, f)
        total = sum(v[0] for v in state["files"].values())
        print(f"snapshot: {len(state['files'])} files, {total} bytes in {len(dirs) - len(state['absent'])} of {len(dirs)} folders -> {snap}")
        return 0
    with open(snap, encoding="utf-8") as f:
        before = json.load(f)
    changes, notes = compare(before, state)
    total = sum(v[0] for v in state["files"].values())
    for note in notes[:20]:
        print(f"note: {note}")
    if len(notes) > 20:
        print(f"note: ... and {len(notes) - 20} more rewritten with the same bytes")
    if changes:
        print(f"SAVES CHANGED: {len(changes)} difference(s)")
        for line in changes[:50]:
            print(f"  {line}")
        return 1
    print(f"saves intact: {len(state['files'])} files, {total} bytes identical")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
