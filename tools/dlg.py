"""Shows a conversation's structure from `redemption-cli gff X.dlg` output: each node's scripts and the
conditions on each link, and every path from a starting link to nodes running a given script.

    redemption-cli gff attonend.dlg > attonend.txt
    python tools/dlg.py attonend.txt [SCRIPT]
"""

import re
import sys


def parse(lines):
    """The dump as nested dicts and lists, by indentation."""
    root = {}
    stack = [(-1, root)]
    for line in lines:
        if not line.strip():
            continue
        indent = len(line) - len(line.lstrip(" "))
        text = line.strip()
        while stack and stack[-1][0] >= indent:
            stack.pop()
        parent = stack[-1][1]
        if m := re.match(r"^\[(\d+)\] \{struct", text):
            item = {}
            parent.append(item)
            stack.append((indent, item))
        elif m := re.match(r"^(\w+) \[\d+ items?\]$", text):
            parent[m.group(1)] = []
            stack.append((indent, parent[m.group(1)]))
        elif m := re.match(r"^(\w+) = (.*)$", text):
            value = m.group(2)
            if value.startswith("resref"):
                value = value[6:].strip()
            elif value.startswith('"') and value.endswith('"'):
                value = value[1:-1]
            if isinstance(parent, dict):
                parent[m.group(1)] = value
                stack.append((indent, {}))
        elif isinstance(parent, dict):
            stack.append((indent, {}))
    return root


def condition(link):
    parts = []
    for key, negate, param in (("Active", "Not", "Param1"), ("Active2", "Not2", "Param1b")):
        script = link.get(key, "")
        if script:
            parts.append(("NOT " if link.get(negate) == "1" else "") + script + (f"({link.get(param)})" if link.get(param, "0") != "0" else ""))
    return " AND ".join(parts) or "always"


def main():
    # The first line is the file type (DLG); the fields follow, indented.
    dlg = parse(open(sys.argv[1], encoding="utf-8", errors="replace").readlines()[1:])
    entries, replies = dlg["EntryList"], dlg["ReplyList"]
    target = sys.argv[2].lower() if len(sys.argv) > 2 else None

    def scripts(node):
        return [s for s in (node.get("Script", ""), node.get("Script2", "")) if s]

    print("Starting links:")
    for link in dlg["StartingList"]:
        print(f"  -> E{link['Index']} if {condition(link)}")
    for kind, nodes, links_key, other in (("E", entries, "RepliesList", "R"), ("R", replies, "EntriesList", "E")):
        for i, node in enumerate(nodes):
            links = ", ".join(f"{other}{l['Index']} if {condition(l)}" for l in node.get(links_key, []))
            speaker = node.get("Speaker", "") or ("owner" if kind == "E" else "PC")
            print(f"{kind}{i} [{speaker}] scripts {scripts(node) or '-'} -> {links or 'END'}")

    if target:
        print(f"\nPaths to {target}:")
        hits = [("E", i) for i, n in enumerate(entries) if target in [s.lower() for s in scripts(n)]]
        hits += [("R", i) for i, n in enumerate(replies) if target in [s.lower() for s in scripts(n)]]

        def walk(kind, i, path, seen):
            if (kind, i) in hits:
                print("  " + " ".join(path + [f"{kind}{i}"]))
                return
            if (kind, i) in seen:
                return
            node = (entries if kind == "E" else replies)[i]
            for link in node.get("RepliesList" if kind == "E" else "EntriesList", []):
                nxt = "R" if kind == "E" else "E"
                cond = condition(link)
                step = f"{kind}{i} -[{cond}]->" if cond != "always" else f"{kind}{i} ->"
                walk(nxt, int(link["Index"]), path + [step], seen | {(kind, i)})

        for link in dlg["StartingList"]:
            cond = condition(link)
            walk("E", int(link["Index"]), [f"START[{cond}] ->"], frozenset())


if __name__ == "__main__":
    main()
