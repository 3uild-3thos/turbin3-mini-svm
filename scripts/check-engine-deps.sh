#!/usr/bin/env bash
# Two rules an engine must keep, as checks.
#
# 1. It must not call the reference. If the engine's dependency tree contains LiteSVM, or the
#    harness that wraps it, its stages could agree with the reference by construction.
# 2. It must decide from its input alone. An engine that opens files, reads the environment
#    or starts a process could look its answer up in a corpus file instead of working it out.
#
# The second check reads the source for the usual ways in. It stops an honest mistake and a
# lazy shortcut. It does not stop someone determined to hide one; the held-out corpus and a
# person reading the code are what catch that.
set -euo pipefail
cd "$(dirname "$0")/.."

denied="litesvm svm-lab-harness"
outside='std::fs|std::env|std::process|std::net|std::os::|include_str!|include_bytes!|File::|read_to_string|std::io::stdin'
status=0

engines="svm-lab-engine:crates/engine"

for entry in $engines; do
  engine="${entry%%:*}"
  dir="${entry##*:}"

  tree=$(cargo tree -p "$engine" --edges normal,build --prefix none | awk '{print $1}' | sort -u)
  found=""
  for crate in $denied; do
    if grep -qx "$crate" <<<"$tree"; then found="$found $crate"; fi
  done
  if [ -n "$found" ]; then
    echo "FAIL: $engine depends on:$found" >&2
    echo "An engine must not call the reference. Remove the dependency." >&2
    status=1
  else
    echo "ok: $engine does not depend on: $denied"
  fi

  sources="$dir/src"
  [ -f "$dir/build.rs" ] && sources="$sources $dir/build.rs"
  # shellcheck disable=SC2086  # $sources is a list of paths
  if hits=$(grep -rnE "$outside" $sources); then
    echo "FAIL: $engine reaches outside its input:" >&2
    echo "$hits" | sed 's/^/  /' >&2
    echo "An engine decides from the setup and the transaction alone." >&2
    status=1
  else
    echo "ok: $engine reads nothing but its input"
  fi
done
exit $status
