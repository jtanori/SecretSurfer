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
#   -h, --help    print this text, then the commands that bring this checkout
#                 up to date; they depend on the branch (main or a feature
#                 branch)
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

# The default branch that .github/workflows/ci.yml knows, and its remote.
BASE_BRANCH="main"
REMOTE="origin"
# The repository root; update_commands sets it.
ROOT=""

usage() {
  sed -n '2,/^$/p' "$0" | sed 's/^# \{0,1\}//'
}

# The rust-version of the manifest $1 as a full version (1.89 becomes 1.89.0).
# Prints nothing if there is none.
msrv_of() {
  local msrv
  msrv=$(sed -n 's/^rust-version *= *"\([0-9.]*\)".*/\1/p' "$1" 2>/dev/null | head -n 1)
  [ -n "$msrv" ] || return 0
  case "$msrv" in
    *.*.*) ;;
    *) msrv="$msrv.0" ;;
  esac
  printf '%s\n' "$msrv"
}

# The commands that install or update the tools the steps need. $1 is the
# manifest.
tool_commands() {
  local msrv
  msrv=$(msrv_of "$1")
  if command -v rustup >/dev/null 2>&1; then
    printf '    rustup update stable\n'
    [ -n "$msrv" ] && printf '    rustup toolchain install %s --profile minimal\n' "$msrv"
  fi
  if command -v cargo >/dev/null 2>&1; then
    printf '    cargo install cargo-audit --locked --version %s\n' "$AUDIT_VERSION"
  fi
}

# One line of the state table: the number of commits in the range $2.
count_line() {
  printf '    %-26s %s\n' "$1:" "$(git -C "$ROOT" rev-list --count "$2" 2>/dev/null || echo '?')"
}

# Print the commands that bring this checkout up to date before the checks
# run. They depend on the branch: main or a feature branch. Nothing is changed
# and the network is not used, so what is said about the remote is the state
# at the last `git fetch`. Every line of the command block is a command and
# nothing else, and the branch name is quoted, so the block can be pasted.
update_commands() {
  local branch qbranch self dirty base_ref own_ref has_base=0 has_own=0
  # CDPATH is emptied because `cd` prints the directory when it finds it there.
  ROOT=$(CDPATH='' cd -- "$(dirname "$0")/.." 2>/dev/null && pwd -P) || ROOT=""
  self=$(printf '%q' "$0")
  base_ref="refs/remotes/$REMOTE/$BASE_BRANCH"

  printf 'Update commands for this checkout\n\n'
  if [ -z "$ROOT" ] || [ ! -e "$ROOT/.git" ] || ! git -C "$ROOT" rev-parse --git-dir >/dev/null 2>&1; then
    printf '  This directory is not a git checkout, so there is no branch to update.\n'
    printf '  Run this help in the checkout itself.\n'
    return 0
  fi
  if ! branch=$(git -C "$ROOT" symbolic-ref --quiet --short HEAD 2>/dev/null) || [ -z "$branch" ]; then
    printf '  Not on a branch (detached HEAD at %s). Run:\n\n' "$(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null)"
    printf '    git switch %s\n\n' "$BASE_BRANCH"
    printf '  Or switch to the feature branch that is to be checked. Then run this\n'
    printf '  help again: the commands depend on the branch.\n'
    return 0
  fi
  qbranch=$(printf '%q' "$branch")
  own_ref="refs/remotes/$REMOTE/$branch"
  git -C "$ROOT" rev-parse --verify --quiet "$base_ref" >/dev/null 2>&1 && has_base=1
  git -C "$ROOT" rev-parse --verify --quiet "$own_ref" >/dev/null 2>&1 && has_own=1

  # The state, as far as the remote-tracking refs tell.
  if [ "$branch" = "$BASE_BRANCH" ]; then
    printf '  Branch: %s.' "$branch"
    if [ "$has_base" -eq 1 ]; then
      printf ' At the last fetch:\n'
      count_line "behind $REMOTE/$BASE_BRANCH" "HEAD..$base_ref"
      count_line "not on $REMOTE/$BASE_BRANCH" "$base_ref..HEAD"
    else
      printf '\n'
    fi
  else
    printf '  Branch: %s (a feature branch).' "$branch"
    if [ "$has_base" -eq 1 ] || [ "$has_own" -eq 1 ]; then
      printf ' At the last fetch:\n'
      [ "$has_base" -eq 1 ] && count_line "behind $REMOTE/$BASE_BRANCH" "HEAD..$base_ref"
      if [ "$has_own" -eq 1 ]; then
        count_line "behind the pushed branch" "HEAD..$own_ref"
        count_line "not pushed" "$own_ref..HEAD"
      else
        printf '    %-26s %s\n' "pushed:" "no, the branch is not on $REMOTE"
      fi
    else
      printf '\n'
    fi
  fi
  if [ "$(git -C "$ROOT" rev-parse --is-shallow-repository 2>/dev/null)" = "true" ]; then
    printf '  (This is a shallow clone: the numbers can be too high.)\n'
  fi
  dirty=$(git -C "$ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')
  [ "$dirty" != "0" ] && printf '  Uncommitted changes: %s. Commit or stash them first.\n' "$dirty"

  printf '\n  Run:\n\n'
  if [ "$branch" = "$BASE_BRANCH" ]; then
    printf '    git pull --ff-only %s %s\n' "$REMOTE" "$BASE_BRANCH"
    tool_commands "$ROOT/Cargo.toml"
    printf '    %s --strict --release\n\n' "$self"
    printf '  On %s, CI also runs the release-profile job, hence --release. Do not\n' "$BASE_BRANCH"
    printf '  commit on %s: a change goes through a branch and a pull request.\n' "$BASE_BRANCH"
  else
    printf '    git fetch %s\n' "$REMOTE"
    [ "$has_own" -eq 1 ] && printf '    git merge --ff-only %s/%s\n' "$REMOTE" "$qbranch"
    # --no-edit: an editor that opens in the middle of a pasted block would
    # receive the remaining lines as keystrokes.
    printf '    git merge --no-edit %s/%s\n' "$REMOTE" "$BASE_BRANCH"
    tool_commands "$ROOT/Cargo.toml"
    printf '    %s --strict\n\n' "$self"
    if [ "$has_own" -eq 1 ]; then
      printf '  The merges take what was pushed to this branch, then the base (%s).\n' "$BASE_BRANCH"
      printf '  Each is a no-op when there is nothing new. Push what is new before you\n'
      printf '  use the result as evidence: it must be for the commit that is in the\n'
      printf '  pull request.\n\n'
    else
      printf '  The merge takes the base (%s). It is a no-op when there is nothing new.\n' "$BASE_BRANCH"
      printf '  Push the branch before you use the result as evidence: it must be for\n'
      printf '  the commit that is in the pull request.\n\n'
    fi
    printf '  If the fmt step fails, run "cargo fmt --all". If cargo says that Cargo.lock\n'
    printf '  needs to be updated, run "cargo fetch". Commit the result and run the\n'
    printf '  checks again. In CI the jobs fmt-fix and lockfile do that on arena/*\n'
    printf '  branches.\n'
  fi
  if ! command -v cargo >/dev/null 2>&1; then
    printf '\n  cargo is not on PATH. Install Rust first: https://rustup.rs\n'
  elif ! command -v rustup >/dev/null 2>&1; then
    printf '\n  rustup is not on PATH: update Rust the way it was installed. CI uses the\n'
    printf '  current stable. The MSRV step needs rustup.\n'
  fi
  return 0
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
    -h|--help) usage; update_commands; exit 0 ;;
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
  msrv=$(msrv_of Cargo.toml)
  if [ -z "$msrv" ]; then
    NOTE="Cargo.toml has no rust-version"
    return "$SKIP"
  fi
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
