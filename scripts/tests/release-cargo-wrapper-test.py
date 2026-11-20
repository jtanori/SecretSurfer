#!/usr/bin/env python3
"""Exercise the release Cargo wrapper with real processes; no network required."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "scripts/release-cargo-wrapper.rs"
TARGET = "x86_64-unknown-linux-musl"
MUSL_FLAGS = " -Ctarget-feature=+crt-static -Clink-self-contained=yes"


class WrapperTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not shutil.which("rustc") or not shutil.which("cargo"):
            raise RuntimeError("rustc and cargo are required for wrapper fixtures")
        cls.temp = tempfile.TemporaryDirectory()
        cls.root = Path(cls.temp.name)
        suffix = ".exe" if os.name == "nt" else ""
        cls.wrapper = cls.root / ("wrapper" + suffix)
        cls.fake = cls.root / ("fake-cargo" + suffix)
        subprocess.run(["rustc", "--edition=2021", str(SOURCE), "-o", str(cls.wrapper)], check=True)
        fake_source = cls.root / "fake.rs"
        fake_source.write_text('''use std::{env, process};
fn main() {
    for a in env::args().skip(1) { println!("ARG={a}"); }
    if env::var_os("FAKE_FAIL").is_some() { process::exit(17); }
}
''')
        subprocess.run(["rustc", "--edition=2021", str(fake_source), "-o", str(cls.fake)], check=True)

    @classmethod
    def tearDownClass(cls):
        cls.temp.cleanup()

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.work = Path(self.tmp.name)
        self.evidence = self.work / "evidence.txt"
        self.env = os.environ.copy()
        self.env.pop("CARGO_ENCODED_RUSTFLAGS", None)
        (self.work / "Cargo.lock").write_text("fixture lockfile\n")
        lock_oid = subprocess.check_output(["git", "hash-object", "Cargo.lock"], cwd=self.work, text=True).strip()
        self.env.update(SW_REAL_CARGO=str(self.fake), SW_EXPECTED_TARGET=TARGET,
                        SW_BUILD_EVIDENCE=str(self.evidence), SW_LOCK_OID=lock_oid, RUSTFLAGS=MUSL_FLAGS)
        self.args = ["build", "--profile", "dist", "--target", TARGET, "--workspace"]

    def invoke(self, args=None):
        return subprocess.run([str(self.wrapper), *(args or self.args)], cwd=self.work,
                              env=self.env, capture_output=True, text=True)

    def test_locked_and_observed_flags_recorded_after_success(self):
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ARG=--locked\n", result.stdout)
        self.assertEqual(self.evidence.read_text(),
                         "cargo-build-locked=true\ncargo-profile=dist\neffective-rustflags="
                         "-Ctarget-feature=+crt-static -Clink-self-contained=yes\n")
        self.assertNotEqual(self.invoke().returncode, 0)  # a second build invalidates prior evidence
        self.assertFalse(self.evidence.exists())

    def test_non_build_is_forwarded_without_evidence(self):
        result = self.invoke(["-vV"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "ARG=-vV\n")
        self.assertFalse(self.evidence.exists())

    def test_failure_never_writes_evidence(self):
        self.env["FAKE_FAIL"] = "1"
        result = self.invoke()
        self.assertEqual(result.returncode, 17)
        self.assertFalse(self.evidence.exists())

    def test_modified_lockfile_is_rejected_before_cargo_runs(self):
        (self.work / "Cargo.lock").write_text("changed\n")
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Cargo.lock differs", result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertFalse(self.evidence.exists())

    def test_rejects_incorrect_flags_target_profile_and_encoded_flags(self):
        for field in ("flags", "target", "profile", "encoded"):
            with self.subTest(field=field):
                Path(str(self.evidence) + ".started").unlink(missing_ok=True)
                env, args = self.env.copy(), list(self.args)
                if field == "flags": env["RUSTFLAGS"] += " -C opt-level=0"
                if field == "target": args[4] = "aarch64-unknown-linux-musl"
                if field == "profile": args[2] = "dev"
                if field == "encoded": env["CARGO_ENCODED_RUSTFLAGS"] = ""
                result = subprocess.run([str(self.wrapper), *args], cwd=self.work, env=env,
                                        capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, "")
                self.assertFalse(self.evidence.exists())

    def test_each_supported_target_has_expected_flags(self):
        for target, flags in (("aarch64-unknown-linux-musl", MUSL_FLAGS),
                              ("x86_64-pc-windows-msvc", " -Ctarget-feature=+crt-static"),
                              ("x86_64-apple-darwin", ""), ("aarch64-apple-darwin", "")):
            with self.subTest(target=target):
                self.evidence.unlink(missing_ok=True)
                Path(str(self.evidence) + ".started").unlink(missing_ok=True)
                self.env.update(SW_EXPECTED_TARGET=target, RUSTFLAGS=flags)
                self.args[4] = target
                result = self.invoke()
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("effective-rustflags=" + flags.strip() + "\n", self.evidence.read_text())

    def test_real_cargo_rejects_stale_lockfile(self):
        (self.work / "src").mkdir()
        (self.work / "src/main.rs").write_text("fn main() {}\n")
        manifest = self.work / "Cargo.toml"
        manifest.write_text('[package]\nname="locked-fixture"\nversion="0.1.0"\nedition="2021"\n[profile.dist]\ninherits="release"\n')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.work, check=True,
                       capture_output=True)
        manifest.write_text(manifest.read_text().replace('0.1.0', '0.2.0'))
        self.env["SW_LOCK_OID"] = subprocess.check_output(["git", "hash-object", "Cargo.lock"], cwd=self.work, text=True).strip()
        self.env["SW_REAL_CARGO"] = shutil.which("cargo")
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("lock file", result.stderr.lower())
        self.assertFalse(self.evidence.exists())


@unittest.skipUnless(os.name == "posix", "launcher fixture uses POSIX shell executables")
class LauncherTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        subprocess.run(["git", "init", "-q", str(self.root)], check=True)
        (self.root / "Cargo.lock").write_text("fixture lockfile\n")
        subprocess.run(["git", "add", "Cargo.lock"], cwd=self.root, check=True)
        subprocess.run(["git", "-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-qm", "fixture"], cwd=self.root, check=True)
        (self.root / "scripts").mkdir()
        (self.root / "bin").mkdir()
        shutil.copy(ROOT / "scripts/release-cargo-wrapper.rs", self.root / "scripts")
        self.real_rustc = shutil.which("rustc")
        if not self.real_rustc:
            self.fail("rustc required")
        self.executable("rustc", '#!/bin/sh\nif [ "$1" = --version ]; then echo "rustc 1.97.0 (test)"; else exec "$REAL_RUSTC" "$@"; fi\n')
        self.executable("cargo", '#!/bin/sh\nprintf "%s\\n" "$@" > "$FAKE_ARGS"\nexit "${FAKE_CARGO_EXIT:-0}"\n')
        self.executable("cargo-dist", '#!/bin/sh\n[ "$1" = dist ] && [ "$2" = build ] || exit 2\n'
                        'RUSTFLAGS=" -Ctarget-feature=+crt-static -Clink-self-contained=yes" '
                        '"$CARGO" build --profile dist --target x86_64-unknown-linux-musl --workspace\n')
        self.env = os.environ.copy()
        for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTUP_TOOLCHAIN", "CARGO_INCREMENTAL"):
            self.env.pop(name, None)
        self.env.update(PATH=str(self.root / "bin") + os.pathsep + self.env["PATH"],
                        REAL_RUSTC=self.real_rustc, SOURCE_DATE_EPOCH="123", FAKE_ARGS=str(self.root / "args"))
        self.env.pop("RUNNER_OS", None)
        self.env.pop("RUNNER_TEMP", None)

    def executable(self, name, content):
        path = self.root / "bin" / name
        path.write_text(content)
        path.chmod(0o755)

    def invoke(self):
        return subprocess.run(["bash", str(ROOT / "scripts/build-release-artifacts.sh"), TARGET,
                               "--artifacts=local"], cwd=self.root, env=self.env,
                              capture_output=True, text=True)

    def test_launcher_invokes_dist_directly_and_requires_locked_build(self):
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("--locked\n", (self.root / "args").read_text())
        evidence = self.root / "target/distrib" / (".release-build-evidence-" + TARGET)
        self.assertIn("effective-rustflags=-Ctarget-feature=+crt-static", evidence.read_text())

    def test_rejects_incoming_flags_before_build(self):
        for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS", "CARGO_PROFILE_DIST_OPT_LEVEL", "RUSTC"):
            with self.subTest(name=name):
                self.env[name] = ""
                result = self.invoke()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("must be unset", result.stderr)
                self.assertFalse((self.root / "args").exists())
                del self.env[name]

    def test_missing_or_failed_build_cannot_reuse_evidence(self):
        self.assertEqual(self.invoke().returncode, 0)
        self.env["FAKE_CARGO_EXIT"] = "17"
        # Even if cargo-dist failed to propagate its child's exit code, it
        # cannot leave a successful-build evidence file behind.
        self.executable("cargo-dist", '#!/bin/sh\nRUSTFLAGS=" -Ctarget-feature=+crt-static -Clink-self-contained=yes" '
                        '"$CARGO" build --profile dist --target x86_64-unknown-linux-musl --workspace\nexit 0\n')
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no successful locked Cargo build", result.stderr)
        evidence = self.root / "target/distrib" / (".release-build-evidence-" + TARGET)
        self.assertFalse(evidence.exists())
        del self.env["FAKE_CARGO_EXIT"]
        self.executable("cargo-dist", '#!/bin/sh\nexit 0\n')
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no successful locked Cargo build", result.stderr)
        self.assertFalse(evidence.exists())

    def test_initial_lock_must_match_commit(self):
        (self.root / "Cargo.lock").write_text("modified\n")
        result = self.invoke()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Cargo.lock differs", result.stderr)
        self.assertFalse((self.root / "args").exists())


if __name__ == "__main__":
    unittest.main()
