#!/usr/bin/env bash
# One-time setup: points core.hooksPath at tools/hooks, by its relative path, so every
# worktree runs the hooks of its own checkout and a branch without the folder runs none.
# The config is repo-wide, shared by every worktree. Hooks already in .git/hooks are
# listed; the new ones run them after their own check.
#   tools/port/setup_hooks.sh [--force]   --force replaces a different core.hooksPath
set -eu
cd "$(git rev-parse --show-toplevel)"
current=$(git config --get core.hooksPath || true)
if [ -n "$current" ] && [ "$current" != "tools/hooks" ] && [ "${1:-}" != "--force" ]; then
  echo "core.hooksPath is already '$current'; use --force to replace it" >&2; exit 1
fi
legacy=$(git rev-parse --git-common-dir)/hooks
for f in "$legacy"/*; do
  [ -x "$f" ] || continue
  h=$(basename "$f"); case "$h" in *.sample) continue ;; esac
  case "$h" in
    pre-commit|commit-msg) echo "existing hook $f is kept: it runs after the new hook of that name" ;;
    *) echo "WARNING: $f stops running (core.hooksPath replaces .git/hooks); copy it into tools/hooks" >&2 ;;
  esac
done
chmod +x tools/hooks/pre-commit tools/hooks/commit-msg
git config core.hooksPath tools/hooks
echo "core.hooksPath = $(git config core.hooksPath)"
