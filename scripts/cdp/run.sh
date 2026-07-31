#!/usr/bin/env bash
# Run the full CDP dashboard test suite against the built index.html.
# Usage:  scripts/cdp/run.sh [path/to/index.html]
set -euo pipefail
cd "$(dirname "$0")/../.."

target="${1:-index.html}"
fail=0

for t in smoke hover dark; do
  echo "== $t =="
  node "scripts/cdp/$t.mjs" "$target" || fail=1
done

echo
if [ "$fail" -eq 0 ]; then
  echo "All CDP suites passed."
else
  echo "Some CDP suites FAILED." >&2
fi
exit "$fail"
