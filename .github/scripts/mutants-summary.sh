#!/usr/bin/env bash
# Writes surviving ("missed") mutants to the job summary and decides the
# job result from cargo-mutants' exit status.
#
# Missed mutants (2) and timeouts (3) are reported but do not fail the job:
# the suite is not mutation-hardened yet, so they are a to-do list, not a gate.
# A usage error (1) or a failing unmutated baseline (4) does fail it.
set -euo pipefail

status="${1:?usage: mutants-summary.sh <cargo-mutants exit status>}"
out="mutants.out"
summary="${GITHUB_STEP_SUMMARY:-/dev/stdout}"

{
  echo "## cargo-mutants"
  echo
  for kind in caught missed timeout unviable; do
    n=0
    [ -f "$out/$kind.txt" ] && n=$(wc -l < "$out/$kind.txt")
    echo "- $kind: $n"
  done
  if [ -s "$out/missed.txt" ]; then
    echo
    echo "Missed mutants (no test noticed the change):"
    echo
    echo '```'
    head -n 200 "$out/missed.txt"
    echo '```'
  fi
} >> "$summary"

case "$status" in
  0 | 2 | 3) exit 0 ;;
  *) echo "cargo-mutants failed with exit status $status" >&2; exit "$status" ;;
esac
