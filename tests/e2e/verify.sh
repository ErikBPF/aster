#!/usr/bin/env bash
# Compare the completed checks with the selected suite's native bindings.
set -euo pipefail
suite=$1
shift
report=$(mktemp)
trap 'rm -f "$report"' EXIT
"$@" | tee "$report"
expected=$(awk -F '`' -v prefix="${suite}_" '/^- E2E test `/ && index($2,prefix)==1 {print $2}' docs/behavior-index.md | sort)
actual=$(sed -n 's/^E2E_CASE //p' "$report" | sort)
if [[ -z $expected || $expected != "$actual" ]]; then
    echo "Incomplete or duplicate E2E checks for $suite" >&2
    diff -u <(echo "$expected") <(echo "$actual") >&2 || true
    exit 1
fi
