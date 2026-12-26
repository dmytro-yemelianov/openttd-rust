#!/usr/bin/env bash
# Every check of CI, locally: the `run:` steps of .github/workflows, read from there, so the two cannot drift.
#   tools/port/check_all.sh          all steps
#   tools/port/check_all.sh --list   print them and stop
# The steps that only read the tree run beside cargo. Skipped as CI-only: installing elan.
set -u
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT
python3 tools/port/ci_steps.py .github/workflows/*.yml "$dir"
if [ "${1:-}" = --list ]; then for f in "$dir"/*.sh; do cat "${f%.sh}.name"; echo; done; exit 0; fi
run() { if bash "$1.sh" > "$1.log" 2>&1; then echo PASS > "$1.res"; else echo FAIL > "$1.res"; fi; }
for f in "$dir"/*.sh; do grep -q cargo "$f" || run "${f%.sh}" & done
for f in "$dir"/*.sh; do if grep -q cargo "$f"; then run "${f%.sh}"; fi; done
wait
bad=0
for f in "$dir"/*.sh; do
  b=${f%.sh}; res=$(cat "$b.res"); echo "$res  $(cat "$b.name")"
  if [ "$res" = FAIL ]; then bad=1; tail -40 "$b.log"; fi
done
exit $bad
