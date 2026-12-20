"""Prints global variables from a save's GLOBALVARS.res (independent of the game and the mod).

    python tools/globals.py "SAVEDIR/GLOBALVARS.res" [NAME...]

Booleans are stored as bits, most significant first; numbers as one (signed) byte each, in
the order of the CatBoolean / CatNumber name lists.
"""

import struct
import sys


def read_gff(data):
    (_, _, s_off, s_cnt, f_off, f_cnt, l_off, l_cnt, d_off, _, fi_off, _, li_off, _) = struct.unpack_from("<4s4s12I", data)
    labels = [data[l_off + 16 * i : l_off + 16 * i + 16].rstrip(b"\0").decode() for i in range(l_cnt)]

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
        if count == 1:
            indices = [value]
        else:
            indices = struct.unpack_from(f"<{count}I", data, fi_off + value)
        return dict(field(j) for j in indices)

    return read_struct(0)


def main():
    top = read_gff(open(sys.argv[1], "rb").read())
    booleans = {}
    for i, entry in enumerate(top["CatBoolean"]):
        booleans[entry["Name"]] = (top["ValBoolean"][i // 8] >> (7 - i % 8)) & 1
    numbers = {}
    for i, entry in enumerate(top["CatNumber"]):
        numbers[entry["Name"]] = struct.unpack("<b", top["ValNumber"][i : i + 1])[0]
    wanted = sys.argv[2:]
    for name, value in booleans.items():
        if not wanted or name.lower() in (w.lower() for w in wanted):
            print(f"boolean {name} = {value}")
    for name, value in numbers.items():
        if not wanted or name.lower() in (w.lower() for w in wanted):
            print(f"number  {name} = {value}")


if __name__ == "__main__":
    main()
