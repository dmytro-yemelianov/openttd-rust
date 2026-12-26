#!/usr/bin/env bash
# Play the real OpenTTD without a window and record what it does, tick by tick, into tests/oracle/<trace>.tsv.
#
#   tools/port/oracle/record_game.sh           record
#   tools/port/oracle/record_game.sh --check   record into a temporary folder and compare with the stored traces
#
# game/main.nut is an AI that builds and drives; the seed and settings are fixed (game/openttd.cfg), so every run is the
# same. Needs the OpenTTD of upstream.json, built ($OPENTTD_SRC, default ../OpenTTD), and an OpenGFX tar ($OPENGFX_TAR,
# default the one in ~/Documents/OpenTTD/baseset). Both are only read; without the graphics the game opens a dialog.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../.."
root=$PWD
src=$(cd "${OPENTTD_SRC:-../OpenTTD}" && pwd)
want=$(python3 -c 'import json; print(json.load(open("upstream.json"))["assessed_commit"])')
have=$(git -C "$src" rev-parse HEAD)
[ "$want" = "$have" ] || { echo "record_game: $src is at $have, upstream.json names $want" >&2; exit 1; }
gfx=${OPENGFX_TAR:-$(find "$HOME/Documents/OpenTTD/baseset" -name 'opengfx*.tar' 2>/dev/null | head -1)}
[ -f "$gfx" ] || { echo "record_game: no OpenGFX tar, set OPENGFX_TAR" >&2; exit 1; }
tmp=$(cd "$(mktemp -d)" && pwd -P); trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/ai/recorder" "$tmp/baseset" "$tmp/traces"
cp tools/port/oracle/game/*.nut "$tmp/ai/recorder/"
cp tools/port/oracle/game/openttd.cfg "$tmp/"
cp "$gfx" "$tmp/baseset/"
# The drives start in 1950; the later years only list what is sold then.
for run in 1950:18000 1975:400 2000:400; do
  (cd "$tmp" && "$src/build/openttd" -X -x -c "$tmp/openttd.cfg" -t "${run%:*}" -g -G 1 -snull -mnull -vnull:ticks="${run#*:}" -d script=4) \
    >>"$tmp/log" 2>&1 </dev/null
done

python3 -I - "$tmp" "$have" <<'P'
import re, sys
tmp, commit = sys.argv[1:]
traces = {}
for line in open(f"{tmp}/log", errors="replace"):
    if m := re.search(r"\[I\] (\w+)\|(.*)$", line.rstrip("\n")):
        rows = traces.setdefault(m[1], [])
        if m[1] in ("engine_prices", "build_prices", "bridge_prices") and m[2] in rows:
            continue
        rows.append(m[2])
if "error" in traces or len(traces.get("done", [])) != 3:
    sys.exit("record_game: the recorder failed\n" + "\n".join(traces.get("error", [])) + open(f"{tmp}/log", errors="replace").read()[-2000:])
del traces["done"]
for name, rows in sorted(traces.items()):
    with open(f"{tmp}/traces/{name}.tsv", "w") as f:
        f.write(f"# Game: tools/port/oracle/game/main.nut, seed 1\n# commit: {commit}\n" + "\n".join(rows) + "\n")
    print(f"{name}: {sum(not r.startswith('#') for r in rows)} cases")
P

if [ "${1:-}" = --check ]; then
  for t in "$tmp"/traces/*.tsv; do diff -q "$t" "tests/oracle/${t##*/}" || exit 1; done
  echo "games match OpenTTD"
else
  cp "$tmp"/traces/*.tsv "$root/tests/oracle/"
fi
