#!/bin/bash
# Usage: ci_annotate.sh <logfile> <title> <level>
# Emits GitHub Actions annotations from a cargo/rustc log.
set -u
LOG="${1:?}"; TITLE="${2:-cargo}"; LEVEL="${3:-error}"
[ -f "$LOG" ] || exit 0
sed -i -e $'s/\x1b\\[[0-9;]*m//g' -e 's/%/%25/g' -e 's/\r//g' -e 's/::/: /g' "$LOG"
emit() { while IFS= read -r line; do [ -n "$line" ] && printf '::%s title=%s::%s\n' "$LEVEL" "$TITLE" "$line"; done; }
# 1) hard errors with location context (rustc/clippy: error line + --> line)
grep -aE -A6 '^(error|warning)(\[[^]]+\])?: ' "$LOG" | sed -e '/^--$/d' | head -n 120 | emit
# 1b) cargo-test failure lines
grep -aiE '^(failures:$|test result: FAILED|failures::|test .* \.\.\. FAILED)' "$LOG" | head -n 40 | emit
# 2) context after each failure header (panic message, left/right assertions)
grep -aE -A12 '^---- .* stdout ----' "$LOG" | sed -e '/^--$/d' | head -n 80 | emit
# 2b) panic messages (line following 'panicked at')
grep -aE -A2 'panicked at ' "$LOG" | sed -e '/^--$/d' | head -n 60 | emit
# 3) if nothing matched, emit the tail
if ! grep -aqE '^(error|failures:|---- .* stdout)(\[[^]]+\])?: ' "$LOG"; then tail -n 40 "$LOG" | emit; fi
exit 0
