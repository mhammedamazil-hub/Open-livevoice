#!/usr/bin/env bash
# Runs a command. If it fails, its errors also appear on the summary page of the run, so that
# nobody has to search the log.  Usage: .github/report.sh cargo test --workspace
set -uo pipefail
export CARGO_TERM_COLOR=never
log=$(mktemp)
"$@" 2>&1 | tee "$log"
code=${PIPESTATUS[0]}
[ "$code" -eq 0 ] && exit 0

# Compiler errors and failed tests, several to one note because GitHub shows only ten per step.
awk '
  function flush() { if (note != "") { print "::error title=" title "::" note; note = "" } }
  function add(line) {
    sub(/\r$/, "", line); gsub(/%/, "%25", line)
    if (length(note) + length(line) > 3500) flush()
    note = note line "%0A"
  }
  BEGIN { title = "Errors" }
  /^(error|---- .* stdout ----)/ { on = 1 }
  /^(warning|test |running |   Compiling|    Checking)/ { on = 0 }
  on { add($0) }
  { sub(/\r$/, ""); last[NR % 25] = $0 }
  END {
    flush(); title = "End of the log"
    for (i = NR + 1; i <= NR + 25; i++) if (last[i % 25] != "") add(last[i % 25])
    flush()
  }
' "$log" | head -10
exit "$code"
