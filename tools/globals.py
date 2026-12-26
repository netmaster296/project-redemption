"""Prints global variables from a save's GLOBALVARS.res (independent of the game and the mod).

    python tools/globals.py "SAVEDIR/GLOBALVARS.res" [NAME...]

Booleans are stored as bits, most significant first; numbers as one (signed) byte each, in
the order of the CatBoolean / CatNumber name lists.
"""

import struct
import sys


def read_gff(data):
    (_, _, s_off, s_cnt, f_off, f_cnt, l_off, l_cnt, d_off, _, fi_off, _, li_off, _) = struct.unpack_from("<4s4s12I", data)
    labels = [data[l_off + 16 * i : l_off + 16 * i + 16].rstrip(b"\0").decode("latin-1") for i in range(l_cnt)]

    def field(i):
        ftype, label, value = struct.unpack_from("<3I", data, f_off + 12 * i)
        name = labels[label]
        if ftype in (0, 1, 2, 3, 4, 5, 8):
            raw = struct.pack("<I", value)
            fmt = {0: "<B", 1: "<b", 2: "<H", 3: "<h", 4: "<I", 5: "<i", 8: "<f"}[ftype]
            return name, struct.unpack_from(fmt, raw)[0]
        if ftype == 10:
            n = struct.unpack_from("<I", data, d_off + value)[0]
            return name, data[d_off + value + 4 : d_off + value + 4 + n].decode("latin-1")
        if ftype == 11:
            n = data[d_off + value]
            return name, data[d_off + value + 1 : d_off + value + 1 + n].decode("latin-1")
        if ftype == 13:
            n = struct.unpack_from("<I", data, d_off + value)[0]
            return name, data[d_off + value + 4 : d_off + value + 4 + n]
        if ftype == 14:
            return name, read_struct(value)
        if ftype == 15:
            n = struct.unpack_from("<I", data, li_off + value)[0]
            return name, [read_struct(j) for j in struct.unpack_from(f"<{n}I", data, li_off + value + 4)]
        return name, None

    def read_struct(i):
        _, value, count = struct.unpack_from("<3I", data, s_off + 12 * i)
        if count == 0:
            return {}
        if count == 1:
            indices = [value]
        else:
            indices = struct.unpack_from(f"<{count}I", data, fi_off + value)
        return dict(field(j) for j in indices)

    return read_struct(0)


def extract_globals(top):
    """Returns (booleans, numbers, strings, locations) dicts parsed from GLOBALVARS.res GFF."""
    booleans = {}
    val_bool = top.get("ValBoolean") or b""
    for i, entry in enumerate(top.get("CatBoolean") or []):
        name = entry.get("Name")
        if name is not None and (i // 8) < len(val_bool):
            booleans[name] = (val_bool[i // 8] >> (7 - i % 8)) & 1

    numbers = {}
    val_num = top.get("ValNumber") or b""
    for i, entry in enumerate(top.get("CatNumber") or []):
        name = entry.get("Name")
        if name is not None and i < len(val_num):
            numbers[name] = struct.unpack("<b", val_num[i : i + 1])[0]

    strings = {}
    val_str = top.get("ValString") or []
    for i, entry in enumerate(top.get("CatString") or []):
        name = entry.get("Name")
        if name is not None and i < len(val_str):
            strings[name] = val_str[i].get("String", "")

    locations = {}
    val_loc = top.get("ValLocation") or b""
    for i, entry in enumerate(top.get("CatLocation") or []):
        name = entry.get("Name")
        off = i * 24
        if name is not None and off + 24 <= len(val_loc):
            locations[name] = struct.unpack_from("<6f", val_loc, off)

    return booleans, numbers, strings, locations


def main():
    if len(sys.argv) < 2:
        print("usage: python tools/globals.py SAVEDIR/GLOBALVARS.res [NAME...]", file=sys.stderr)
        sys.exit(2)
    with open(sys.argv[1], "rb") as fh:
        top = read_gff(fh.read())
    booleans, numbers, strings, locations = extract_globals(top)
    wanted = {w.lower() for w in sys.argv[2:]}
    match = lambda n: not wanted or n.lower() in wanted
    for name, value in booleans.items():
        if match(name):
            print(f"boolean  {name} = {value}")
    for name, value in numbers.items():
        if match(name):
            print(f"number   {name} = {value}")
    for name, value in strings.items():
        if match(name):
            print(f"string   {name} = {value!r}")
    for name, value in locations.items():
        if match(name):
            print(f"location {name} = {value}")


if __name__ == "__main__":
    main()
