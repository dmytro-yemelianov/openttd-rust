#!/usr/bin/env python3
"""Map of the OpenTTD C++ functions, and which of them our Rust cites and checks.

  --build          read the C++ tree -> tools/port/cpp-functions.tsv, then --join
  --join           rewrite docs/parity.md from the stored index and the Rust citations (no C++ tree needed)
  --check          exit 1 if docs/parity.md is stale or a citation names a function that does not exist (CI)
  --sheet NAME     print the C++ of a function with its file:line, the functions it calls and what cites it

A Rust item that follows a C++ function says so in a comment:   C++: landscape.cpp ApplyFoundationToSlope
The path is relative to OpenTTD's src/. "Checked" means that a Rust test replays a trace of the function
(tools/port/oracle/traces.tsv and game/traces.tsv), so the real C++ gave the expected values. A citation alone proves nothing.

OpenTTD's coding style makes a parser unnecessary: a function starts in column 0 and its body stands between a "{"
and a "}" in column 0, or one tab deeper inside the class bodies of a header. Standard library only; idea and format
come from NetHackED's scripts/extract/c_logic.py. C++ tree: $OPENTTD_SRC, else ../OpenTTD.
"""
import argparse
import collections
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from inventory import bucket  # noqa: E402

INDEX = ROOT / "tools/port/cpp-functions.tsv"
REPORT = ROOT / "docs/parity.md"
TRACES = ROOT / "tools/port/oracle/traces.tsv"
GAMES = ROOT / "tools/port/oracle/game/traces.tsv"
HEAD_RE = re.compile(r"((?:[A-Za-z_]\w*(?:<[^()]*>)?::)*(?:~?[A-Za-z_]\w*|operator\s*[^\s(]+))\s*\(")
CITE_RE = re.compile(r"C\+\+: ([\w/]+\.(?:cpp|hpp|h)) ([\w:~]+)")
CALL_RE = re.compile(r"(?<![\w.>])([A-Za-z_][\w:]*)\s*\(")
DRAW_RE = re.compile(r"\b(?:Random|RandomRange|Chance16|Chance16R|Chance16I|RandomTile|RandomTileSeed)\s*\(")
SKIP_FILES = ("window", "widget", "console", "strings", "screenshot", "openttd.cpp", "gfx", "sprite", "video")
KEYWORDS = {"if", "while", "for", "switch", "return", "sizeof", "assert", "static_assert", "catch", "decltype"}
# What a simulation port does not follow: windows, drivers, the network, scripts, tests, vendored code.
SKIP = {"vendored", "unit_test_sources", "network", "scripting", "platform_and_drivers", "presentation", "generators"}


def source():
    src = Path(os.environ.get("OPENTTD_SRC", ROOT.parent / "OpenTTD"))
    want = json.loads((ROOT / "upstream.json").read_text())["assessed_commit"]
    have = subprocess.run(["git", "-C", str(src), "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    if have != want:
        raise SystemExit(f"cpp_index: {src} is at {have or 'no commit'}, upstream.json names {want}")
    return src


def functions(text):
    """[(name, first line, last line)] of the functions defined in `text`, lines counted from 1."""
    lines, out, i = [re.sub(r"\s*//.*", "", l) for l in text.split("\n")], [], 0
    while i < len(lines):
        line = re.sub(r"^/\*.*?\*/ ", "", lines[i])  # "/* static */ void Foo::Bar()"
        m = HEAD_RE.search(line)
        if not m or not re.match(r"[A-Za-z_]", line) or line.startswith(("typedef", "using", "namespace", "class ", "struct ", "enum ")):
            i += 1
            continue
        if line.rstrip().endswith("}") and "{" in line:  # a function on one line
            out.append((m.group(1), i + 1, i + 1))
            i += 1
            continue
        j = i
        while j < len(lines) and lines[j] != "{" and not lines[j].rstrip().endswith((";", "}")) and lines[j].strip():
            j += 1
        if j >= len(lines) or lines[j] != "{":
            i += 1
            continue
        end = next((k for k in range(j, len(lines)) if lines[k].startswith("}")), len(lines) - 1)
        if "=" not in line[:m.start()]:
            out.append((m.group(1), i + 1, end + 1))
        i = end + 1
    return [(re.sub(r"<[^()]*?>(?=::)", "", name), a, b) for name, a, b in out]


def member_functions(text):
    """The same for functions written inside a class body: one tab deep. Their names come without the class."""
    return functions("\n".join(l[1:] if l.startswith("\t") else "" for l in text.split("\n")))


def build(src):
    rows = []
    listed = subprocess.run(["git", "-C", str(src), "ls-files", "src"], capture_output=True, text=True, check=True).stdout
    for path in sorted(listed.split()):
        if not path.endswith((".cpp", ".h", ".hpp")) or bucket(path) in SKIP or Path(path).name.startswith(SKIP_FILES):
            continue
        text = (src / path).read_text(errors="replace")
        lines = text.split("\n")
        members = [] if path.endswith(".cpp") else member_functions(text)
        for name, a, b in functions(text) + members:
            draws = len(DRAW_RE.findall("\n".join(lines[a:b])))
            rows.append((path.removeprefix("src/"), name, a, b, draws))
    commit = json.loads((ROOT / "upstream.json").read_text())["assessed_commit"]
    INDEX.write_text(f"# OpenTTD {commit}, written by tools/port/cpp_index.py --build\n# file\tfunction\tfirst line\tlast line\trandom draws\n"
                     + "".join("\t".join(map(str, r)) + "\n" for r in rows))
    print(f"{INDEX.relative_to(ROOT)}: {len(rows)} functions")


def table(path):
    return [l.split("\t") for l in path.read_text().splitlines() if l and not l.startswith("#")]


def citations(root=ROOT):
    """{(file, function): ["crate/path.rs:line"]}"""
    out = collections.defaultdict(list)
    for p in sorted((root / "crates").rglob("*.rs")):
        for n, line in enumerate(p.read_text().splitlines(), 1):
            for m in CITE_RE.finditer(line):
                out[m.group(1), m.group(2)].append(f"{p.relative_to(root)}:{n}")
    return out


def checked(root=ROOT):
    """{(file, function): trace} of the traces that a Rust test names."""
    tests = "\n".join(p.read_text() for p in sorted((root / "crates").glob("*/tests/*.rs")))
    return {(f, fn): name for name, f, fn in table(TRACES) + table(GAMES) if f'"{name}"' in tests}


def render(rows, cites, proven):
    per = collections.defaultdict(lambda: [0, 0, 0, 0])
    for file, name, a, b, _ in rows:
        c = per[file]
        c[0] += 1
        c[1] += int(b) - int(a) + 1
        c[2] += (file, name) in cites
        c[3] += (file, name) in proven
    total = [sum(c[k] for c in per.values()) for k in range(4)]
    out = ["# Distance to OpenTTD", "",
           "Generated by `tools/port/cpp_index.py --join`; do not edit. How to read it: [porting.md](porting.md).", "",
           "**Cited** means a Rust comment names the C++ function; it does not prove that the Rust is right.",
           "**Checked** means a Rust test replays what the real C++ answered. Windows, drivers, network and scripts are left out.", "",
           "| | Functions | C++ lines | Cited | Checked |", "|---|---:|---:|---:|---:|",
           "| all | " + " | ".join(map(str, total)) + " |", "", "## Cited functions", "",
           "| C++ | Rust | Trace |", "|---|---|---|"]
    for (file, name), where in sorted(cites.items()):
        rust = ", ".join("`" + w.rsplit(":", 1)[0] + "`" for w in where)
        out.append(f"| `{file}` `{name}` | {rust} | {proven.get((file, name), '—')} |")
    idle = sorted((n, f"{f} {fn}") for n, f, fn in table(TRACES) if (f, fn) not in proven)
    out += ["", "## Recorded, not compared yet", "", *[f"- `{n}`: {what}" for n, what in idle], "",
            "## The largest files without a citation", "", "| File | Functions | C++ lines |", "|---|---:|---:|"]
    open_files = sorted(((c[1], f, c[0]) for f, c in per.items() if not c[2]), reverse=True)[:30]
    out += [f"| {f} | {n} | {size} |" for size, f, n in open_files]
    return "\n".join(out) + "\n"


def bad_citations(rows, cites):
    known = {(r[0], r[1]) for r in rows}
    out = []
    for (file, name), where in sorted(cites.items()):
        if (file, name) not in known:
            hint = sorted({r[0] for r in rows if r[1] == name})
            out.append(f"{where[0]}: no function {name} in {file}" + (f"; it is in {', '.join(hint)}" if hint else ""))
    return out


def sheet(name):
    src, rows, cites = source(), table(INDEX), citations()
    names = {r[1] for r in rows}
    hits = [r for r in rows if r[1] == name or r[1].endswith("::" + name)]
    for file, fn, a, b, draws in hits:
        lines = (src / "src" / file).read_text(errors="replace").split("\n")[int(a) - 1:int(b)]
        print(f"== src/{file}:{a}-{b} {fn}, random draws: {draws}")
        print("cited by: " + (", ".join(cites.get((file, fn), [])) or "nothing"))
        print("calls: " + (", ".join(sorted((set(CALL_RE.findall("\n".join(lines[1:]))) & names) - KEYWORDS)) or "nothing indexed"))
        print("\n".join(f"{int(a) + k:5} {l}" for k, l in enumerate(lines)))
    return 0 if hits else f"cpp_index: no function {name}"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    for flag in ("--build", "--join", "--check"):
        ap.add_argument(flag, action="store_true")
    ap.add_argument("--sheet")
    a = ap.parse_args()
    if a.sheet:
        return sheet(a.sheet)
    if not (a.build or a.join or a.check):
        ap.error("--build, --join, --check or --sheet")
    if a.build:
        build(source())
    rows, cites = table(INDEX), citations()
    bad, text = bad_citations(rows, cites), render(rows, cites, checked())
    if bad:
        print("\n".join(bad))
    if a.check:
        if REPORT.read_text() != text:
            print("docs/parity.md is stale: run python3 tools/port/cpp_index.py --join")
            return 1
        return 1 if bad else print("citations and docs/parity.md are up to date")
    REPORT.write_text(text)
    print(f"{REPORT.relative_to(ROOT)}: {len(cites)} functions cited")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
