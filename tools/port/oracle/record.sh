#!/usr/bin/env bash
# Record what the real OpenTTD answers into tests/oracle/<trace>.tsv.
#
#   tools/port/oracle/record.sh           record every trace of traces.tsv
#   tools/port/oracle/record.sh --check   record into a temporary folder and compare with the stored traces
#
# Needs a built OpenTTD at the commit of upstream.json: $OPENTTD_SRC (default ../OpenTTD) with a build/ folder that
# holds its object files (cmake -B build && cmake --build build --target openttd_test). Nothing is written there.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../.."
root=$PWD
src=$(cd "${OPENTTD_SRC:-../OpenTTD}" && pwd)
want=$(python3 -c 'import json; print(json.load(open("upstream.json"))["assessed_commit"])')
have=$(git -C "$src" rev-parse HEAD)
[ "$want" = "$have" ] || { echo "record: $src is at $have, upstream.json names $want" >&2; exit 1; }
[ -z "$(git -C "$src" status --porcelain --untracked-files=no)" ] || { echo "record: $src has local changes" >&2; exit 1; }
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

# The compile command of economy.cpp and the link command of openttd_test, with our driver in place of the tests.
python3 - "$src/build" "$root/tools/port/oracle/driver.cpp" "$tmp" <<'P'
import json, shlex, subprocess, sys
build, driver, tmp = sys.argv[1:]
entry = next(e for e in json.load(open(f"{build}/compile_commands.json")) if e["file"].endswith("/src/economy.cpp"))
args, out, skip = shlex.split(entry["command"]), [], False
for a in args:
    if skip or a in ("-o", "-c") or a == entry["file"]:
        skip = a == "-o"
        continue
    out.append(a)
if "-include-pch" in out:  # a precompiled header is refused after a compiler update; the plain header stays
    i = out.index("-include-pch")
    del out[i - 1:i + 3]
subprocess.run([*out, "-I", entry["file"].rsplit("/", 1)[0], "-c", driver, "-o", f"{tmp}/driver.o"], cwd=entry["directory"], check=True)
link = shlex.split(open(f"{build}/CMakeFiles/openttd_test.dir/link.txt").read().splitlines()[0])
keep = [a for a in link if "openttd_test.dir/" not in a or "mock_" in a]
keep[keep.index("-o") + 1] = f"{tmp}/driver"
subprocess.run([*keep, f"{tmp}/driver.o"], cwd=build, check=True)
P

out=$root/tests/oracle; [ "${1:-}" = --check ] && out=$tmp/traces
mkdir -p "$out"
grep -v '^#' tools/port/oracle/traces.tsv | while IFS=$'\t' read -r name file fn; do
  { printf '# C++: %s %s\n# commit: %s\n' "$file" "$fn" "$have"; "$tmp/driver" "$name"; } > "$tmp/$name.tsv"
  mv "$tmp/$name.tsv" "$out/$name.tsv"
  echo "$name: $(grep -vc '^#' "$out/$name.tsv") cases"
done
if [ "${1:-}" = --check ]; then
  for t in "$out"/*.tsv; do diff -q "$t" "tests/oracle/${t##*/}" || exit 1; done
  echo "traces match OpenTTD"
fi
