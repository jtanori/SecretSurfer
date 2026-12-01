#!/usr/bin/env python3
"""Check two downloaded crates against index hashes and tagged src trees.

Only synthetic research jobs run this script. Source parity isn't a signed
provenance attestation or independent audit. This script reads archives but
never extracts or executes their contents.
"""
import base64
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
import urllib.request

CANDIDATES = {
    "rust-yaml": ("1.1.0", "3597280f43f5f5c9b7e7f281eab078651cf3a551a439e86d9506fe3a85d74f1d", "elioetibr/rust-yaml", "v1.1.0"),
    "yaml-rust2": ("0.13.0", "57e5b818a27a4cd30884ea380857a5e56f7ec3ba24a3990a3cc0b95af3238e18", "Ethiraric/yaml-rust2", "v0.13.0"),
}


def contents(data):
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        files = {}
        for item in tar.getmembers():
            if not item.isfile():
                continue
            path = item.name.split("/", 1)
            if len(path) != 2:
                continue
            file = tar.extractfile(item)
            if file is None:
                raise ValueError("cannot read archive member")
            files[path[1]] = file.read()
        return files


report = {}
cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
for name, (version, checksum, repo, tag) in CANDIDATES.items():
    matches = list(cache.glob(f"*/{name}-{version}.crate"))
    if len(matches) != 1:
        raise RuntimeError(f"expected one cached archive for {name} {version}")
    archive = matches[0].read_bytes()
    digest = hashlib.sha256(archive).hexdigest()
    if digest != checksum:
        raise RuntimeError(f"checksum mismatch for {name}")
    pkg = contents(archive)
    url = f"https://codeload.github.com/{repo}/tar.gz/refs/tags/{tag}"
    with urllib.request.urlopen(url, timeout=45) as response:
        upstream = contents(response.read())
    src_pkg = {p: data for p, data in pkg.items() if p.startswith("src/")}
    src_tag = {p: data for p, data in upstream.items() if p.startswith("src/")}
    different = sorted(p for p in set(src_pkg) | set(src_tag) if src_pkg.get(p) != src_tag.get(p))
    report[name] = {
        "version": version,
        "sha256_verified": digest,
        "src_files_in_archive": len(src_pkg),
        "src_files_in_tag": len(src_tag),
        "src_equal": not different,
        "src_differ": different,
        "archive_license_files": sorted(p for p in pkg if "/" not in p and "license" in p.lower()),
    }
encoded = base64.b64encode(gzip.compress(json.dumps(report, sort_keys=True).encode(), mtime=0)).decode()
print(f"::notice title=PARSER_EVIDENCE::{encoded}")
print(json.dumps(report, indent=2))
