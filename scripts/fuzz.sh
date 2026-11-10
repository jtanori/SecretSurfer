#!/usr/bin/env bash
# Run the cargo-fuzz targets (issue #53).
#
#   scripts/fuzz.sh                       # every target, 60 s each
#   scripts/fuzz.sh parse_schema          # one target, 60 s
#   scripts/fuzz.sh parse_schema 300      # one target, 5 minutes
#   scripts/fuzz.sh --replay-corpus       # run every committed seed once, no fuzzing
#   FUZZ_ARGS="-runs=100000" scripts/fuzz.sh
#
# Knobs (environment): FUZZ_SECONDS, FUZZ_MAX_LEN, FUZZ_RSS_LIMIT_MB, FUZZ_ARGS.
#
# `--replay-corpus` is the mode CI gates on. It executes each committed seed
# exactly once (`-runs=0`) and does not mutate anything, so its result is
# deterministic: a failure there means the *checked-in* corpus is broken, which
# is a regression rather than a fuzzing finding. The timed run below is the
# exploratory one, and its crashes are findings to triage.
#
# Needs a nightly toolchain (libFuzzer is sanitizer-based):
#
#   rustup toolchain install nightly
#   cargo install cargo-fuzz
#
# CI runs this same script from .github/workflows/fuzz.yml (weekly, short).
#
# Each run uses a scratch *copy* of the committed corpus, so the seeds under
# fuzz/corpus stay clean: inputs discovered during the run are left in the
# scratch directory, which is printed at the end. Promote one with
# `cp <scratch>/<file> fuzz/corpus/<target>/` after minifying it
# (`cargo +nightly fuzz cmin <target>`). Crashes are written to
# fuzz/artifacts/<target>/ and are the bug report — reproduce one with:
#
#   cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<crash-file>
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

REPLAY_CORPUS=0
if [ "${1:-}" = "--replay-corpus" ]; then
  REPLAY_CORPUS=1
  shift
fi

SECONDS_PER_TARGET="${2:-${FUZZ_SECONDS:-60}}"
MAX_LEN="${FUZZ_MAX_LEN:-4096}"
# libFuzzer defaults to 2048 MB. YAML anchors and aliases can expand a small
# document into a huge in-memory value, so a fuzzing process can legitimately
# eat memory; cap it well below that to keep a shared CI runner usable.
RSS_LIMIT_MB="${FUZZ_RSS_LIMIT_MB:-1024}"
EXTRA_ARGS="${FUZZ_ARGS:-}"

if ! cargo +nightly --version >/dev/null 2>&1; then
  echo "error: no nightly toolchain. Install one with:" >&2
  echo "  rustup toolchain install nightly" >&2
  exit 1
fi
if ! command -v cargo-fuzz >/dev/null 2>&1; then
  echo "error: cargo-fuzz is not installed. Install it with:" >&2
  echo "  cargo install cargo-fuzz" >&2
  exit 1
fi

# Targets: the first argument, or every file in fuzz/fuzz_targets.
targets=()
if [ "${1:-}" != "" ]; then
  targets=("$1")
else
  while IFS= read -r path; do
    targets+=("$(basename "$path" .rs)")
  done < <(ls fuzz/fuzz_targets/*.rs)
fi

failed=()
for target in "${targets[@]}"; do
  if [ ! -f "fuzz/fuzz_targets/${target}.rs" ]; then
    echo "error: no such fuzz target: ${target}" >&2
    exit 1
  fi

  scratch="$(mktemp -d "${TMPDIR:-/tmp}/secretweaver-fuzz-${target}-XXXXXX")"
  seeds=0
  if [ -d "fuzz/corpus/${target}" ]; then
    cp -R "fuzz/corpus/${target}/." "$scratch/"
    seeds=$(find "$scratch" -type f | wc -l | tr -d ' ')
  fi

  status=0
  if [ "$REPLAY_CORPUS" -eq 1 ]; then
    echo "── ${target}: replaying ${seeds} committed seed(s), no mutation (corpus: ${scratch})"
    # -runs=0: execute every input already in the corpus directory, then stop.
    # shellcheck disable=SC2086  # EXTRA_ARGS is intentionally word-split.
    cargo +nightly fuzz run "$target" "$scratch" -- \
      -runs=0 \
      -max_len="$MAX_LEN" \
      -rss_limit_mb="$RSS_LIMIT_MB" \
      $EXTRA_ARGS || status=$?
    echo "── ${target}: exit ${status}"
  else
    echo "── ${target}: ${SECONDS_PER_TARGET}s from ${seeds} committed seeds (corpus: ${scratch})"
    # shellcheck disable=SC2086  # EXTRA_ARGS is intentionally word-split.
    cargo +nightly fuzz run "$target" "$scratch" -- \
      -max_total_time="$SECONDS_PER_TARGET" \
      -max_len="$MAX_LEN" \
      -rss_limit_mb="$RSS_LIMIT_MB" \
      $EXTRA_ARGS || status=$?
    discovered=$(( $(find "$scratch" -type f | wc -l | tr -d ' ') - seeds ))
    echo "── ${target}: exit ${status}, ${discovered} new corpus entries in ${scratch}"
  fi

  if [ "$status" -ne 0 ]; then
    failed+=("$target")
    if [ -d "fuzz/artifacts/${target}" ]; then
      echo "   crash artifacts:" >&2
      ls -1 "fuzz/artifacts/${target}" >&2 || true
    fi
  fi
done

echo
if [ "${#failed[@]}" -gt 0 ]; then
  if [ "$REPLAY_CORPUS" -eq 1 ]; then
    echo "the committed corpus does not replay clean: ${failed[*]}" >&2
    echo "this is deterministic - a checked-in seed crashes, so it is a regression," >&2
    echo "not a fuzzing finding. Reproduce with:" >&2
    echo "  cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<file>" >&2
  else
    echo "fuzzing found problems in: ${failed[*]}" >&2
    echo "reproduce with: cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<file>" >&2
  fi
  exit 1
fi
if [ "$REPLAY_CORPUS" -eq 1 ]; then
  echo "committed corpus replays clean (${#targets[@]} target(s))"
else
  echo "all fuzz targets finished clean (${#targets[@]} target(s), ${SECONDS_PER_TARGET}s each)"
fi
