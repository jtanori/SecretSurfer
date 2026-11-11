#!/usr/bin/env bash
# Run locally what .github/workflows/ci.yml runs for a pull request.
#
# Usage: scripts/ci-local.sh [options]
#
#   --only LIST   run only these steps, comma separated (see the table below)
#   --release     also run the release-profile step (CI runs it on main only)
#   --offline     pass --offline to cargo: no network access is attempted
#   --strict      a skipped or partial step counts as a failure (use this for
#                 merge evidence)
#   -h, --help    print this text
#
#   step     command                                                    CI job
#   fmt      cargo fmt --all -- --check                                 fmt
#   clippy   cargo clippy --locked --all-targets -- -D warnings         clippy
#   build    cargo build --locked                                       build-and-test
#   test     cargo test --locked                                        build-and-test
#   smoke    the CLI smoke test (help, init, check, completions)        build-and-test
#   doc      RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps    doc
#   msrv     cargo +<rust-version> check --locked                       msrv
#   audit    scripts/check_audit_exceptions.py, then cargo audit        audit
#   release  cargo build/test --release --locked, release smoke test    release
#
# A step whose tool is missing is reported as SKIP with the reason and the
# command that installs it; PARTIAL means that a part of the step could not
# run (the tests without doctests, for example). The summary at the end is a
# Markdown table that can be pasted into a pull request as evidence.
#
# What this cannot reproduce:
#   * CI runs on a clean ubuntu-latest runner with the current stable
#     toolchain. Here the result depends on the local OS and on the toolchain
#     that `cargo` resolves to; both are printed in the summary.
#   * `--locked` is used everywhere, so a Cargo.lock that is out of date fails
#     here. In CI the `lockfile` job repairs it on arena/* branches instead.
#   * The Fuzz and Main guard workflows are not covered.
#
# Exit code: 0 if no step failed (and, with --strict, none was skipped or
# partial), 1 otherwise, 2 for a usage error.

# The step functions are called by name ("step_$step"), which ShellCheck
# cannot see.
# shellcheck disable=SC2329

set -uo pipefail

ALL_STEPS="fmt clippy build test smoke doc msrv audit"
ONLY=""
RELEASE=0
STRICT=0
CARGO_FLAGS=(--locked)
OFFLINE=0
# The cargo-audit version that .github/workflows/ci.yml pins.
AUDIT_VERSION="0.22.2"

usage() {
  sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
  case "$1" in
    --only)
      [ $# -ge 2 ] || { echo "error: --only needs a list" >&2; exit 2; }
      ONLY=$(printf '%s' "$2" | tr ',' ' ')
      shift 2
      ;;
    --release) RELEASE=1; shift ;;
    --offline) OFFLINE=1; CARGO_FLAGS+=(--offline); shift ;;
    --strict) STRICT=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
done

cd "$(dirname "$0")/.." || exit 2
if [ ! -f Cargo.toml ] || [ ! -f .github/workflows/ci.yml ]; then
  echo "error: $(pwd) is not the repository root" >&2
  exit 2
fi

if [ -n "$ONLY" ]; then
  STEPS="$ONLY"
else
  STEPS="$ALL_STEPS"
  [ "$RELEASE" -eq 1 ] && STEPS="$STEPS release"
fi
for step in $STEPS; do
  case " $ALL_STEPS release " in
    *" $step "*) ;;
    *) echo "error: unknown step: $step (known: $ALL_STEPS release)" >&2; exit 2 ;;
  esac
done

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo is not on PATH. Install Rust: https://rustup.rs" >&2
  exit 2
fi

SCRATCH=$(mktemp -d "${TMPDIR:-/tmp}/ci-local.XXXXXX") || exit 2
trap 'rm -rf "$SCRATCH"' EXIT

# ── helpers ────────────────────────────────────────────────────────────────

# Print a command, then run it.
run() {
  printf '+ %s\n' "$*"
  "$@"
}

# The same, discarding what the command prints on stdout.
run_quiet() {
  printf '+ %s\n' "$*"
  "$@" >/dev/null
}

# A step returns 0 (pass), 1 (fail) or 77 (skipped; the reason is in NOTE).
# A step that passes after leaving a part out sets PARTIAL=1 and says in NOTE
# what was left out.
SKIP=77
NOTE=""
PARTIAL=0

have_rustdoc() {
  command -v rustdoc >/dev/null 2>&1 && rustdoc --version >/dev/null 2>&1
}

# The CLI smoke test of the build-and-test job. $@ is the cargo profile flag,
# if any; ${1+"$@"} expands to nothing without tripping `set -u` on bash 3.2.
smoke() {
  local out="$SCRATCH/smoke"
  rm -rf "$out"
  mkdir -p "$out"
  run_quiet cargo run "${CARGO_FLAGS[@]}" ${1+"$@"} --quiet -- --help || return 1
  run cargo run "${CARGO_FLAGS[@]}" ${1+"$@"} --quiet -- init -c "$out/secretweaver.yaml" || return 1
  run cargo run "${CARGO_FLAGS[@]}" ${1+"$@"} --quiet -- check -c "$out/secretweaver.yaml" || return 1
  # Shell completions must be non-empty and shell-parseable.
  local shell
  for shell in bash zsh fish; do
    printf '+ cargo run -- completions %s > completions.%s\n' "$shell" "$shell"
    cargo run "${CARGO_FLAGS[@]}" ${1+"$@"} --quiet -- completions "$shell" >"$out/completions.$shell" || return 1
    [ -s "$out/completions.$shell" ] || { echo "completions $shell: empty output"; return 1; }
  done
  run bash -n "$out/completions.bash" || return 1
  if command -v zsh >/dev/null 2>&1; then
    run zsh -n "$out/completions.zsh" || return 1
  fi
  # An unknown shell is a usage error.
  printf '+ cargo run -- completions tcsh   (must fail)\n'
  if cargo run "${CARGO_FLAGS[@]}" ${1+"$@"} --quiet -- completions tcsh >/dev/null 2>&1; then
    echo "completions tcsh: expected a usage error, got success"
    return 1
  fi
  return 0
}

# ── steps ──────────────────────────────────────────────────────────────────

step_fmt() {
  if ! cargo fmt --version >/dev/null 2>&1; then
    NOTE="rustfmt is not installed: rustup component add rustfmt"
    return "$SKIP"
  fi
  run cargo fmt --all -- --check
}

step_clippy() {
  if ! cargo clippy --version >/dev/null 2>&1; then
    NOTE="clippy is not installed: rustup component add clippy"
    return "$SKIP"
  fi
  run cargo clippy "${CARGO_FLAGS[@]}" --all-targets -- -D warnings
}

step_build() {
  run cargo build "${CARGO_FLAGS[@]}"
}

step_test() {
  if have_rustdoc; then
    run cargo test "${CARGO_FLAGS[@]}"
  else
    # `cargo test` runs doctests through rustdoc. Without it, run every
    # other target and say so.
    NOTE="doctests not run: rustdoc is not installed"
    PARTIAL=1
    run cargo test "${CARGO_FLAGS[@]}" --lib --bins --tests
  fi
}

step_smoke() {
  smoke
}

step_doc() {
  if ! have_rustdoc; then
    NOTE="rustdoc is not installed"
    return "$SKIP"
  fi
  printf '+ RUSTDOCFLAGS="-D warnings" cargo doc %s --no-deps\n' "${CARGO_FLAGS[*]}"
  RUSTDOCFLAGS="-D warnings" cargo doc "${CARGO_FLAGS[@]}" --no-deps
}

step_msrv() {
  local msrv
  msrv=$(sed -n 's/^rust-version *= *"\([0-9.]*\)".*/\1/p' Cargo.toml | head -n 1)
  if [ -z "$msrv" ]; then
    NOTE="Cargo.toml has no rust-version"
    return "$SKIP"
  fi
  case "$msrv" in
    *.*.*) ;;
    *) msrv="$msrv.0" ;;
  esac
  if rustc --version 2>/dev/null | grep -q "^rustc $msrv "; then
    NOTE="the default toolchain is $msrv"
    run cargo check "${CARGO_FLAGS[@]}"
    return $?
  fi
  if ! command -v rustup >/dev/null 2>&1; then
    NOTE="needs toolchain $msrv and rustup is not installed"
    return "$SKIP"
  fi
  if ! rustup toolchain list 2>/dev/null | grep -q "^$msrv-"; then
    NOTE="toolchain $msrv is not installed: rustup toolchain install $msrv --profile minimal"
    return "$SKIP"
  fi
  NOTE="toolchain $msrv"
  run cargo "+$msrv" check "${CARGO_FLAGS[@]}"
}

step_audit() {
  run python3 scripts/check_audit_exceptions.py || return 1
  if ! cargo audit --version >/dev/null 2>&1; then
    NOTE="exception registry checked; cargo audit not run: cargo install cargo-audit --locked --version $AUDIT_VERSION"
    return "$SKIP"
  fi
  if [ "$OFFLINE" -eq 1 ]; then
    NOTE="exception registry checked; cargo audit not run: it needs the advisory database (network)"
    return "$SKIP"
  fi
  local version
  version=$(cargo audit --version 2>/dev/null | awk '{print $NF}')
  [ "$version" = "$AUDIT_VERSION" ] || NOTE="cargo-audit $version (CI pins $AUDIT_VERSION)"
  run cargo audit
}

step_release() {
  run cargo build "${CARGO_FLAGS[@]}" --release || return 1
  if have_rustdoc; then
    run cargo test "${CARGO_FLAGS[@]}" --release || return 1
  else
    NOTE="doctests not run: rustdoc is not installed"
    PARTIAL=1
    run cargo test "${CARGO_FLAGS[@]}" --release --lib --bins --tests || return 1
  fi
  run cargo run "${CARGO_FLAGS[@]}" --release --quiet -- --version || return 1
  smoke --release
}

# ── run ────────────────────────────────────────────────────────────────────

NAMES=()
RESULTS=()
SECONDS_USED=()
NOTES=()
FAILED=0
SKIPPED=0

for step in $STEPS; do
  printf '\n━━ %s ━━\n' "$step"
  NOTE=""
  PARTIAL=0
  start=$SECONDS
  "step_$step"
  code=$?
  case "$code" in
    0)
      if [ "$PARTIAL" -eq 1 ]; then
        result="PARTIAL"
        SKIPPED=$((SKIPPED + 1))
      else
        result="PASS"
      fi
      ;;
    "$SKIP") result="SKIP"; SKIPPED=$((SKIPPED + 1)) ;;
    *) result="FAIL"; FAILED=$((FAILED + 1)) ;;
  esac
  printf '━━ %s: %s (%ss)%s\n' "$step" "$result" "$((SECONDS - start))" "${NOTE:+ — $NOTE}"
  NAMES+=("$step")
  RESULTS+=("$result")
  SECONDS_USED+=("$((SECONDS - start))")
  NOTES+=("$NOTE")
done

# ── summary ────────────────────────────────────────────────────────────────

# What was checked. A caller that runs this script on a copy without .git
# (scripts/agent-sandbox.py) says so in CI_LOCAL_COMMIT, and may add a line
# about the environment in CI_LOCAL_NOTE.
if [ -n "${CI_LOCAL_COMMIT:-}" ]; then
  checked="$CI_LOCAL_COMMIT"
elif commit=$(git rev-parse HEAD 2>/dev/null); then
  dirty=$(git status --porcelain 2>/dev/null | wc -l | tr -d ' ')
  if [ "$dirty" = "0" ]; then checked="$commit (clean)"; else checked="$commit ($dirty uncommitted change(s))"; fi
else
  checked="unknown (not a git checkout)"
fi

printf '\n## ci-local %s\n\n' "$(date -u '+%Y-%m-%d %H:%M UTC')"
printf -- '- commit: %s\n' "$checked"
[ -n "${CI_LOCAL_NOTE:-}" ] && printf -- '- note: %s\n' "$CI_LOCAL_NOTE"
printf -- '- host: %s\n' "$(uname -srm)"
# shellcheck disable=SC2016
printf -- '- toolchain: `%s`, `%s`\n' "$(rustc --version 2>/dev/null || echo 'rustc: not found')" "$(cargo --version)"
options=""
[ -n "$ONLY" ] && options="$options --only $(printf '%s' "$ONLY" | tr ' ' ',')"
[ "$RELEASE" -eq 1 ] && options="$options --release"
[ "$OFFLINE" -eq 1 ] && options="$options --offline"
[ "$STRICT" -eq 1 ] && options="$options --strict"
printf -- '- options:%s\n\n' "${options:- none}"
printf '| step | result | seconds | note |\n|---|---|---|---|\n'
i=0
while [ "$i" -lt "${#NAMES[@]}" ]; do
  printf '| %s | %s | %s | %s |\n' "${NAMES[$i]}" "${RESULTS[$i]}" "${SECONDS_USED[$i]}" "${NOTES[$i]}"
  i=$((i + 1))
done
for step in $ALL_STEPS release; do
  case " $STEPS " in
    *" $step "*) ;;
    *) printf '| %s | not run | | not requested |\n' "$step" ;;
  esac
done

printf '\n'
if [ "$FAILED" -gt 0 ]; then
  printf 'ci-local: %s step(s) FAILED, %s skipped or partial.\n' "$FAILED" "$SKIPPED"
  exit 1
fi
if [ "$SKIPPED" -gt 0 ] && [ "$STRICT" -eq 1 ]; then
  printf 'ci-local: no failure, but %s step(s) skipped or partial and --strict is set.\n' "$SKIPPED"
  exit 1
fi
if [ "$SKIPPED" -gt 0 ]; then
  printf 'ci-local: no failure; %s step(s) skipped or partial, see the notes above.\n' "$SKIPPED"
else
  printf 'ci-local: all steps passed.\n'
fi
exit 0
