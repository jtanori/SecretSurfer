#!/usr/bin/env python3
"""Publish the crates that Cargo.lock pins as a snapshot branch.

Why this exists: the sandbox in which the coding agent works on this
repository can reach github.com but not crates.io, so it cannot download
dependencies and cannot build. This script runs on a machine with normal
internet access. It downloads the `.crate` archive of every package in
Cargo.lock from crates.io, checks each archive against the SHA-256 that
Cargo.lock records for it, and pushes all of them as a single commit to

    crates-snapshot/<first 12 hex digits of the SHA-256 of Cargo.lock>

`scripts/agent-sandbox.py crates` fetches that branch, repeats the checksum
verification against its own Cargo.lock and builds offline from it.

Usage:
    python3 scripts/crates-snapshot.py --dry-run   # download and verify only
    python3 scripts/crates-snapshot.py             # download, verify, push

What it does and does not touch:
  * The working tree, the index and the current branch are left alone. The
    commit is built with a temporary index and has no parent.
  * Downloads are kept in target/crates-snapshot/ (ignored by git) and are
    reused by the next run.
  * The snapshot branch is overwritten if it exists. Its name does not match
    the CI triggers (main, arena/**), so pushing it starts no workflow.
  * The archives become git objects: this clone, the repository on GitHub and
    every clone that fetches the branch grow by about the size the script
    prints, for as long as the branch exists.
  * Run it again whenever Cargo.lock changes: the new lockfile gets a new
    branch. Delete a branch that is no longer needed with
    `git push origin --delete crates-snapshot/<hash>`.

Needs Python 3.8+, git, and curl or a Python with working TLS certificates.
It does not need a Rust toolchain.

Exit code: 0 on success, 1 on a failed download, checksum or git command,
2 for a usage error.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
BASE_URL = "https://static.crates.io/crates"
API_URL = "https://crates.io/api/v1/crates"
BRANCH_PREFIX = "crates-snapshot/"
USER_AGENT = "secretweaver-crates-snapshot (+https://github.com/jtanori/SecretSurfer)"
ATTEMPTS = 3
WORKERS = 4


class Fatal(Exception):
    """An error that ends the run with a message and exit code 1."""


# ── Cargo.lock ────────────────────────────────────────────────────────────


def parse_lock(text: str) -> list:
    """Return [(name, version, checksum)] for the crates.io packages of a lockfile."""
    packages, problems = [], []
    for section in re.split(r"^\[\[package\]\][ \t]*$", text, flags=re.M)[1:]:
        entry = re.split(r"^\[", section, flags=re.M)[0]  # stop at a following table
        fields = dict(re.findall(r'^(name|version|source|checksum) = "([^"]*)"[ \t]*$', entry, flags=re.M))
        name, version = fields.get("name"), fields.get("version")
        if not name or not version:
            problems.append("a [[package]] entry without name or version")
            continue
        # Both become part of file names and URLs.
        if not re.fullmatch(r"[A-Za-z0-9_-]+", name) or not re.fullmatch(r"[0-9A-Za-z][0-9A-Za-z.+-]*", version):
            problems.append(f"unexpected characters in the package name or version: {name!r} {version!r}")
            continue
        source = fields.get("source")
        if source is None:
            continue  # a path dependency or the crate itself
        if source != REGISTRY:
            problems.append(f"{name} {version} comes from {source}; only crates.io packages are supported")
            continue
        checksum = fields.get("checksum", "")
        if not re.fullmatch(r"[0-9a-f]{64}", checksum):
            problems.append(f"{name} {version} has no SHA-256 checksum in the lockfile")
            continue
        packages.append((name, version, checksum))
    if problems:
        raise Fatal("Cargo.lock cannot be used:\n  - " + "\n  - ".join(problems))
    if not packages:
        raise Fatal("Cargo.lock lists no crates.io package")
    return sorted(packages)


def file_name(name: str, version: str) -> str:
    return f"{name}-{version}.crate"


def sha256_file(path: str) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


# ── downloading ───────────────────────────────────────────────────────────


def urls_for(base: str, name: str, version: str) -> list:
    """The URL cargo itself requests, the archive path behind it, then the API.

    Whatever a URL returns is only accepted if it has the lockfile checksum.
    """
    urls = [
        f"{base}/{name}/{version}/download",
        f"{base}/{name}/{name}-{urllib.parse.quote(version)}.crate",
    ]
    if base == BASE_URL:
        urls.append(f"{API_URL}/{name}/{version}/download")
    return urls


def download(url: str, target: str) -> str | None:
    """Fetch url into target. Returns None on success, else the reason."""
    if shutil.which("curl"):
        command = ["curl", "--fail", "--silent", "--show-error", "--location", "--max-time", "180"]
        command += ["--user-agent", USER_AGENT, "--output", target, url]
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        return None if result.returncode == 0 else (result.stderr.strip() or f"curl exit {result.returncode}")
    try:
        request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
        with urllib.request.urlopen(request, timeout=180) as response, open(target, "wb") as out:
            shutil.copyfileobj(response, out)
        return None
    except (urllib.error.URLError, OSError) as error:
        return str(error)


def cargo_cache_dirs() -> list:
    """Directories in which a local cargo keeps downloaded .crate files."""
    home = os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo")
    cache = os.path.join(home, "registry", "cache")
    if not os.path.isdir(cache):
        return []
    return [os.path.join(cache, entry) for entry in sorted(os.listdir(cache))]


def obtain(package: tuple, cache: str, base: str, cargo_dirs: list) -> tuple:
    """Make cache/<file> exist with the right checksum. Returns (file, origin)."""
    name, version, checksum = package
    target = os.path.join(cache, file_name(name, version))
    if os.path.isfile(target) and sha256_file(target) == checksum:
        return target, "cached"
    for directory in cargo_dirs:
        candidate = os.path.join(directory, file_name(name, version))
        if os.path.isfile(candidate) and sha256_file(candidate) == checksum:
            shutil.copyfile(candidate, target)
            return target, "cargo cache"
    partial = target + ".part"
    reasons = []
    for url in urls_for(base, name, version):
        for _attempt in range(ATTEMPTS):
            reason = download(url, partial)
            if reason is None:
                actual = sha256_file(partial)
                if actual == checksum:
                    os.replace(partial, target)
                    return target, "downloaded"
                reason = f"SHA-256 is {actual}, Cargo.lock says {checksum}"
            reasons.append(f"{url}: {reason}")
            if "SHA-256 is" in reason or "404" in reason:
                break  # a retry cannot change that
    if os.path.exists(partial):
        os.remove(partial)
    raise Fatal(f"{name} {version} could not be obtained:\n    " + "\n    ".join(reasons))


# ── git ───────────────────────────────────────────────────────────────────


def git(*args: str, env: dict | None = None, stdin: str | None = None) -> str:
    result = subprocess.run(["git", *args], capture_output=True, text=True, env=env, input=stdin, check=False)
    if result.returncode != 0:
        raise Fatal(f"git {' '.join(args[:3])} ... failed:\n{result.stderr.strip() or result.stdout.strip()}")
    return result.stdout.strip()


def readme(branch: str, lock_hash: str, count: int) -> str:
    return f"""# Crates snapshot

The `.crate` archives of the {count} crates.io packages that `Cargo.lock` pins,
for building in a sandbox that cannot reach crates.io. Written by
`scripts/crates-snapshot.py`; read by `scripts/agent-sandbox.py crates`.

- Branch: `{branch}`
- SHA-256 of the Cargo.lock it was made for: `{lock_hash}`
- Every archive was checked against the checksum in that Cargo.lock before it
  was committed. `SHA256SUMS` lists them; check with `sha256sum -c SHA256SUMS`.

This branch has no history in common with `main` and is never merged. Delete
it when it is no longer needed: `git push origin --delete {branch}`.
"""


def commit_snapshot(files: list, extra: dict, message: str) -> str:
    """Create a parentless commit holding files (paths) and extra (name -> text)."""
    with tempfile.TemporaryDirectory(prefix="crates-snapshot-") as scratch:
        env = dict(os.environ, GIT_INDEX_FILE=os.path.join(scratch, "index"))
        entries = []
        # --no-filters: the archives are stored byte for byte, whatever the
        # line-ending or attribute settings of this clone are.
        hashes = git("hash-object", "-w", "--no-filters", "--stdin-paths", stdin="\n".join(files) + "\n").split("\n")
        if len(hashes) != len(files):
            raise Fatal("git hash-object returned an unexpected number of objects")
        for path, blob in zip(files, hashes):
            entries.append(f"100644 {blob}\t{os.path.basename(path)}")
        for name, text in sorted(extra.items()):
            blob = git("hash-object", "-w", "--stdin", stdin=text)
            entries.append(f"100644 {blob}\t{name}")
        git("update-index", "--index-info", env=env, stdin="\n".join(entries) + "\n")
        tree = git("write-tree", env=env)
    identity = dict(os.environ)
    if not subprocess.run(["git", "config", "user.email"], capture_output=True, check=False).stdout.strip():
        for role in ("AUTHOR", "COMMITTER"):
            identity.setdefault(f"GIT_{role}_NAME", "crates-snapshot")
            identity.setdefault(f"GIT_{role}_EMAIL", "crates-snapshot@users.noreply.github.com")
    return git("commit-tree", tree, "-m", message, env=identity)


# ── entry point ───────────────────────────────────────────────────────────


def main(argv: list | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Publish the crates that Cargo.lock pins as a snapshot branch (see the file header)."
    )
    parser.add_argument("--dry-run", action="store_true", help="download and verify; create and push nothing")
    parser.add_argument("--remote", default="origin", help="remote to push to (default: origin)")
    parser.add_argument("--lock", default=None, help="lockfile to use (default: Cargo.lock at the repository root)")
    parser.add_argument("--cache", default=None, help="download directory (default: target/crates-snapshot)")
    parser.add_argument("--base-url", default=BASE_URL, help=argparse.SUPPRESS)
    args = parser.parse_args(argv)

    try:
        root = git("rev-parse", "--show-toplevel")
        os.chdir(root)
        lock_path = args.lock or "Cargo.lock"
        if not os.path.isfile(lock_path):
            raise Fatal(f"{lock_path} not found in {root}")
        with open(lock_path, encoding="utf-8") as handle:
            lock_text = handle.read()
        lock_hash = hashlib.sha256(lock_text.encode("utf-8")).hexdigest()
        packages = parse_lock(lock_text)
        branch = BRANCH_PREFIX + lock_hash[:12]
        cache = args.cache or os.path.join("target", "crates-snapshot")
        os.makedirs(cache, exist_ok=True)
        print(f"{lock_path}: {len(packages)} crates.io packages, SHA-256 {lock_hash[:12]}…")
        print(f"Snapshot branch: {branch}")

        cargo_dirs = cargo_cache_dirs()
        files, origins, failures = [], {}, []
        with concurrent.futures.ThreadPoolExecutor(max_workers=WORKERS) as pool:
            jobs = {pool.submit(obtain, package, cache, args.base_url.rstrip("/"), cargo_dirs): package for package in packages}
            for done, job in enumerate(concurrent.futures.as_completed(jobs), 1):
                try:
                    path, origin = job.result()
                    files.append(path)
                    origins[origin] = origins.get(origin, 0) + 1
                except Fatal as error:
                    failures.append(str(error))
                if done % 25 == 0 or done == len(packages):
                    print(f"  {done}/{len(packages)}", flush=True)
        if failures:
            raise Fatal(f"{len(failures)} of {len(packages)} crates could not be obtained:\n  " + "\n  ".join(failures))
        files.sort()
        size = sum(os.path.getsize(path) for path in files)
        summary = ", ".join(f"{count} {origin}" for origin, count in sorted(origins.items()))
        print(f"All {len(files)} archives match Cargo.lock ({summary}; {size / 1e6:.1f} MB).")

        if args.dry_run:
            print(f"Dry run: nothing was committed or pushed. Without --dry-run this pushes {args.remote}/{branch}.")
            return 0

        sums = "".join(f"{checksum}  {file_name(name, version)}\n" for name, version, checksum in packages)
        extra = {"Cargo.lock": lock_text, "SHA256SUMS": sums, "README.md": readme(branch, lock_hash, len(files))}
        commit = commit_snapshot(files, extra, f"crates snapshot for Cargo.lock {lock_hash[:12]}\n\n{len(files)} archives, each verified against the lockfile checksum.")
        print(f"Pushing commit {commit[:12]} to {args.remote}/{branch} ...", flush=True)
        git("push", "--force", args.remote, f"{commit}:refs/heads/{branch}")
        print(f"Done: {args.remote}/{branch} holds {len(files)} crates.")
        print("The agent picks it up with: python3 scripts/agent-sandbox.py crates")
        print(f"Remove it later with: git push {args.remote} --delete {branch}")
        return 0
    except Fatal as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
