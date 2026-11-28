#!/usr/bin/env python3
"""Release checksum and workflow regression tests; no network or credentials."""

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]
WRITER = ROOT / "scripts/write-release-checksums.py"
WORKFLOW = ROOT / ".github/workflows/release.yml"


class ChecksumTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.assets = self.root / "artifacts"
        self.assets.mkdir()
        self.config = self.root / "dist-workspace.toml"
        self.config.write_text('[dist]\ntargets = ["target-a", "target-b"]\n')
        for name in ("BUILD-INPUTS-global.txt", "BUILD-INPUTS-target-a.txt",
                     "BUILD-INPUTS-target-b.txt", "secretweaver-target-a.tar.xz",
                     "secretweaver-target-b.zip", "binary with space.tar.gz",
                     "installer.sh", "binary.tar.gz.sha256"):
            (self.assets / name).write_bytes(("contents:" + name).encode())

    def run_writer(self):
        return subprocess.run([sys.executable, str(WRITER), str(self.assets),
                               "--config", str(self.config)], capture_output=True, text=True)

    def test_every_asset_is_hashed_and_manifest_is_verifiable(self):
        result = self.run_writer()
        self.assertEqual(result.returncode, 0, result.stderr)
        manifest = (self.assets / "SHA256SUMS").read_text()
        entries = manifest.splitlines()
        names = sorted(p.name for p in self.assets.iterdir() if p.name != "SHA256SUMS")
        self.assertEqual(len(entries), len(names))
        for line, name in zip(entries, names):
            self.assertEqual(line, hashlib.sha256((self.assets / name).read_bytes()).hexdigest() + "  " + name)
        if shutil.which("sha256sum"):
            check_command = ["sha256sum", "-c", "SHA256SUMS"]
        elif shutil.which("shasum"):
            check_command = ["shasum", "-a", "256", "-c", "SHA256SUMS"]
        else:
            self.fail("neither sha256sum nor shasum is available for verification")
        check = subprocess.run(check_command, cwd=self.assets, capture_output=True)
        self.assertEqual(check.returncode, 0, check.stderr)
        (self.assets / "installer.sh").write_text("tampered")
        check = subprocess.run(check_command, cwd=self.assets, capture_output=True)
        self.assertNotEqual(check.returncode, 0)

    def test_missing_build_input_fails_without_manifest(self):
        (self.assets / "BUILD-INPUTS-target-a.txt").unlink()
        result = self.run_writer()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.assets / "SHA256SUMS").exists())

    def test_missing_or_duplicate_target_archive_fails(self):
        archive = self.assets / "secretweaver-target-a.tar.xz"
        archive.unlink()
        self.assertNotEqual(self.run_writer().returncode, 0)
        self.assertFalse((self.assets / "SHA256SUMS").exists())
        archive.write_text("first")
        (self.assets / "second-target-a.zip").write_text("second")
        self.assertNotEqual(self.run_writer().returncode, 0)
        self.assertFalse((self.assets / "SHA256SUMS").exists())

    def test_stale_manifest_and_signature_rejected(self):
        for name in ("SHA256SUMS", "SHA256SUMS.sig"):
            with self.subTest(name=name):
                path = self.assets / name
                path.write_text("old")
                self.assertNotEqual(self.run_writer().returncode, 0)
                self.assertEqual(path.read_text(), "old")
                path.unlink()

    def test_symlink_directory_and_hidden_asset_rejected(self):
        cases = ["link", "directory", ".hidden"]
        for name in cases:
            with self.subTest(name=name):
                path = self.assets / name
                if name == "link":
                    path.symlink_to(self.assets / "installer.sh")
                elif name == "directory":
                    path.mkdir()
                else:
                    path.write_text("hidden")
                self.assertNotEqual(self.run_writer().returncode, 0)
                self.assertFalse((self.assets / "SHA256SUMS").exists())
                if path.is_dir() and not path.is_symlink():
                    path.rmdir()
                else:
                    path.unlink()

    def test_newline_and_backslash_names_rejected(self):
        for name in ("bad\nname", "bad\\name"):
            with self.subTest(name=name):
                path = self.assets / name
                path.write_text("unsafe")
                self.assertNotEqual(self.run_writer().returncode, 0)
                self.assertFalse((self.assets / "SHA256SUMS").exists())
                path.unlink()

    def test_bad_or_duplicate_targets_fail(self):
        for targets in ('[]', '["same", "same"]', '["../outside"]'):
            with self.subTest(targets=targets):
                self.config.write_text('[dist]\ntargets = ' + targets + '\n')
                self.assertNotEqual(self.run_writer().returncode, 0)
                self.assertFalse((self.assets / "SHA256SUMS").exists())


class WorkflowTests(unittest.TestCase):
    @staticmethod
    def code(section):
        return "\n".join(line for line in section.splitlines() if not line.lstrip().startswith("#"))

    def test_epoch_export_precedes_each_build_and_records_exported_value(self):
        text = WORKFLOW.read_text()
        local = text.split("  build-local-artifacts:", 1)[1].split("  build-global-artifacts:", 1)[0]
        global_job = text.split("  build-global-artifacts:", 1)[1].split("  host:", 1)[0]
        for job, build in ((local, "bash scripts/build-release-artifacts.sh"),
                           (global_job, "cargo dist build ")):
            with self.subTest(build=build):
                code = self.code(job)
                self.assertLess(code.index('echo "SOURCE_DATE_EPOCH=$epoch" >> "$GITHUB_ENV"'),
                                code.index(build))
                self.assertIn('echo "source-date-epoch=$SOURCE_DATE_EPOCH"', code)
                self.assertIn('${ImageOS:?runner image OS was not identified}', code)
                self.assertIn('${ImageVersion:?runner image version was not identified}', code)
                self.assertNotIn("recorded-at=$(date", code)
        self.assertIn('echo "incoming-rustflags=<unset>"', self.code(local))
        self.assertIn('cat "target/distrib/.release-build-evidence-', self.code(local))
        self.assertIn('echo "environment-rustflags=${RUSTFLAGS:-<unset>}"', self.code(global_job))

    def test_checksum_generation_after_cleanup_before_upload(self):
        host = WORKFLOW.read_text().split("  host:", 1)[1].split("  announce:", 1)[0]
        code = self.code(host)
        self.assertLess(code.index("rm -f artifacts/*-dist-manifest.json"),
                        code.index("python3 scripts/write-release-checksums.py artifacts"))
        self.assertLess(code.index("python3 scripts/write-release-checksums.py artifacts"),
                        code.index("gh release upload "))

    def test_integrity_tests_run_in_supply_chain_ci(self):
        ci = (ROOT / ".github/workflows/ci.yml").read_text()
        supply_chain = ci.split("  supply-chain:", 1)[1]
        self.assertIn("python3 scripts/tests/release-integrity-test.py", self.code(supply_chain))
        self.assertIn("python3 scripts/tests/release-cargo-wrapper-test.py", self.code(supply_chain))

    def test_ci_toolchain_inputs_are_nested_under_with(self):
        ci = (ROOT / ".github/workflows/ci.yml").read_text()
        self.assertNotRegex(ci, r"(?m)^        with:\n        toolchain:")

    def test_dist_config_uses_compensating_gate_and_npm_compatible_archives(self):
        with (ROOT / "dist-workspace.toml").open("rb") as handle:
            config = tomllib.load(handle)["dist"]
        self.assertEqual(config.get("allow-dirty"), ["ci"])
        self.assertEqual(config.get("unix-archive"), ".tar.gz")
        self.assertEqual(config.get("windows-archive"), ".tar.gz")
        ci = (ROOT / ".github/workflows/ci.yml").read_text().split("  supply-chain:", 1)[1]
        self.assertIn("REQUIRE_DIST=1 bash scripts/tests/release-workflow-gate-test.sh", self.code(ci))

    def test_cargo_dist_profile_inherits_release(self):
        with (ROOT / "Cargo.toml").open("rb") as handle:
            manifest = tomllib.load(handle)
        self.assertEqual(manifest.get("profile", {}).get("dist", {}).get("inherits"), "release")

    def test_binary_distribution_is_opted_in_without_crates_io_publishing(self):
        with (ROOT / "Cargo.toml").open("rb") as handle:
            manifest = tomllib.load(handle)
        self.assertIs(manifest["package"]["publish"], False)
        self.assertIs(manifest["package"]["metadata"]["dist"]["dist"], True)
        self.assertTrue(any(b.get("name") == "secretweaver" for b in manifest.get("bin", [])))

    def test_regeneration_failure_includes_tool_diagnostic(self):
        with tempfile.TemporaryDirectory() as temp:
            fake = Path(temp) / "cargo-dist"
            fake.write_text('#!/bin/sh\n[ "$1" = dist ] && [ "$2" = generate-ci ] || '
                            '{ echo "wrong cargo-dist arguments" >&2; exit 2; }\n'
                            'echo "simulated-dist-diagnostic" >&2\nexit 7\n')
            fake.chmod(0o755)
            result = subprocess.run(
                ["bash", str(ROOT / "scripts/tests/release-workflow-gate-test.sh")],
                cwd=ROOT, env={**os.environ, "DIST_BIN": str(fake), "REQUIRE_DIST": "1"},
                capture_output=True, text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("simulated-dist-diagnostic", result.stdout + result.stderr)

    def test_regeneration_autodetect_invokes_dist_subcommand(self):
        with tempfile.TemporaryDirectory() as temp:
            fake = Path(temp) / "cargo-dist"
            fake.write_text('#!/bin/sh\n[ "$1" = dist ] && [ "$2" = generate-ci ] || exit 2\n'
                            'echo "autodetect-arguments-ok" >&2\nexit 7\n')
            fake.chmod(0o755)
            env = {**os.environ, "PATH": temp + os.pathsep + os.environ["PATH"], "REQUIRE_DIST": "1"}
            env.pop("DIST_BIN", None)
            result = subprocess.run(
                ["bash", str(ROOT / "scripts/tests/release-workflow-gate-test.sh")],
                cwd=ROOT, env=env, capture_output=True, text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("autodetect-arguments-ok", result.stdout + result.stderr)

    def test_regeneration_applies_patch_and_matches_with_space_in_binary_path(self):
        with tempfile.TemporaryDirectory() as temp:
            directory = Path(temp) / "path with spaces"
            directory.mkdir()
            fake = directory / "cargo-dist"
            fake.write_text('#!/bin/sh\n[ "$1" = dist ] && [ "$2" = generate-ci ] || exit 2\n'
                            'grep -Fx "allow-dirty = []" dist-workspace.toml >/dev/null || exit 3\n'
                            'git apply -R release-workflow-gate.patch || exit 5\n')
            fake.chmod(0o755)
            result = subprocess.run(
                ["bash", str(ROOT / "scripts/tests/release-workflow-gate-test.sh")],
                cwd=ROOT, env={**os.environ, "DIST_BIN": str(fake), "REQUIRE_DIST": "1"},
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("byte-identical", result.stdout)

    def test_patch_preimage_matches_observed_cargo_dist_footer(self):
        # This footer was reported by the maintainer from cargo-dist 0.22.0.
        # Real regeneration remains the release gate; this fixture specifically
        # catches the previously guessed extra blank line before announce.
        footer = '''      - name: Create GitHub Release
        env:
          PRERELEASE_FLAG: "${{ fromJson(steps.host.outputs.manifest).announcement_is_prerelease && '--prerelease' || '' }}"
          RELEASE_COMMIT: "${{ github.sha }}"
        run: |
          # If we're editing a release in place, we need to upload things ahead of time
          gh release upload "${{ needs.plan.outputs.tag }}" artifacts/*

          gh release edit "${{ needs.plan.outputs.tag }}" --target "$RELEASE_COMMIT" $PRERELEASE_FLAG --draft=false

  announce:
'''
        with tempfile.TemporaryDirectory() as temp:
            target = Path(temp) / ".github/workflows/release.yml"
            target.parent.mkdir(parents=True)
            shutil.copy2(WORKFLOW, target)
            result = subprocess.run(
                ["git", "apply", "-R", str(ROOT / "release-workflow-gate.patch")],
                cwd=temp, capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(footer, target.read_text())

    def test_regeneration_mismatch_includes_diff(self):
        with tempfile.TemporaryDirectory() as temp:
            fake = Path(temp) / "cargo-dist"
            fake.write_text('#!/bin/sh\n[ "$1" = dist ] && [ "$2" = generate-ci ] || exit 2\n'
                            'grep -Fx "allow-dirty = []" dist-workspace.toml >/dev/null || exit 3\n'
                            'git apply -R release-workflow-gate.patch || exit 5\n'
                            'printf "\\n# simulated drift\\n" >> .github/workflows/release.yml\n')
            fake.chmod(0o755)
            result = subprocess.run(
                ["bash", str(ROOT / "scripts/tests/release-workflow-gate-test.sh")],
                cwd=ROOT, env={**os.environ, "DIST_BIN": str(fake), "REQUIRE_DIST": "1"},
                capture_output=True, text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("== committed vs regenerated+patched workflow ==", result.stdout)
            self.assertIn("+# simulated drift", result.stdout)


if __name__ == "__main__":
    unittest.main()
