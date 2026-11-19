#!/usr/bin/env python3
"""Create SHA256SUMS for every file that will be uploaded to a draft release.

Run after the release workflow's cleanup and before upload. The detached
signature is deliberately created by the maintainer, never in CI. Python 3.11+
provides tomllib; the workflow runs this on the Ubuntu 24.04 host job.
"""

import argparse
import hashlib
from pathlib import Path
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def create_manifest(directory: Path, config: Path) -> int:
    with config.open("rb") as handle:
        targets = tomllib.load(handle)["dist"]["targets"]
    if (not isinstance(targets, list) or not targets
            or any(not isinstance(t, str) or not re.fullmatch(r"[A-Za-z0-9_-]+", t) for t in targets)
            or len(set(targets)) != len(targets)):
        raise ValueError("dist.targets must be a nonempty list of unique target names")
    if not directory.is_dir() or directory.is_symlink():
        raise ValueError("artifact directory must be a real directory")

    paths = sorted(directory.iterdir(), key=lambda p: p.name)
    names = {p.name for p in paths}
    reserved = {"SHA256SUMS", "SHA256SUMS.sig"} & names
    if reserved:
        raise ValueError("pre-existing manifest or signature: " + ", ".join(sorted(reserved)))
    required = {"BUILD-INPUTS-global.txt"} | {f"BUILD-INPUTS-{target}.txt" for target in targets}
    missing = required - names
    if missing:
        raise ValueError("missing build-input files: " + ", ".join(sorted(missing)))
    # Each configured cargo-dist target must contribute exactly one executable
    # archive, not just a build-input record. This also catches matrix omissions.
    for target in targets:
        suffixes = tuple(f"-{target}{ext}" for ext in (".tar.xz", ".tar.gz", ".tar.zst", ".zip"))
        archives = [name for name in names if name.endswith(suffixes)]
        if len(archives) != 1:
            raise ValueError(f"expected one archive for {target}, found {len(archives)}")
    for path in paths:
        name = path.name
        if name.startswith(".") or "\\" in name or any(ord(c) < 32 or ord(c) == 127 for c in name):
            raise ValueError(f"unsafe or hidden asset filename: {name!r}")
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"asset is not a regular file: {name!r}")

    lines = []
    for path in paths:
        digest = hashlib.sha256()
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1024 * 1024), b""):
                digest.update(chunk)
        lines.append(f"{digest.hexdigest()}  {path.name}\n")

    # Exclusive creation prevents overwriting a stale or previously signed
    # manifest. Remove our partial output if writing fails.
    output = directory / "SHA256SUMS"
    handle = output.open("x", encoding="utf-8", newline="\n")
    try:
        with handle:
            handle.writelines(lines)
    except BaseException:
        output.unlink(missing_ok=True)
        raise
    print(f"Wrote {output}: {len(lines)} assets including all {len(required)} build-input files")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--config", type=Path, default=ROOT / "dist-workspace.toml")
    args = parser.parse_args()
    try:
        return create_manifest(args.directory, args.config)
    except (OSError, ValueError, KeyError, TypeError, tomllib.TOMLDecodeError) as error:
        print(f"release checksums: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
