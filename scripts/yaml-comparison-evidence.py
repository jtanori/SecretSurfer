#!/usr/bin/env python3
"""Emit public, synthetic research evidence as GitHub annotations.

Not a provenance attestation or independent license/security review. Called
only in the isolated research workflow after Cargo downloads published crates.
"""
import base64
import gzip
import hashlib
import json
import os
from pathlib import Path
import tarfile
import urllib.request

ROOT = Path(os.environ["GITHUB_WORKSPACE"])
CARGO_HOME = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
MANIFESTS = {
    # Comparison lock is already committed; only expose the probe lock here.
    "YAML_EDIT": ROOT / "experiments/yaml-edit-probe/Cargo.lock",
}


def emit(name, raw):
    encoded = base64.b64encode(gzip.compress(raw, mtime=0)).decode("ascii")
    # GitHub truncates annotation messages and caps notices per step. The
    # one lock and evidence streams are bounded to fewer than ten chunks.
    chunks = [encoded[n:n + 3000] for n in range(0, len(encoded), 3000)]
    if len(chunks) > 8:
        raise SystemExit("research evidence exceeds annotation budget")
    for i, chunk in enumerate(chunks):
        print(f"::notice title=RESEARCH_{name}_{i:03d}_OF_{len(chunks):03d}::{chunk}")


for label, lock in MANIFESTS.items():
    if lock.exists():
        emit("LOCK_" + label, lock.read_bytes())

metadata_path = Path(os.environ["RUNNER_TEMP"]) / "yaml-comparison-metadata.json"
if not metadata_path.exists():
    raise SystemExit("metadata missing: research evidence is incomplete")
metadata = json.loads(metadata_path.read_text())
packages = {p["name"]: p for p in metadata["packages"]}
choices = {
    "yaml-edit": ("0.3.6", "5df55a38673279c691015377f55503186026bc41d448892b01886cb7475cd121", "jelmer/yaml-edit", "v0.3.6"),
    "saneyaml": ("0.3.1", "6e74c3993fc6dedb2b911ff35e214dc47a725993504349af833483ce6ccfd937", "jskoiz/saneyaml", "v0.3.1"),
    "astral-yaml-serde": ("0.0.3", "09953299405a6bf2ff72e906f98d99c1ec5eaf53834e436d10e528a3cb103323", "astral-sh/astral-yaml", "v0.0.3"),
}
report = {"research_only": True, "all_registry_packages": [], "candidates": {}}
for p in metadata["packages"]:
    if p.get("source", "") and p["source"].startswith("registry+"):
        report["all_registry_packages"].append({k: p.get(k) for k in ("name", "version", "license", "license_file", "rust_version", "source")})

for name, (version, checksum, repository, tag) in choices.items():
    package = packages[name]
    assert package["version"] == version
    matches = list((CARGO_HOME / "registry" / "cache").glob(f"*/{name}-{version}.crate"))
    if len(matches) != 1:
        raise SystemExit(f"expected one cached archive for {name}; found {len(matches)}")
    data = matches[0].read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    if digest != checksum:
        raise SystemExit(f"checksum mismatch for {name}")
    with tarfile.open(matches[0], mode="r:gz") as archive:
        prefix = f"{name}-{version}/"
        files = [m for m in archive.getmembers() if m.isfile()]
        licensing = [m.name[len(prefix):] for m in files if m.name.startswith(prefix) and Path(m.name).name.lower().startswith(("license", "copying"))]
        source = {m.name[len(prefix):]: hashlib.sha256(archive.extractfile(m).read()).hexdigest() for m in files if m.name.startswith(prefix + "src/")}
    req = urllib.request.Request(f"https://codeload.github.com/{repository}/tar.gz/refs/tags/{tag}", headers={"User-Agent": "SecretWeaver-research"})
    import io
    with urllib.request.urlopen(req, timeout=60) as response:
        tagged = response.read(20_000_001)
    if len(tagged) > 20_000_000:
        raise SystemExit("tag archive too large")
    with tarfile.open(fileobj=io.BytesIO(tagged), mode="r:gz") as archive:
        files = [m for m in archive.getmembers() if m.isfile()]
        roots = {m.name.split("/", 1)[0] for m in files}
        if len(roots) != 1:
            raise SystemExit("unexpected tag archive roots")
        root = next(iter(roots)) + "/"
        # The Astral crate lives in a workspace subdirectory.
        subdir = "crates/astral-yaml-serde/" if name == "astral-yaml-serde" else ""
        tag_prefix = root + subdir + "src/"
        tagged_source = {"src/" + m.name[len(tag_prefix):]: hashlib.sha256(archive.extractfile(m).read()).hexdigest() for m in files if m.name.startswith(tag_prefix)}
    report["candidates"][name] = {
        "version": version, "sha256_verified": digest,
        "license_manifest": package.get("license"), "archive_license_files": licensing,
        "src_files_in_crate": len(source), "src_files_in_tag": len(tagged_source),
        "src_files_equal": source == tagged_source,
        "src_only_in_crate": sorted(source.keys() - tagged_source.keys()),
        "src_only_in_tag": sorted(tagged_source.keys() - source.keys()),
        "src_differ": sorted(k for k in source.keys() & tagged_source.keys() if source[k] != tagged_source[k]),
    }
emit("EVIDENCE", json.dumps(report, sort_keys=True).encode())
