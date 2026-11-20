#!/usr/bin/env bash
# Run cargo-dist 0.22.0's local build with a fail-closed Cargo wrapper.
# Usage: bash scripts/build-release-artifacts.sh TARGET [cargo-dist build args...]
# stdout is reserved for cargo-dist's JSON manifest.
set -euo pipefail

target=${1:?expected exactly one release target as the first argument}
shift
case "$target" in
  x86_64-unknown-linux-musl|aarch64-unknown-linux-musl|x86_64-apple-darwin|aarch64-apple-darwin|x86_64-pc-windows-msvc) ;;
  *) echo "unsupported release target: $target" >&2; exit 1 ;;
esac
mkdir -p target/distrib
output="target/distrib/.release-build-evidence-$target"
rm -f "$output"
# Cargo prioritizes CARGO_ENCODED_RUSTFLAGS over RUSTFLAGS; reject all
# environmental flag overrides instead of recording misleading provenance.
for name in RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS RUSTC RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTUP_TOOLCHAIN CARGO_INCREMENTAL; do
  if [ "${!name+x}" = x ]; then
    echo "$name must be unset for a release build" >&2
    exit 1
  fi
done
while IFS= read -r name; do
  case "$name" in
    CARGO_TARGET_*_RUSTFLAGS|CARGO_PROFILE_*) echo "$name must be unset for a release build" >&2; exit 1 ;;
  esac
done < <(compgen -e)

: "${SOURCE_DATE_EPOCH:?source date epoch was not set}"
case "$SOURCE_DATE_EPOCH" in *[!0-9]*) echo "invalid source date epoch" >&2; exit 1 ;; esac
case "$(rustc --version)" in 'rustc 1.97.0 '*) ;; *) echo "wrong Rust toolchain" >&2; exit 1 ;; esac
lock_oid=$(git rev-parse HEAD:Cargo.lock)
[ "$(git hash-object Cargo.lock)" = "$lock_oid" ] || { echo "Cargo.lock differs from the checked-out commit" >&2; exit 1; }
real_cargo=$(command -v cargo)
command -v cargo-dist >/dev/null
scratch=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/secretweaver-dist.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
wrapper="$scratch/cargo-wrapper"
[ "${RUNNER_OS:-}" != Windows ] || wrapper="$wrapper.exe"
rustc --edition=2021 scripts/release-cargo-wrapper.rs -o "$wrapper"
evidence="$scratch/build-evidence.txt"
# Native Windows Rust programs do not understand Git Bash's /c/... paths.
if [ "${RUNNER_OS:-}" = Windows ]; then
  real_cargo=$(cygpath -w "$real_cargo")
  wrapper=$(cygpath -w "$wrapper")
  native_evidence=$(cygpath -w "$evidence")
else
  native_evidence=$evidence
fi
# Invoke the subcommand binary directly: `cargo dist` can overwrite CARGO
# with Cargo's own path before cargo-dist starts.
CARGO="$wrapper" SW_REAL_CARGO="$real_cargo" SW_EXPECTED_TARGET="$target" \
  SW_BUILD_EVIDENCE="$native_evidence" SW_LOCK_OID="$lock_oid" DO_NOT_USE_BREWFILE=1 \
  cargo-dist dist build "$@"
[ -f "$evidence" ] || { echo "no successful locked Cargo build was recorded for $target" >&2; exit 1; }
[ "$(git hash-object Cargo.lock)" = "$lock_oid" ] || { echo "Cargo.lock changed during cargo-dist" >&2; exit 1; }
cp "$evidence" "$output"
