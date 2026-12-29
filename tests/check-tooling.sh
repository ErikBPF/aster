#!/usr/bin/env bash
set -euo pipefail
expected=$(awk -F '`' '/^- Repository test `/ { print $2 }' docs/behavior-index.md | sort)
actual=$(sed -n 's/^TOOLING_PASS //p' "$1" | sort)
if [[ -z "$expected" || "$expected" != "$actual" ]]; then
  echo "Repository checks differ from docs/behavior-index.md" >&2
  diff -u <(echo "$expected") <(echo "$actual") >&2 || true
  exit 1
fi
echo "REPOSITORY_BOUND_OK"
