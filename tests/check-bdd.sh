#!/usr/bin/env bash
# Run Cargo once. Cucumber can exit zero when the filter selects nothing.
set -euo pipefail
unset CUCUMBER_FILTER_TAGS ASTER_WRITE_BDD_INDEX
report=$(mktemp)
trap 'rm -f "$report"' EXIT
"$@" 2>&1 | tee "$report"

# Require one complete summary per runner. The workspace test independently
# verifies this index against the Gherkin AST, including every outline example.
expected=$(awk -F ' *[|] *' '
  $3 == "module" || $3 == "journey" { cases[$4] += $6 }
  END { for (owner in cases) print owner, cases[owner] }
' docs/behavior-index.md | sort)
actual=$(awk '
  /^BDD_RUNNER / { if (owner) print owner, "missing summary"; owner = $2 }
  /^[0-9]+ scenarios?( |$)/ {
    if (owner && $1 > 0 && $3 == "(" $1 && $4 == "passed)" && NF == 4)
      print owner, $1
    else
      print owner, "incomplete", $0
    owner = ""
  }
  END { if (owner) print owner, "missing summary" }
' "$report" | sort)
if [[ -z "$expected" || "$actual" != "$expected" ]]; then
  printf 'Incomplete BDD run. Expected counts [%s], got [%s]\n' "$expected" "$actual" >&2
  exit 1
fi
# Native scenarios name one exact libtest case each. A filtered, ignored or
# duplicated test is not an execution of the advertised contract.
while read -r name; do
  if [[ $(grep -Fxc "test $name ... ok" "$report") != 1 ]]; then
    echo "Expected exactly one passing Rust test: $name" >&2
    exit 1
  fi
done < <(awk -F '`' '/^[-] Rust test `/ {print $2}' docs/behavior-index.md)
echo "BDD_BOUND_OK"
