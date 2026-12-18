#!/usr/bin/env bash
# Produce a lockfile-pinned Cargo vendor archive on a dedicated orphan branch.
# Run on a host or CI runner that can reach crates.io. Never run from the
# restricted sandbox unless its registry probe succeeds.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VENDOR_REMOTE="${VENDOR_REMOTE:-origin}"
VENDOR_BRANCH="${VENDOR_BRANCH:-sandbox-vendor}"

if [[ ! -f "$ROOT/Cargo.lock" ]]; then
  echo "error: Cargo.lock not found at $ROOT/Cargo.lock" >&2
  exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo is required to run cargo vendor" >&2
  exit 1
fi
if ! command -v curl >/dev/null 2>&1 || ! curl -fsS --connect-timeout 5 --max-time 15 -o /dev/null https://index.crates.io/config.json; then
  echo "error: crates.io is unreachable. Run this script outside the restricted sandbox or via GitHub Actions." >&2
  exit 1
fi

remote_url="$(git -C "$ROOT" remote get-url "$VENDOR_REMOTE")"
lock_hash="$(sha256sum "$ROOT/Cargo.lock" | awk '{print $1}')"
short_hash="${lock_hash:0:12}"
work_dir="$(mktemp -d "${TMPDIR:-/tmp}/secretweaver-vendor.XXXXXX")"
cleanup() { rm -rf "$work_dir"; }
trap cleanup EXIT

mkdir -p "$work_dir/vendor-repo"
echo "Vendoring Cargo.lock $short_hash ..."
(cd "$ROOT" && cargo vendor --locked "$work_dir/vendor" >/dev/null)
if [[ ! -d "$work_dir/vendor" ]]; then
  echo "error: cargo vendor did not create $work_dir/vendor" >&2
  exit 1
fi

# The archive always contains one top-level vendor/ directory.
tar -czf "$work_dir/vendor.tar.gz" -C "$work_dir" vendor
(cd "$work_dir" && sha256sum vendor.tar.gz > sha256sum.txt)
printf '%s\n' "$lock_hash" > "$work_dir/Cargo.lock.sha256"

repo="$work_dir/vendor-repo"
git -C "$repo" init -q
git -C "$repo" symbolic-ref HEAD "refs/heads/$VENDOR_BRANCH"
git -C "$repo" config user.name "sandbox-vendor producer"
git -C "$repo" config user.email "sandbox-vendor@users.noreply.github.com"
cp "$work_dir/vendor.tar.gz" "$repo/vendor.tar.gz"
cp "$work_dir/sha256sum.txt" "$repo/sha256sum.txt"
cp "$work_dir/Cargo.lock.sha256" "$repo/Cargo.lock.sha256"
git -C "$repo" add vendor.tar.gz sha256sum.txt Cargo.lock.sha256
git -C "$repo" commit -q -m "chore: update cargo vendor archive for Cargo.lock $short_hash"
git -C "$repo" push --force "$remote_url" "HEAD:refs/heads/$VENDOR_BRANCH"

echo "Published $VENDOR_BRANCH for Cargo.lock $short_hash to $VENDOR_REMOTE."
