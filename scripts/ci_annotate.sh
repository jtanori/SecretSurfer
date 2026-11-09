#!/bin/bash
# Usage: ci_annotate.sh <logfile> <title> <level>
# Echoes selected cargo output lines as GitHub Actions annotations.
set -u
LOG="${1:?}"; TITLE="${2:-cargo}"; LEVEL="${3:-error}"
[ -f "$LOG" ] || exit 0
# strip ANSI colours, neutralise annotation-breaking sequences
sed -i -e $'s/\x1b\\[[0-9;]*m//g' -e 's/%/%25/g' -e 's/\r//g' -e 's/::/: /g' "$LOG"
grep -aiE '^(error|failures:|failures::|test result: FAILED|---- .* stdout|test .* \.\.\. FAILED)' "$LOG" | head -n 80 |
  while IFS= read -r line; do printf '::%s title=%s::%s\n' "$LEVEL" "$TITLE" "$line"; done
# if nothing matched, emit the tail so we are never blind
grep -aiE '^(error|failures|test result|panicked)' "$LOG" > /dev/null || tail -n 40 "$LOG" | while IFS= read -r line; do printf '::%s title=%s-tail::%s\n' "$LEVEL" "$TITLE" "$line"; done
exit 0
