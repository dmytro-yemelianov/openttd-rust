#!/usr/bin/env python3
"""Guard: every Lean source under lean/src must be compiled by `lake build`, and
no proof may be discharged with `sorry`/`admit`.

Run *after* `lake build`. Exists because 8 legacy modules sat in lean/src for
months without being imported by Transport.lean: `lake build` and CI never
compiled them, and one contained two `sorry`s while the project advertised
"zero sorry".

Usage: python3 tools/check_lean_coverage.py
"""

import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "lean" / "src"
BUILD_LIB = REPO_ROOT / "lean" / ".lake" / "build" / "lib" / "lean"

# `sorry` / `admit` as a standalone token, ignoring line comments.
HOLE = re.compile(r"(?<![A-Za-z0-9_.])(sorry|admit)(?![A-Za-z0-9_])")


def module_name(path: Path) -> str:
    return ".".join(path.relative_to(SRC).with_suffix("").parts)


def main() -> int:
    if not SRC.is_dir():
        print(f"error: {SRC} not found", file=sys.stderr)
        return 1

    sources = sorted(SRC.rglob("*.lean"))
    if not sources:
        print(f"error: no Lean sources under {SRC}", file=sys.stderr)
        return 1

    if not BUILD_LIB.is_dir():
        print(
            f"error: {BUILD_LIB} not found - run `cd lean && lake build` first",
            file=sys.stderr,
        )
        return 1

    unbuilt = []
    holes = []
    for src in sources:
        mod = module_name(src)
        olean = BUILD_LIB / Path(*mod.split(".")).with_suffix(".olean")
        if not olean.is_file():
            unbuilt.append(mod)

        for lineno, line in enumerate(src.read_text(errors="replace").splitlines(), 1):
            code = line.split("--", 1)[0]
            m = HOLE.search(code)
            if m:
                rel = src.relative_to(REPO_ROOT)
                holes.append(f"{rel}:{lineno}: `{m.group(1)}`")

    if unbuilt:
        print("error: Lean modules not compiled by `lake build`:", file=sys.stderr)
        for mod in unbuilt:
            print(f"  - {mod}", file=sys.stderr)
        print(
            "  import them from lean/src/Transport.lean (the default target) or delete them",
            file=sys.stderr,
        )
    if holes:
        print("error: unproven holes in Lean sources:", file=sys.stderr)
        for hole in holes:
            print(f"  - {hole}", file=sys.stderr)

    if unbuilt or holes:
        return 1

    print(f"ok: {len(sources)} Lean modules compiled, 0 sorry/admit")
    return 0


if __name__ == "__main__":
    sys.exit(main())
