#!/usr/bin/env bash
# Fetch the lockfile-pinned Cargo vendor archive from the sandbox-vendor
# orphan branch and configure Cargo without modifying the repository.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VENDOR_REMOTE="${VENDOR_REMOTE:-origin}"
VENDOR_BRANCH="${VENDOR_BRANCH:-sandbox-vendor}"
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
SW_SANDBOX_DIR="${SW_SANDBOX_DIR:-/var/tmp/secretweaver-sandbox}"
NO_VENDOR=0
VENDOR_ONLY=0

usage() {
  cat <<'EOF'
Usage: scripts/bootstrap_rust_npm.sh [--no-vendor] [--vendor-only]

Install/check the Rust toolchain, fetch and verify the Cargo vendor archive,
and configure Cargo outside the repository working tree.

  --no-vendor   Skip vendor download/configuration
  --vendor-only Skip toolchain bootstrap (useful in CI and tests)

Overrides: VENDOR_REMOTE (default: origin), VENDOR_BRANCH (default:
sandbox-vendor), VENDOR_DIR (default: $HOME/.cargo-vendor-<Cargo.lock hash>),
CARGO_HOME, and SW_SANDBOX_DIR.
EOF
}

while (($#)); do
  case "$1" in
    --no-vendor) NO_VENDOR=1 ;;
    --vendor-only) VENDOR_ONLY=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done
if ((NO_VENDOR && VENDOR_ONLY)); then
  echo "error: --no-vendor and --vendor-only cannot be used together" >&2
  exit 2
fi

bootstrap_toolchain() {
  if command -v rustc >/dev/null 2>&1 && command -v cargo >/dev/null 2>&1; then
    echo "Rust toolchain found: $(rustc --version); $(cargo --version)"
    return 0
  fi

  local version npm_package prefix
  version="$(python3 - "$ROOT/rust-toolchain.toml" <<'PY'
import pathlib, re, sys
text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
m = re.search(r'^\s*channel\s*=\s*["\']([^"\']+)["\']\s*$', text, re.M)
print(m.group(1) if m else "stable")
PY
)"
  npm_package="@toolchain-bin/rustc-${version}-x86_64-unknown-linux-gnu"
  prefix="$HOME/.rust-$version"

  if command -v npm >/dev/null 2>&1 && npm view "$npm_package" version >/dev/null 2>&1; then
    local tmp tgz installer
    tmp="$(mktemp -d)"
    (cd "$tmp" && npm pack "$npm_package" --silent >/dev/null)
    tgz="$(find "$tmp" -maxdepth 1 -name '*.tgz' -print -quit)"
    mkdir -p "$tmp/package" "$prefix"
    tar -xzf "$tgz" -C "$tmp/package"
    installer="$(find "$tmp/package" -type f -name install.sh -print -quit)"
    if [[ -z "$installer" ]]; then
      rm -rf "$tmp"
      echo "error: $npm_package is published but has no install.sh" >&2
      return 1
    fi
    PREFIX="$prefix" bash "$installer"
    rm -rf "$tmp"
    export PATH="$prefix/bin:$PATH"
    if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
      echo "error: npm toolchain installer did not provide rustc and cargo on PATH" >&2
      return 1
    fi
    return 0
  fi

  echo "notice: $npm_package is not present on npm; bootstrapping the repository's pinned isolated Rust toolchain from PyPI instead." >&2
  if [[ -f "$ROOT/scripts/agent-sandbox.py" ]]; then
    SW_SANDBOX_DIR="$SW_SANDBOX_DIR" python3 "$ROOT/scripts/agent-sandbox.py" setup
    echo "notice: this pinned toolchain is isolated; run Cargo via scripts/agent-sandbox.py run/ci, not directly." >&2
    return 0
  fi
  echo "notice: no Rust toolchain is available; install the pinned toolchain on a network-capable host." >&2
}

# Update a marked source-replacement block without touching unrelated Cargo
# config. Existing source tables outside the block are treated as conflicts
# rather than duplicated into invalid TOML.
configure_cargo_file() {
  local config_path="$1" vendor_path="$2"
  python3 - "$config_path" "$vendor_path" <<'PY'
import json, os, pathlib, re, stat, sys, tempfile, tomllib
config_path = pathlib.Path(os.path.expanduser(sys.argv[1]))
vendor = pathlib.Path(sys.argv[2]).resolve()
start = "# >>> sandbox-vendor (managed by bootstrap_rust_npm.sh) >>>"
end = "# <<< sandbox-vendor <<<"
block = (
    f"{start}\n"
    "[source.crates-io]\nreplace-with = \"vendored-sources\"\n\n"
    "[source.vendored-sources]\n"
    f"directory = {json.dumps(str(vendor))}\n"
    f"{end}"
)
config_path.parent.mkdir(parents=True, exist_ok=True)
if config_path.is_symlink():
    raise SystemExit(f"error: refusing to replace symlinked Cargo config: {config_path}")
text = config_path.read_text(encoding="utf-8") if config_path.exists() else ""
if (start in text) != (end in text):
    raise SystemExit("error: incomplete sandbox-vendor marker block in Cargo config")
if start in text:
    before, rest = text.split(start, 1)
    _, after = rest.split(end, 1)
    updated = before + block + after
else:
    if text.strip():
        try:
            parsed = tomllib.loads(text)
        except tomllib.TOMLDecodeError as exc:
            raise SystemExit(f"error: existing Cargo config is invalid TOML: {exc}")
        source = parsed.get("source", {})
        if "crates-io" in source or "vendored-sources" in source:
            raise SystemExit("error: Cargo config already defines source tables; merge sandbox-vendor manually to avoid duplicate TOML tables")
        updated = text.rstrip() + "\n\n" + block + "\n"
    else:
        updated = block + "\n"
mode = stat.S_IMODE(config_path.stat().st_mode) if config_path.exists() else 0o600
fd, temp_name = tempfile.mkstemp(prefix=".config.toml.", dir=config_path.parent)
try:
    with os.fdopen(fd, "w", encoding="utf-8") as out:
        out.write(updated)
        out.flush()
        os.fsync(out.fileno())
    os.chmod(temp_name, mode)
    os.replace(temp_name, config_path)
finally:
    if os.path.exists(temp_name):
        os.unlink(temp_name)
PY
}

configure_vendor() {
  local full_hash short_hash vendor_dir sandbox_vendor ref probe status temp archive
  full_hash="$(sha256sum "$ROOT/Cargo.lock" | awk '{print $1}')"
  short_hash="${full_hash:0:12}"
  vendor_dir="${VENDOR_DIR:-$HOME/.cargo-vendor-$short_hash}"
  ref="refs/heads/$VENDOR_BRANCH"

  if [[ ! -d "$vendor_dir/vendor" || ! -f "$vendor_dir/.lock-sha256" || "$(cat "$vendor_dir/.lock-sha256" 2>/dev/null || true)" != "$full_hash" ]]; then
    if [[ -e "$vendor_dir" && -n "$(find "$vendor_dir" -mindepth 1 -maxdepth 1 -print -quit 2>/dev/null)" ]]; then
      echo "error: $vendor_dir exists but is not a verified cache for this Cargo.lock; refusing to overwrite" >&2
      return 1
    fi

    set +e
    probe="$(git ls-remote --exit-code "$VENDOR_REMOTE" "$ref" 2>&1)"
    status=$?
    set -e
    if ((status == 2)); then
      echo "notice: $VENDOR_REMOTE/$VENDOR_BRANCH is not provisioned yet; vendor setup skipped (toolchain-only use may continue)." >&2
      return 0
    elif ((status != 0)); then
      echo "error: cannot inspect $VENDOR_REMOTE/$VENDOR_BRANCH: $probe" >&2
      return 1
    fi

    temp="$(mktemp -d)"
    trap 'rm -rf "${temp:-}"' RETURN
    git -C "$ROOT" fetch --quiet --depth=1 --no-tags "$VENDOR_REMOTE" "$ref"
    archive="$temp/vendor.tar.gz"
    git -C "$ROOT" show FETCH_HEAD:vendor.tar.gz > "$archive"
    git -C "$ROOT" show FETCH_HEAD:sha256sum.txt > "$temp/sha256sum.txt"
    git -C "$ROOT" show FETCH_HEAD:Cargo.lock.sha256 > "$temp/Cargo.lock.sha256"
    (cd "$temp" && sha256sum -c sha256sum.txt)
    if [[ "$(tr -d '[:space:]' < "$temp/Cargo.lock.sha256")" != "$full_hash" ]]; then
      echo "error: $VENDOR_REMOTE/$VENDOR_BRANCH is for a different Cargo.lock (wanted $short_hash)" >&2
      return 1
    fi

    mkdir -p "$vendor_dir"
    python3 - "$archive" "$vendor_dir" <<'PY'
import pathlib, sys, tarfile
archive, destination = sys.argv[1:3]
root = pathlib.Path(destination).resolve()
with tarfile.open(archive, "r:gz") as tar:
    members = tar.getmembers()
    if not members:
        raise SystemExit("error: vendor.tar.gz is empty")
    for member in members:
        name = pathlib.PurePosixPath(member.name)
        if name.is_absolute() or ".." in name.parts or not name.parts or name.parts[0] != "vendor":
            raise SystemExit(f"error: unsafe path in vendor archive: {member.name!r}")
        if not (member.isdir() or member.isfile()):
            raise SystemExit(f"error: unsupported entry in vendor archive: {member.name!r}")
        target = (root / pathlib.Path(*name.parts)).resolve()
        if target != root and root not in target.parents:
            raise SystemExit(f"error: vendor path escapes destination: {member.name!r}")
    tar.extractall(root, members=members)
if not (root / "vendor").is_dir():
    raise SystemExit("error: archive did not produce vendor/")
PY
    printf '%s\n' "$full_hash" > "$vendor_dir/.lock-sha256"
    rm -rf "$temp"
    trap - RETURN
  fi

  configure_cargo_file "$CARGO_HOME/config.toml" "$vendor_dir/vendor"

  # agent-sandbox.py deliberately hides $HOME. Mirror the verified cache into
  # its scratch root and configure Cargo there so isolated run/ci can consume
  # the same orphan-branch archive without exposing the host home directory.
  sandbox_vendor="$SW_SANDBOX_DIR/vendor"
  if [[ -d "$SW_SANDBOX_DIR" ]]; then
    if [[ -e "$sandbox_vendor/.lock-sha256" && "$(cat "$sandbox_vendor/.lock-sha256")" != "$full_hash" ]]; then
      echo "error: $sandbox_vendor is pinned to another Cargo.lock; remove that sandbox cache before switching" >&2
      return 1
    fi
    mkdir -p "$SW_SANDBOX_DIR/.cargo"
    if [[ ! -d "$sandbox_vendor/vendor" ]]; then
      cp -a "$vendor_dir/vendor" "$sandbox_vendor.new-vendor-$$"
      rm -rf "$sandbox_vendor"
      mv "$sandbox_vendor.new-vendor-$$" "$sandbox_vendor"
      printf '%s\n' "$full_hash" > "$sandbox_vendor/.lock-sha256"
    fi
    cat > "$SW_SANDBOX_DIR/.cargo/config.toml" <<EOF
# Written by scripts/bootstrap_rust_npm.sh for isolated Arena Cargo runs.
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "$(python3 -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$sandbox_vendor/vendor")"

[net]
offline = true
EOF
  fi
  echo "Verified vendor cache ready for Cargo.lock $short_hash at $vendor_dir/vendor"
}

if ((!VENDOR_ONLY)); then
  bootstrap_toolchain
fi
if ((!NO_VENDOR)); then
  configure_vendor
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "notice: use the isolated toolchain with: python3 scripts/agent-sandbox.py run -- cargo check --workspace --offline" >&2
fi
