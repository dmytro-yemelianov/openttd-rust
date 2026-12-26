#!/usr/bin/env python3
"""The `run:` steps of the CI workflow, as data, for check_all.sh (taken from NetHackED).

  ci_steps.py WORKFLOW OUTDIR      write step-NN.sh (the command) and step-NN.name for each step

Steps that install a toolchain are CI-only and left out. Standard library only.
"""
import re
import sys
from pathlib import Path


def steps(path):
    text = Path(path).read_text().split("\n")
    out, name, where, i = [], None, None, 0
    while i < len(text):
        line = text[i]
        i += 1
        m = re.match(r"^\s*- name:\s*(.*)$", line)
        if m:
            name, where = m.group(1).strip(), None
        elif re.match(r"^\s*- uses:", line):
            name = None
        m = re.match(r"^\s*working-directory:\s*(.*)$", line)
        if m:
            where = m.group(1).strip()
        m = re.match(r"^(\s*)(?:- )?run:\s*(.*)$", line)
        if not m:
            continue
        indent, rest = len(m.group(1)), m.group(2).strip()
        if rest in ("|", ">", "|-"):
            block = []
            while i < len(text) and (not text[i].strip() or len(text[i]) - len(text[i].lstrip()) > indent):
                block.append(text[i])
                i += 1
            cmd = "\n".join(l[indent + 2:] if l.strip() else "" for l in block).strip("\n")
        else:
            cmd = rest
        if "elan-init" in cmd:
            name = None
            continue
        words = [w for w in cmd.split("\n")[0].split() if not re.match(r"^[A-Z_]+=", w)]
        label = (name or " ".join(words[:4])).replace("|", "/")
        if where:
            cmd = f"cd {where}\n{cmd}"
        out.append({"n": len(out) + 1, "name": label, "cmd": cmd})
        name = None
    return out


def main(argv):
    path, out = argv
    for s in steps(path):
        base = f"{out}/step-{s['n']:02d}"
        open(base + ".sh", "w").write("set -e\n" + s["cmd"] + "\n")
        open(base + ".name", "w").write(s["name"])


if __name__ == "__main__":
    main(sys.argv[1:])
